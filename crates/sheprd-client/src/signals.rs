//! Graceful OS shutdown signal handling (`SIGINT`, `SIGTERM`, `SIGHUP`).
//!
//! Uses a `sigaction`-backed self-pipe on Unix rather than `sigprocmask` +
//! `sigwait` so child processes never inherit blocked signals, `nohup`'s
//! `SIG_IGN` on `SIGHUP` (and background shells' `SIG_IGN` on `SIGINT`) is
//! preserved, and a second signal falls back to default OS termination via
//! `SA_RESETHAND`.

#![allow(unsafe_code)]

use std::{fmt, io, time::Duration};

/// The OS signal that requested graceful shutdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShutdownSignal {
    /// Ctrl-C / `SIGINT` (or `CTRL_C_EVENT` / `CTRL_BREAK_EVENT` on Windows).
    Interrupt,
    /// `SIGTERM`.
    Terminate,
    /// Terminal hangup / `SIGHUP` (or `CTRL_CLOSE_EVENT` on Windows).
    Hangup,
}

impl ShutdownSignal {
    /// Human-readable signal name for logs.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Interrupt => "SIGINT",
            Self::Terminate => "SIGTERM",
            Self::Hangup => "SIGHUP",
        }
    }
}

impl fmt::Display for ShutdownSignal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Which OS signals [`ShutdownWatcher`] should intercept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShutdownMask {
    /// Intercept `SIGINT` (unless already `SIG_IGN`).
    pub interrupt: bool,
    /// Intercept `SIGTERM`.
    pub terminate: bool,
    /// Intercept `SIGHUP` (unless already `SIG_IGN`, e.g. under `nohup`).
    pub hangup: bool,
}

impl ShutdownMask {
    /// Intercept `SIGINT`, `SIGTERM`, and non-ignored `SIGHUP`.
    pub const ALL: Self = Self {
        interrupt: true,
        terminate: true,
        hangup: true,
    };

    /// Intercept `SIGTERM` and non-ignored `SIGHUP`, leaving `SIGINT` untouched
    /// for raw-mode terminal clients that forward Ctrl-C as bytes.
    pub const WITHOUT_INTERRUPT: Self = Self {
        interrupt: false,
        terminate: true,
        hangup: true,
    };
}

/// Returns `true` on Unix when `SIGHUP` is currently `SIG_IGN` (for example
/// when launched under `nohup`). Async daemons using `tokio::signal` should
/// check this before registering a `SIGHUP` handler so they do not override
/// `nohup`.
pub fn is_sighup_ignored() -> bool {
    #[cfg(unix)]
    {
        unix::is_ignored(libc::SIGHUP)
    }
    #[cfg(not(unix))]
    {
        false
    }
}

/// Returns `true` on Unix when `SIGINT` is currently `SIG_IGN` (for example
/// when launched in the background of a non-interactive POSIX shell).
pub fn is_sigint_ignored() -> bool {
    #[cfg(unix)]
    {
        unix::is_ignored(libc::SIGINT)
    }
    #[cfg(not(unix))]
    {
        false
    }
}

/// Process-wide watcher for graceful shutdown signals.
///
/// Only one watcher may be active in a process at a time. Dropping it restores
/// the previous signal dispositions and releases its internal resources.
pub struct ShutdownWatcher {
    #[cfg(unix)]
    inner: unix::Watcher,
    #[cfg(windows)]
    inner: windows::Watcher,
    #[cfg(not(any(unix, windows)))]
    inner: fallback::Watcher,
}

impl ShutdownWatcher {
    /// Installs handlers for `SIGINT`, `SIGTERM`, and `SIGHUP` (preserving
    /// `SIG_IGN` on `SIGHUP` and `SIGINT`).
    pub fn install() -> io::Result<Self> {
        Self::install_mask(ShutdownMask::ALL)
    }

