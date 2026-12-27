//! Graceful OS shutdown signal handling (`SIGINT`, `SIGTERM`, `SIGHUP`) for
//! `sheprd-machine-broker serve`.
//!
//! Uses a `sigaction`-backed self-pipe on Unix rather than `sigprocmask` so
//! spawned QEMU/`swtpm` children never inherit blocked signals, `nohup`'s
//! `SIG_IGN` on `SIGHUP` (and background shells' `SIG_IGN` on `SIGINT`) is
//! preserved, and a second signal falls back to default OS termination.

#![allow(unsafe_code)]

/// Waits until `SIGINT`, `SIGTERM`, or non-ignored `SIGHUP` arrives.
///
/// On macOS, pumps the main run loop so `sheprd-vm` XPC replies delivered on
/// `DispatchQueue::main()` continue to run until a shutdown signal stops it.
pub(crate) fn wait_for_shutdown() {
    #[cfg(unix)]
    unix::wait_for_shutdown();

    #[cfg(not(unix))]
    loop {
        std::thread::park();
    }
}

#[cfg(unix)]
mod unix {
    use std::{
        io,
        sync::atomic::{AtomicI32, Ordering},
    };

    const CODE_INT: u8 = 1;
    const CODE_TERM: u8 = 2;
    const CODE_HUP: u8 = 3;

    static PIPE_WRITE_FD: AtomicI32 = AtomicI32::new(-1);

    fn encode(sig: libc::c_int) -> u8 {
        match sig {
            libc::SIGINT => CODE_INT,
            libc::SIGTERM => CODE_TERM,
            libc::SIGHUP => CODE_HUP,
            _ => 0,
        }
    }

    fn signal_name(code: u8) -> &'static str {
        match code {
            CODE_INT => "SIGINT",
            CODE_TERM => "SIGTERM",
            CODE_HUP => "SIGHUP",
            _ => "signal",
        }
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn errno_ptr() -> *mut libc::c_int {
        // SAFETY: `__errno_location` returns the current thread's errno slot.
        unsafe { libc::__errno_location() }
    }

