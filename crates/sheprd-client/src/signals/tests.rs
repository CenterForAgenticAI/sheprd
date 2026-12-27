use super::*;

#[test]
fn signal_names_match_posix_labels() {
    assert_eq!(ShutdownSignal::Interrupt.to_string(), "SIGINT");
    assert_eq!(ShutdownSignal::Terminate.to_string(), "SIGTERM");
    assert_eq!(ShutdownSignal::Hangup.to_string(), "SIGHUP");
}

#[cfg(unix)]
mod unix_tests {
    use super::*;
    use std::{
        os::unix::process::ExitStatusExt as _,
        process::Stdio,
        sync::Mutex,
        time::{Duration, Instant},
    };

    /// Serializes signal-handler tests because POSIX signal dispositions are
    /// process-wide.
    static SIGNAL_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[allow(unsafe_code)]
    fn send_self(sig: libc::c_int) {
        // SAFETY: sends a test signal to the current process while the watcher
        // is installed under `SIGNAL_TEST_LOCK`.
        let rc = unsafe { libc::kill(libc::getpid(), sig) };
        assert_eq!(rc, 0, "kill(getpid(), {sig}) failed");
    }

    #[allow(unsafe_code)]
    struct RestoreSignal {
        sig: libc::c_int,
        old: libc::sigaction,
    }

    impl RestoreSignal {
        #[allow(unsafe_code)]
        fn set(sig: libc::c_int, handler: libc::sighandler_t) -> Self {
            let mut old: libc::sigaction = unsafe { std::mem::zeroed() };
            let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
            action.sa_sigaction = handler;
            unsafe {
                libc::sigemptyset(&raw mut action.sa_mask);
                assert_eq!(libc::sigaction(sig, &raw const action, &raw mut old), 0);
            }
            Self { sig, old }
        }
    }

    impl Drop for RestoreSignal {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            unsafe {
                let _ = libc::sigaction(self.sig, &raw const self.old, std::ptr::null_mut());
            }
        }
    }

    #[test]
    fn sigterm_wakes_wait_timeout_immediately() {
        let _guard = SIGNAL_TEST_LOCK.lock().unwrap();
        let _dfl = RestoreSignal::set(libc::SIGTERM, libc::SIG_DFL);
        let watcher = ShutdownWatcher::install().unwrap();
        assert!(!watcher.requested());

        let start = Instant::now();
        let sender = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(20));
            send_self(libc::SIGTERM);
        });

        let sig = watcher.wait_timeout(Duration::from_secs(5));
        sender.join().unwrap();

        assert_eq!(sig, Some(ShutdownSignal::Terminate));
        assert!(watcher.requested());
        assert_eq!(watcher.received(), Some(ShutdownSignal::Terminate));
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn sigint_and_sighup_deliver_when_not_ignored() {
        let _guard = SIGNAL_TEST_LOCK.lock().unwrap();
        {
            let _dfl = RestoreSignal::set(libc::SIGINT, libc::SIG_DFL);
            let watcher = ShutdownWatcher::install().unwrap();
            send_self(libc::SIGINT);
            assert_eq!(
                watcher.wait_timeout(Duration::from_secs(1)),
                Some(ShutdownSignal::Interrupt)
            );
        }
        {
            let _dfl = RestoreSignal::set(libc::SIGHUP, libc::SIG_DFL);
            let watcher = ShutdownWatcher::install().unwrap();
            send_self(libc::SIGHUP);
            assert_eq!(
                watcher.wait_timeout(Duration::from_secs(1)),
                Some(ShutdownSignal::Hangup)
            );
        }
    }

    #[test]
    fn nohup_ignored_sighup_is_preserved() {
        let _guard = SIGNAL_TEST_LOCK.lock().unwrap();
        let _ign = RestoreSignal::set(libc::SIGHUP, libc::SIG_IGN);
        assert!(is_sighup_ignored());

        let watcher = ShutdownWatcher::install().unwrap();
        assert!(is_sighup_ignored());

        send_self(libc::SIGHUP);
        assert_eq!(watcher.wait_timeout(Duration::from_millis(50)), None);
        assert!(!watcher.requested());
    }

    #[test]
    fn ignored_sigint_is_preserved_for_background_jobs() {
        let _guard = SIGNAL_TEST_LOCK.lock().unwrap();
        let _ign = RestoreSignal::set(libc::SIGINT, libc::SIG_IGN);
        assert!(is_sigint_ignored());

        let watcher = ShutdownWatcher::install().unwrap();
        assert!(is_sigint_ignored());

        send_self(libc::SIGINT);
        assert_eq!(watcher.wait_timeout(Duration::from_millis(50)), None);
        assert!(!watcher.requested());
    }

    #[test]
    fn duplicate_install_fails_until_dropped() {
        let _guard = SIGNAL_TEST_LOCK.lock().unwrap();
        let watcher = ShutdownWatcher::install().unwrap();
        let err = ShutdownWatcher::install().err().unwrap();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        drop(watcher);

        let second = ShutdownWatcher::install().unwrap();
        assert!(!second.requested());
    }

    #[test]
    fn child_processes_inherit_unblocked_default_signals() {
        let _guard = SIGNAL_TEST_LOCK.lock().unwrap();
        let _dfl_int = RestoreSignal::set(libc::SIGINT, libc::SIG_DFL);
        let _dfl_term = RestoreSignal::set(libc::SIGTERM, libc::SIG_DFL);
        let _watcher = ShutdownWatcher::install().unwrap();

        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "echo ready; exec sleep 30"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();

        // Wait until the shell has exec'd into `sleep`.
        let mut line = String::new();
        let mut reader = io::BufReader::new(child.stdout.take().unwrap());
        io::BufRead::read_line(&mut reader, &mut line).unwrap();
        assert_eq!(line.trim(), "ready");
        // Give `exec sleep 30` a brief moment to complete after printing.
        std::thread::sleep(Duration::from_millis(50));

        #[allow(unsafe_code)]
        unsafe {
            assert_eq!(libc::kill(child.id() as libc::pid_t, libc::SIGINT), 0);
        }
        let status = child.wait().unwrap();
        assert_eq!(status.signal(), Some(libc::SIGINT));
    }
}

#[cfg(windows)]
mod windows_tests {
    use super::*;
    use windows_sys::Win32::System::Console::CTRL_CLOSE_EVENT;

    /// Windows ends the process once a close handler returns.
    #[test]
    #[allow(unsafe_code)]
    fn console_close_wakes_the_watcher_and_holds_the_process_for_cleanup() {
        let watcher = ShutdownWatcher::install().unwrap();
        let closing = std::thread::spawn(|| {
            // SAFETY: the handler takes any control code and touches only
            // this module's state.
            unsafe { windows::handler(CTRL_CLOSE_EVENT) }
        });

        assert_eq!(
            watcher.wait_timeout(Duration::from_secs(5)),
            Some(ShutdownSignal::Hangup)
        );
        // Dropping the watcher, as every caller does before cleaning up, must
        // neither wait for the handler nor let it return.
        drop(watcher);
        std::thread::sleep(Duration::from_millis(200));
        assert!(!closing.is_finished());
    }
}
