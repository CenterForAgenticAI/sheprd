//! The CLI owns one foreground tunnel. Keep asynchronous signal handlers
//! away from Child, file operations and locks. The supervising thread does
//! the same cleanup on interruption as on an ordinary return.

#![allow(unsafe_code)]

use std::{
    io,
    process::ExitCode,
    sync::atomic::{AtomicI32, Ordering},
};

static SIGNAL: AtomicI32 = AtomicI32::new(0);

extern "C" fn record(signal: libc::c_int) {
    SIGNAL.store(signal, Ordering::Relaxed);
}

pub(super) struct Interrupt(Vec<(libc::c_int, libc::sigaction)>);

impl Interrupt {
    /// Called once at CLI entry, before creating any resources or threads.
    pub(super) fn catch() -> io::Result<Self> {
        let mut guard = Self(Vec::new());
        SIGNAL.store(0, Ordering::Relaxed);
        // SAFETY: std has no signal disposition API. A zeroed sigaction
        // with an initialized empty mask and a C handler is valid on Unix.
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = record as *const () as libc::sighandler_t;
        action.sa_flags = libc::SA_RESTART;
        unsafe { libc::sigemptyset(&raw mut action.sa_mask) };
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGQUIT] {
            let mut old = std::mem::MaybeUninit::uninit();
            // SAFETY: sigaction writes the previous disposition on success.
            if unsafe { libc::sigaction(signal, &action, old.as_mut_ptr()) } != 0 {
                return Err(io::Error::last_os_error());
            }
            guard.0.push((signal, unsafe { old.assume_init() }));
        }
        Ok(guard)
    }
}

pub(super) fn status() -> Option<ExitCode> {
    let signal = SIGNAL.load(Ordering::Relaxed);
    (signal != 0).then(|| ExitCode::from(128 + signal as u8))
}

impl Drop for Interrupt {
    fn drop(&mut self) {
        for (signal, old) in &self.0 {
            // SAFETY: restore only dispositions saved by successful calls.
            unsafe { libc::sigaction(*signal, old, std::ptr::null_mut()) };
        }
    }
}