    #[cfg(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "dragonfly"
    ))]
    fn errno_ptr() -> *mut libc::c_int {
        // SAFETY: `__error` returns the current thread's errno slot.
        unsafe { libc::__error() }
    }

    #[cfg(not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "dragonfly"
    )))]
    fn errno_ptr() -> *mut libc::c_int {
        std::ptr::null_mut()
    }

    extern "C" fn handle_signal(sig: libc::c_int) {
        let ptr = errno_ptr();
        // SAFETY: `ptr` is either null or points to this thread's `errno`.
        let saved_errno = if ptr.is_null() { 0 } else { unsafe { *ptr } };
        let fd = PIPE_WRITE_FD.load(Ordering::Acquire);
        if fd >= 0 {
            let byte = encode(sig);
            // SAFETY: `write(2)` is async-signal-safe; `fd` is non-blocking.
            let _ = unsafe { libc::write(fd, (&raw const byte).cast::<libc::c_void>(), 1) };
        }
        if !ptr.is_null() {
            // SAFETY: restores the thread's original `errno`.
            unsafe { *ptr = saved_errno };
        }
    }

    fn configure_fd(fd: libc::c_int) -> io::Result<()> {
        // SAFETY: standard `fcntl` calls on a newly created pipe descriptor.
        unsafe {
            let fd_flags = libc::fcntl(fd, libc::F_GETFD);
            if fd_flags < 0 || libc::fcntl(fd, libc::F_SETFD, fd_flags | libc::FD_CLOEXEC) < 0 {
                return Err(io::Error::last_os_error());
            }
            let status_flags = libc::fcntl(fd, libc::F_GETFL);
            if status_flags < 0
                || libc::fcntl(fd, libc::F_SETFL, status_flags | libc::O_NONBLOCK) < 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    fn install_signal(
        sig: libc::c_int,
        respect_ignore: bool,
    ) -> io::Result<Option<(libc::c_int, libc::sigaction)>> {
        // SAFETY: querying current disposition with null `act`.
        let mut old: libc::sigaction = unsafe { std::mem::zeroed() };
        if unsafe { libc::sigaction(sig, std::ptr::null(), &raw mut old) } != 0 {
            return Err(io::Error::last_os_error());
        }
        if respect_ignore && old.sa_sigaction == libc::SIG_IGN {
            return Ok(None);
        }
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = handle_signal as *const () as libc::sighandler_t;
        action.sa_flags = libc::SA_RESTART | libc::SA_RESETHAND;
        // SAFETY: `handle_signal` is async-signal-safe and `sa_mask` is emptied.
        unsafe {
            libc::sigemptyset(&raw mut action.sa_mask);
            if libc::sigaction(sig, &raw const action, &raw mut old) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(Some((sig, old)))
    }

    struct Watcher {
        read_fd: libc::c_int,
        write_fd: libc::c_int,
        saved: Vec<(libc::c_int, libc::sigaction)>,
    }

    impl Watcher {
        fn install() -> io::Result<Self> {
            let mut fds = [-1 as libc::c_int; 2];
            // SAFETY: `fds` is a valid 2-element array for `pipe(2)`.
            if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
                return Err(io::Error::last_os_error());
            }
            let [read_fd, write_fd] = fds;
            if let Err(error) = configure_fd(read_fd).and_then(|()| configure_fd(write_fd)) {
                // SAFETY: closes both pipe descriptors before returning error.
                unsafe {
                    libc::close(read_fd);
                    libc::close(write_fd);
                }
                return Err(error);
            }
            PIPE_WRITE_FD.store(write_fd, Ordering::Release);
            let mut saved = Vec::with_capacity(3);
            for (sig, respect_ignore) in [
                (libc::SIGINT, true),
                (libc::SIGTERM, false),
                (libc::SIGHUP, true),
            ] {
                match install_signal(sig, respect_ignore) {
                    Ok(Some(prev)) => saved.push(prev),
                    Ok(None) => {}
                    Err(error) => {
                        for (s, old) in &saved {
                            // SAFETY: restores dispositions installed so far.
                            unsafe {
                                let _ = libc::sigaction(*s, old, std::ptr::null_mut());
                            }
                        }
                        PIPE_WRITE_FD.store(-1, Ordering::Release);
                        // SAFETY: closes descriptors owned by this failed install.
                        unsafe {
                            libc::close(read_fd);
                            libc::close(write_fd);
                        }
                        return Err(error);
                    }
                }
            }
            Ok(Self {
                read_fd,
                write_fd,
                saved,
            })
        }

        fn wait_code(&self) -> u8 {
            let mut byte = 0u8;
            loop {
                // SAFETY: non-blocking read into a 1-byte stack slot.
                let n =
                    unsafe { libc::read(self.read_fd, (&raw mut byte).cast::<libc::c_void>(), 1) };
                if n > 0 && byte != 0 {
                    return byte;
                }
                let mut pfd = libc::pollfd {
                    fd: self.read_fd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                // SAFETY: `pfd` is a valid 1-element pollfd array.
                let rc = unsafe { libc::poll(&raw mut pfd, 1, -1) };
                if rc < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                    return 0;
                }
            }
        }
    }

    impl Drop for Watcher {
        fn drop(&mut self) {
            for (sig, old) in &self.saved {
                // SAFETY: restores the exact disposition saved during `install`.
                unsafe {
                    let _ = libc::sigaction(*sig, old, std::ptr::null_mut());
                }
            }
            PIPE_WRITE_FD.store(-1, Ordering::SeqCst);
            // SAFETY: closes pipe descriptors owned by this watcher.
            unsafe {
                libc::close(self.read_fd);
                libc::close(self.write_fd);
            }
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn wait_for_shutdown() {
        use std::sync::{Arc, atomic::AtomicBool};

        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            static kCFRunLoopDefaultMode: *const libc::c_void;
            fn CFRunLoopGetMain() -> *mut libc::c_void;
            fn CFRunLoopRunInMode(
                mode: *const libc::c_void,
                seconds: f64,
                return_after_source_handled: u8,
            ) -> i32;
            fn CFRunLoopStop(rl: *mut libc::c_void);
        }

        struct SendRunLoop(*mut libc::c_void);
        // SAFETY: Apple CoreFoundation documents `CFRunLoopStop` as thread-safe.
        unsafe impl Send for SendRunLoop {}
        impl SendRunLoop {
            /// Takes `self` whole: a closure naming only the field would
            /// capture the raw pointer, which is not `Send`.
            fn stop(self) {
                // SAFETY: the main run loop lives as long as the process, and
                // `CFRunLoopStop` wakes it safely from any thread.
                unsafe { CFRunLoopStop(self.0) };
            }
        }

        // Ensure Foundation's main NSRunLoop is initialized on this thread.
        let _ = objc2_foundation::NSRunLoop::mainRunLoop();

        let watcher = match Watcher::install() {
            Ok(watcher) => watcher,
            Err(error) => {
                tracing::warn!(%error, "Shutdown signal watcher not installed");
                let run_loop = objc2_foundation::NSRunLoop::mainRunLoop();
                loop {
                    run_loop.run();
                }
            }
        };

        let stopped = Arc::new(AtomicBool::new(false));
        let stopped_bg = Arc::clone(&stopped);
        // SAFETY: `CFRunLoopGetMain` returns the process's main CFRunLoop.
        let main_rl = SendRunLoop(unsafe { CFRunLoopGetMain() });
        let _ = std::thread::Builder::new()
            .name("machine-broker-signals".to_owned())
            .spawn(move || {
                let code = watcher.wait_code();
                tracing::info!(
                    signal = signal_name(code),
                    "Received shutdown signal; stopping machine broker"
                );
                // Drop watcher to restore default dispositions for a second signal.
                drop(watcher);
                stopped_bg.store(true, Ordering::Release);
                main_rl.stop();
            });

        while !stopped.load(Ordering::Acquire) {
            // SAFETY: pumps the main run loop in bounded slices while awaiting shutdown.
            unsafe {
                CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.25, 0);
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn wait_for_shutdown() {
        let watcher = match Watcher::install() {
            Ok(watcher) => watcher,
            Err(error) => {
                tracing::warn!(%error, "Shutdown signal watcher not installed");
                loop {
                    std::thread::park();
                }
            }
        };
        let code = watcher.wait_code();
        tracing::info!(
            signal = signal_name(code),
            "Received shutdown signal; stopping machine broker"
        );
        drop(watcher);
    }
}
