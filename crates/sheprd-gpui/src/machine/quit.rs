//! Saving or gracefully shutting down machines as the app quits.
//!
//! On macOS, GPUI gives its quit handlers 200 ms, so this adds
//! `applicationShouldTerminate:` to AppKit's delegate to hold quit until
//! machines finish saving or shutting down.
//!
//! On Linux, GPUI's `on_app_quit` async hook closes admission (`vm::close`),
//! gracefully shuts down running KVM guests via ACPI (with a bounded grace
//! period), and force-stops any guest that does not exit in time so app quit
//! never hangs and never leaks QEMU/`swtpm` child processes.
#![cfg_attr(target_os = "macos", allow(unsafe_code))]

use super::vm;
#[cfg(any(target_os = "macos", test))]
use super::{metadata::MachineCapabilities, vm::Status};
use gpui::App;
#[cfg(target_os = "macos")]
use gpui::AsyncApp;
#[cfg(target_os = "macos")]
use objc2::{
    MainThreadMarker, ffi,
    runtime::{AnyClass, AnyObject, Imp, Sel},
    sel,
};
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSApplication, NSApplicationTerminateReply};
#[cfg(target_os = "macos")]
use objc2_foundation::NSAppleEventManager;
#[cfg(target_os = "macos")]
use std::collections::{HashMap, HashSet};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

/// How often the quit looks at the saves/shutdowns, and how long it waits for
/// them. A save stuck past this loses that machine's state, not the user's quit.
pub(super) const POLL: Duration = Duration::from_millis(100);
#[cfg(target_os = "macos")]
const LIMIT: Duration = Duration::from_secs(120);
/// Maximum time a guest without save/restore gets to complete graceful ACPI
/// shutdown on macOS before it is force-stopped so app quit never hangs.
#[cfg(any(target_os = "macos", test))]
const SHUTDOWN_GRACE: Duration = Duration::from_secs(15);
/// Bounded ACPI wait on Linux inside GPUI's ~200 ms `on_app_quit` budget before
/// synchronous force-stop ensures zero QEMU/`swtpm` children survive quit.
#[cfg(target_os = "linux")]
const LINUX_QUIT_GRACE: Duration = Duration::from_millis(120);
#[cfg(target_os = "linux")]
const LINUX_QUIT_POLL: Duration = Duration::from_millis(20);

thread_local! {
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
    /// Set while saves/shutdowns hold the quit back, so a second quit does not
    /// start a second wait.
    #[cfg(target_os = "macos")]
    static WAITING: Cell<bool> = const { Cell::new(false) };
    /// Set once the quit wait is over, so the quit goes through whatever became
    /// of them: a machine whose save or shutdown failed must not hold the app
    /// forever.
    #[cfg(target_os = "macos")]
    static LEAVING: Cell<bool> = const { Cell::new(false) };
}

/// Installs the platform app-quit handler once.
pub(super) fn install(cx: &mut App) {
    if INSTALLED.replace(true) {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        install_macos();
    }
    #[cfg(target_os = "linux")]
    {
        install_linux(cx);
    }
}

#[cfg(target_os = "linux")]
fn install_linux(cx: &mut App) {
    cx.on_app_quit(|cx| {
        let running = vm::running();
        let app = cx.to_async();
        async move {
            if running.is_empty() {
                return;
            }
            vm::close();
            for name in &running {
                let _ = vm::shut_down(name);
            }
            let start = Instant::now();
            while start.elapsed() < LINUX_QUIT_GRACE && !vm::running().is_empty() {
                app.background_executor().timer(LINUX_QUIT_POLL).await;
            }
            vm::force_stop_all_sync();
        }
    })
    .detach();
}

#[cfg(target_os = "macos")]
fn install_macos() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let application = NSApplication::sharedApplication(mtm);
    let Some(delegate) = application.delegate() else {
        return;
    };
    let object: &AnyObject = (*delegate).as_ref();
    let class: &AnyClass = object.class();
    let answer: extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> NSApplicationTerminateReply =
        should_terminate;
    // SAFETY: `answer` has the method's signature, which `types` spells: an
    // NSUInteger from self, the selector, and the sender. A class that has
    // the method already keeps its own.
    unsafe {
        let imp: Imp = std::mem::transmute(answer);
        let types = c"Q@:@";
        ffi::class_addMethod(
            std::ptr::from_ref(class).cast_mut(),
            sel!(applicationShouldTerminate:),
            imp,
            types.as_ptr(),
        );
    }
    // AppKit may note what a delegate answers as it is set.
    application.setDelegate(Some(&delegate));
}