    /// Installs handlers for the signals selected by `mask`.
    pub fn install_mask(mask: ShutdownMask) -> io::Result<Self> {
        #[cfg(unix)]
        let inner = unix::Watcher::install(mask)?;
        #[cfg(windows)]
        let inner = windows::Watcher::install(mask)?;
        #[cfg(not(any(unix, windows)))]
        let inner = fallback::Watcher::install(mask)?;
        Ok(Self { inner })
    }

    /// Blocks until a watched shutdown signal arrives.
    pub fn wait(&self) -> Option<ShutdownSignal> {
        self.inner.wait()
    }

    /// Waits up to `timeout` for a watched shutdown signal, returning
    /// immediately if one has already arrived or arrives before `timeout`.
    pub fn wait_timeout(&self, timeout: Duration) -> Option<ShutdownSignal> {
        self.inner.wait_timeout(timeout)
    }

    /// Returns the received shutdown signal without blocking, if any.
    pub fn received(&self) -> Option<ShutdownSignal> {
        self.inner.received()
    }

    /// Whether a watched shutdown signal has been received.
    pub fn requested(&self) -> bool {
        self.received().is_some()
    }
}

#[cfg(unix)]
mod unix {
    use super::{ShutdownMask, ShutdownSignal};
    use std::{
        io,
        sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering},
        time::{Duration, Instant},
    };

    const CODE_NONE: u8 = 0;
    const CODE_INT: u8 = 1;
    const CODE_TERM: u8 = 2;
    const CODE_HUP: u8 = 3;

    static INSTALLED: AtomicBool = AtomicBool::new(false);
    static PIPE_WRITE_FD: AtomicI32 = AtomicI32::new(-1);

    fn encode(sig: libc::c_int) -> u8 {
        match sig {
            libc::SIGINT => CODE_INT,
            libc::SIGTERM => CODE_TERM,
            libc::SIGHUP => CODE_HUP,
            _ => CODE_NONE,
        }
    }

    fn decode(code: u8) -> Option<ShutdownSignal> {
        match code {
            CODE_INT => Some(ShutdownSignal::Interrupt),
            CODE_TERM => Some(ShutdownSignal::Terminate),
            CODE_HUP => Some(ShutdownSignal::Hangup),
            _ => None,
        }
    }

    #[cfg(target_os = "linux")]
    fn errno_ptr() -> *mut libc::c_int {
        // SAFETY: `__errno_location` returns the current thread's errno slot.
        unsafe { libc::__errno_location() }
    }

    #[cfg(target_os = "android")]
    fn errno_ptr() -> *mut libc::c_int {
        // SAFETY: `__errno` returns the current thread's errno slot.
        unsafe { libc::__errno() }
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

    /// Async-signal-safe signal handler: writes a single signal tag byte to
    /// the non-blocking self-pipe while preserving `errno`.
    extern "C" fn handle_signal(sig: libc::c_int) {
        let ptr = errno_ptr();
        // SAFETY: `ptr` is either null or points to this thread's `errno`.
        let saved_errno = if ptr.is_null() { 0 } else { unsafe { *ptr } };
        let fd = PIPE_WRITE_FD.load(Ordering::Acquire);
        if fd >= 0 {
            let byte = encode(sig);
            // SAFETY: `write(2)` is POSIX async-signal-safe; `fd` is a
            // non-blocking pipe write end and `&byte` is a 1-byte stack slot.
            let _ = unsafe { libc::write(fd, (&raw const byte).cast::<libc::c_void>(), 1) };
        }
        if !ptr.is_null() {
            // SAFETY: restores the thread's original `errno`.
            unsafe { *ptr = saved_errno };
        }
    }

    pub(super) fn is_ignored(sig: libc::c_int) -> bool {
        // SAFETY: querying current disposition with a null `act` pointer does
        // not install a handler or mutate process state.
        let mut old: libc::sigaction = unsafe { std::mem::zeroed() };
        if unsafe { libc::sigaction(sig, std::ptr::null(), &raw mut old) } != 0 {
            return false;
        }
        old.sa_sigaction == libc::SIG_IGN
    }

    fn configure_pipe_fd(fd: libc::c_int) -> io::Result<()> {
        // SAFETY: `fcntl` on a newly opened pipe descriptor with standard flags.
        unsafe {
            let fd_flags = libc::fcntl(fd, libc::F_GETFD);
            if fd_flags < 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::fcntl(fd, libc::F_SETFD, fd_flags | libc::FD_CLOEXEC) < 0 {
                return Err(io::Error::last_os_error());
            }
            let status_flags = libc::fcntl(fd, libc::F_GETFL);
            if status_flags < 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::fcntl(fd, libc::F_SETFL, status_flags | libc::O_NONBLOCK) < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    fn install_signal(
        sig: libc::c_int,
        respect_ignore: bool,
    ) -> io::Result<Option<(libc::c_int, libc::sigaction)>> {
        // SAFETY: `sigaction` with null `act` reads the existing disposition.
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
        // SAFETY: `handle_signal` is strictly async-signal-safe and `sa_mask`
        // is initialized via `sigemptyset`.
        unsafe {
            libc::sigemptyset(&raw mut action.sa_mask);
            if libc::sigaction(sig, &raw const action, &raw mut old) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(Some((sig, old)))
    }

    fn restore_signals(saved: &[(libc::c_int, libc::sigaction)]) {
        for (sig, old) in saved {
            // SAFETY: restores the exact `sigaction` returned earlier by the OS.
            unsafe {
                let _ = libc::sigaction(*sig, old, std::ptr::null_mut());
            }
        }
    }

    pub(super) struct Watcher {
        read_fd: libc::c_int,
        write_fd: libc::c_int,
        received: AtomicU8,
        saved: Vec<(libc::c_int, libc::sigaction)>,
    }

    impl Watcher {
        pub(super) fn install(mask: ShutdownMask) -> io::Result<Self> {
            if INSTALLED
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "shutdown signal watcher is already installed",
                ));
            }

            let mut fds = [-1 as libc::c_int; 2];
            // SAFETY: `fds` is a valid 2-element array for `pipe(2)`.
            if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
                INSTALLED.store(false, Ordering::Release);
                return Err(io::Error::last_os_error());
            }
            let [read_fd, write_fd] = fds;
            if let Err(error) =
                configure_pipe_fd(read_fd).and_then(|()| configure_pipe_fd(write_fd))
            {
                // SAFETY: closes the descriptors opened above before failing.
                unsafe {
                    libc::close(read_fd);
                    libc::close(write_fd);
                }
                INSTALLED.store(false, Ordering::Release);
                return Err(error);
            }

            PIPE_WRITE_FD.store(write_fd, Ordering::Release);

            let mut saved = Vec::with_capacity(3);
            let specs = [
                (mask.interrupt, libc::SIGINT, true),
                (mask.terminate, libc::SIGTERM, false),
                (mask.hangup, libc::SIGHUP, true),
            ];
            for (enabled, sig, respect_ignore) in specs {
                if !enabled {
                    continue;
                }
                match install_signal(sig, respect_ignore) {
                    Ok(Some(previous)) => saved.push(previous),
                    Ok(None) => {}
                    Err(error) => {
                        restore_signals(&saved);
                        PIPE_WRITE_FD.store(-1, Ordering::Release);
                        // SAFETY: closes the descriptors owned by this failed install.
                        unsafe {
                            libc::close(read_fd);
                            libc::close(write_fd);
                        }
                        INSTALLED.store(false, Ordering::Release);
                        return Err(error);
                    }
                }
            }

            Ok(Self {
                read_fd,
                write_fd,
                received: AtomicU8::new(CODE_NONE),
                saved,
            })
        }

        pub(super) fn received(&self) -> Option<ShutdownSignal> {
            if let Some(sig) = decode(self.received.load(Ordering::Acquire)) {
                return Some(sig);
            }
            let mut byte = CODE_NONE;
            loop {
                // SAFETY: non-blocking read into a 1-byte stack buffer.
                let n =
                    unsafe { libc::read(self.read_fd, (&raw mut byte).cast::<libc::c_void>(), 1) };
                if n > 0 {
                    if let Some(sig) = decode(byte) {
                        let _ = self.received.compare_exchange(
                            CODE_NONE,
                            byte,
                            Ordering::AcqRel,
                            Ordering::Acquire,
                        );
                        return decode(self.received.load(Ordering::Acquire)).or(Some(sig));
                    }
                    continue;
                }
                return decode(self.received.load(Ordering::Acquire));
            }
        }

        pub(super) fn wait(&self) -> Option<ShutdownSignal> {
            if let Some(sig) = self.received() {
                return Some(sig);
            }
            loop {
                let mut pfd = libc::pollfd {
                    fd: self.read_fd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                // SAFETY: `pfd` is a valid single-element array for `poll(2)`.
                let rc = unsafe { libc::poll(&raw mut pfd, 1, -1) };
                if let Some(sig) = self.received() {
                    return Some(sig);
                }
                if rc < 0 {
                    let err = io::Error::last_os_error();
                    if err.kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    return None;
                }
            }
        }

        pub(super) fn wait_timeout(&self, timeout: Duration) -> Option<ShutdownSignal> {
            if let Some(sig) = self.received() {
                return Some(sig);
            }
            if timeout.is_zero() {
                return None;
            }
            let deadline = Instant::now() + timeout;
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return self.received();
                }
                let raw_ms = i32::try_from(remaining.as_millis()).unwrap_or(i32::MAX);
                let poll_ms = if raw_ms == 0 { 1 } else { raw_ms };
                let mut pfd = libc::pollfd {
                    fd: self.read_fd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                // SAFETY: `pfd` is a valid single-element array for `poll(2)`.
                let rc = unsafe { libc::poll(&raw mut pfd, 1, poll_ms) };
                if let Some(sig) = self.received() {
                    return Some(sig);
                }
                if rc == 0 {
                    return self.received();
                }
                if rc < 0 {
                    let err = io::Error::last_os_error();
                    if err.kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    return None;
                }
            }
        }
    }

    impl Drop for Watcher {
        fn drop(&mut self) {
            restore_signals(&self.saved);
            PIPE_WRITE_FD.store(-1, Ordering::SeqCst);
            // SAFETY: closes the descriptors owned exclusively by this watcher.
            unsafe {
                libc::close(self.read_fd);
                libc::close(self.write_fd);
            }
            INSTALLED.store(false, Ordering::Release);
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::{ShutdownMask, ShutdownSignal};
    use std::{
        io,
        sync::{
            Condvar, Mutex, OnceLock, PoisonError,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, SetConsoleCtrlHandler,
    };

    /// How long a console close is held for cleanup. Windows ends the process
    /// itself, usually after five seconds, so this only bounds a system set to
    /// wait longer.
    const CLOSE_GRACE: Duration = Duration::from_secs(10);

    struct State {
        mask: ShutdownMask,
        received: Option<ShutdownSignal>,
    }

    static INSTALLED: AtomicBool = AtomicBool::new(false);
    static STATE: OnceLock<(Mutex<State>, Condvar)> = OnceLock::new();

    fn state() -> &'static (Mutex<State>, Condvar) {
        STATE.get_or_init(|| {
            (
                Mutex::new(State {
                    mask: ShutdownMask::ALL,
                    received: None,
                }),
                Condvar::new(),
            )
        })
    }

    /// Records the first watched event and wakes the waiters. `None` leaves the
    /// event to the default handler, which ends the process.
    pub(super) fn record(ctrl_type: u32) -> Option<ShutdownSignal> {
        let (lock, condvar) = state();
        let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
        let signal = match ctrl_type {
            CTRL_C_EVENT | CTRL_BREAK_EVENT if guard.mask.interrupt => ShutdownSignal::Interrupt,
            CTRL_CLOSE_EVENT if guard.mask.hangup => ShutdownSignal::Hangup,
            _ => return None,
        };
        if guard.received.is_some() {
            // Second Ctrl-C / break falls back to default OS termination.
            return None;
        }
        guard.received = Some(signal);
        condvar.notify_all();
        Some(signal)
    }

    pub(super) unsafe extern "system" fn handler(ctrl_type: u32) -> i32 {
        match record(ctrl_type) {
            Some(ShutdownSignal::Hangup) => {
                // Windows ends the process as soon as a close handler returns,
                // so hold this thread while the others clean up. The process
                // exiting on its own ends the wait.
                std::thread::sleep(CLOSE_GRACE);
                1
            }
            Some(_) => 1,
            None => 0,
        }
    }

    pub(super) struct Watcher;

    impl Watcher {
        pub(super) fn install(mask: ShutdownMask) -> io::Result<Self> {
            if INSTALLED
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "shutdown signal watcher is already installed",
                ));
            }
            let (lock, _) = state();
            {
                let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
                guard.mask = mask;
                guard.received = None;
            }
            // SAFETY: `handler` matches the Win32 `PHANDLER_ROUTINE` signature.
            if unsafe { SetConsoleCtrlHandler(Some(handler), 1) } == 0 {
                INSTALLED.store(false, Ordering::Release);
                return Err(io::Error::last_os_error());
            }
            Ok(Self)
        }

        pub(super) fn received(&self) -> Option<ShutdownSignal> {
            let (lock, _) = state();
            lock.lock().unwrap_or_else(PoisonError::into_inner).received
        }

        pub(super) fn wait(&self) -> Option<ShutdownSignal> {
            let (lock, condvar) = state();
            let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
            while guard.received.is_none() {
                guard = condvar.wait(guard).unwrap_or_else(PoisonError::into_inner);
            }
            guard.received
        }

        pub(super) fn wait_timeout(&self, timeout: Duration) -> Option<ShutdownSignal> {
            let (lock, condvar) = state();
            let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
            if guard.received.is_some() || timeout.is_zero() {
                return guard.received;
            }
            let deadline = Instant::now() + timeout;
            while guard.received.is_none() {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break;
                }
                let (next, _) = condvar
                    .wait_timeout(guard, remaining)
                    .unwrap_or_else(PoisonError::into_inner);
                guard = next;
            }
            guard.received
        }
    }

    impl Drop for Watcher {
        fn drop(&mut self) {
            {
                let (lock, _) = state();
                let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
                if guard.received == Some(ShutdownSignal::Hangup) {
                    // The close handler is still holding the process open.
                    // Unregistering could wait for it, and with it the cleanup
                    // it is there to allow. The process is ending: leave it.
                    return;
                }
                // An event from here on goes to the default handler.
                guard.mask = ShutdownMask {
                    interrupt: false,
                    terminate: false,
                    hangup: false,
                };
            }
            // SAFETY: removes the handler registered in `install`.
            unsafe {
                let _ = SetConsoleCtrlHandler(Some(handler), 0);
            }
            INSTALLED.store(false, Ordering::Release);
        }
    }
}

#[cfg(not(any(unix, windows)))]
mod fallback {
    use super::{ShutdownMask, ShutdownSignal};
    use std::{io, thread, time::Duration};

    pub(super) struct Watcher;

    impl Watcher {
        pub(super) fn install(_mask: ShutdownMask) -> io::Result<Self> {
            Ok(Self)
        }

        pub(super) fn received(&self) -> Option<ShutdownSignal> {
            None
        }

        pub(super) fn wait(&self) -> Option<ShutdownSignal> {
            loop {
                thread::park();
            }
        }

        pub(super) fn wait_timeout(&self, timeout: Duration) -> Option<ShutdownSignal> {
            thread::sleep(timeout);
            None
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