#[cfg(target_os = "macos")]
extern "C-unwind" fn should_terminate(
    _: &AnyObject,
    _: Sel,
    _: &AnyObject,
) -> NSApplicationTerminateReply {
    let running = vm::running();
    let app = vm::app().filter(|_| !running.is_empty() && !LEAVING.get());
    let Some(app) = app else {
        return NSApplicationTerminateReply::TerminateNow;
    };
    let event = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent();
    let way = if event.is_some() {
        Way::Reply
    } else {
        Way::Again
    };
    if !WAITING.replace(true) {
        vm::close();
        wait_macos(app, running, way);
    }
    match way {
        Way::Reply => NSApplicationTerminateReply::TerminateLater,
        Way::Again => NSApplicationTerminateReply::TerminateCancel,
    }
}

/// How a quit held back for saves or shutdowns goes on on macOS.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// AppKit is waiting for the answer.
    Reply,
    /// The quit was cancelled, so the app quits again.
    Again,
}

/// What the quit does about a machine it holds for, given its capabilities,
/// whether it was already asked to save/stop, and how long a graceful shutdown
/// has been running.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Done,
    Suspend,
    ShutDown,
    ForceStop,
    Wait,
}

#[cfg(any(target_os = "macos", test))]
fn step(
    status: &Status,
    capabilities: MachineCapabilities,
    asked: bool,
    shutdown_elapsed: Option<Duration>,
    forced: bool,
) -> Step {
    match status {
        // A machine on its way up cannot save yet, and one resuming has
        // already given up its old state, so it is waited for.
        Status::Starting | Status::Saving => Step::Wait,
        Status::Running if capabilities.save_restore => {
            if !asked {
                Step::Suspend
            } else {
                Step::Done
            }
        }
        Status::Running if capabilities.graceful_shutdown => match shutdown_elapsed {
            None => Step::ShutDown,
            Some(elapsed) if elapsed < SHUTDOWN_GRACE => Step::Wait,
            Some(_) if !forced => Step::ForceStop,
            Some(_) => Step::Done,
        },
        Status::Running => {
            if !forced {
                Step::ForceStop
            } else {
                Step::Done
            }
        }
        Status::Stopped | Status::Failed(_) => Step::Done,
    }
}

#[cfg(target_os = "macos")]
async fn drain_running(waiter: AsyncApp, names: Vec<super::Name>) {
    let start = Instant::now();
    let mut asked = HashSet::new();
    let mut shutting_down: HashMap<super::Name, Instant> = HashMap::new();
    let mut forced = HashSet::new();
    while start.elapsed() < LIMIT {
        let mut held = false;
        for name in &names {
            let capabilities = vm::live_capabilities(name).unwrap_or_default();
            let shutdown_elapsed = shutting_down.get(name).map(Instant::elapsed);
            match step(
                &vm::status(name),
                capabilities,
                asked.contains(name),
                shutdown_elapsed,
                forced.contains(name),
            ) {
                Step::Done => {}
                Step::Suspend => {
                    asked.insert(name.clone());
                    let _ = waiter.update(|cx| {
                        if let Err(error) = vm::suspend(name, cx) {
                            tracing::warn!(%name, %error, "Cannot suspend machine on quit");
                        }
                    });
                    held = true;
                }
                Step::ShutDown => {
                    shutting_down.insert(name.clone(), Instant::now());
                    if let Err(error) = vm::shut_down(name) {
                        tracing::warn!(%name, %error, "Graceful shutdown failed on quit; force stopping");
                        forced.insert(name.clone());
                        let _ = waiter.update(|cx| vm::force_stop_running(name, cx));
                    }
                    held = true;
                }
                Step::ForceStop => {
                    forced.insert(name.clone());
                    let _ = waiter.update(|cx| vm::force_stop_running(name, cx));
                    held = true;
                }
                Step::Wait => held = true,
            }
        }
        if !held {
            break;
        }
        waiter.background_executor().timer(POLL).await;
    }
}

/// Saves or gracefully shuts down each machine of `names`, which [`vm::close`]
/// keeps from growing, and lets the app go once none is left. One whose save
/// or shutdown failed or outlasted its budget never holds the user's quit.
#[cfg(target_os = "macos")]
fn wait_macos(app: AsyncApp, names: Vec<super::Name>, way: Way) {
    let waiter = app.clone();
    app.spawn(async move |_: &mut AsyncApp| {
        drain_running(waiter.clone(), names).await;
        WAITING.set(false);
        LEAVING.set(true);
        match way {
            Way::Again => {
                let _ = waiter.update(|cx| cx.quit());
            }
            Way::Reply => {
                if let Some(mtm) = MainThreadMarker::new() {
                    NSApplication::sharedApplication(mtm).replyToApplicationShouldTerminate(true);
                }
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests;
