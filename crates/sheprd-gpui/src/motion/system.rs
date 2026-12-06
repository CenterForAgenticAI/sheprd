//! The system's Reduce Motion setting, passed on to GPUI's own switch
//! ([`gpui::App::set_reduce_motion`]). While it is on, every GPUI animation
//! draws at rest: a repeating one on its first frame, a one-shot one at its
//! end, and neither asks for further frames. Views that draw their own motion
//! read [`gpui::App::reduce_motion`] to rest as well.

use gpui::App;

/// Follows the system setting from now on: reads it once, then again each
/// time the system says it changed. Only macOS is read so far.
pub(crate) fn follow(cx: &mut App) {
    #[cfg(target_os = "macos")]
    {
        macos::follow(cx);
        super::power::follow(cx);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = cx;
}

/// System Settings > Accessibility > Display > Reduce motion.
#[cfg(target_os = "macos")]
mod macos {
    // Observing a workspace notification needs a block AppKit calls back.
    #![allow(unsafe_code)]

    use block2::RcBlock;
    use gpui::App;
    use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
    use objc2_foundation::{NSNotification, NSOperationQueue};
    use std::ptr::NonNull;

    fn reduced() -> bool {
        NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }

    pub(super) fn follow(cx: &mut App) {
        super::super::power::set_system(reduced(), cx);
        let app = cx.to_async();
        let changed = RcBlock::new(move |_: NonNull<NSNotification>| {
            // AppKit calls this from the run loop. Handing the change to
            // GPUI's executor applies it in GPUI's own turn, never while the
            // app is already borrowed.
            let update = app.clone();
            app.foreground_executor()
                .spawn(async move {
                    update.update(|cx| super::super::power::set_system(reduced(), cx))
                })
                .detach();
        });
        // AppKit posts this when any display accessibility option changes,
        // Reduce Motion among them.
        // SAFETY: a nil object matches the workspace's own posts. The main
        // queue runs the block on the main thread, where GPUI's executor and
        // AsyncApp belong; the center keeps a copy of the block.
        let observer = unsafe {
            NSWorkspace::sharedWorkspace()
                .notificationCenter()
                .addObserverForName_object_queue_usingBlock(
                    Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
                    None,
                    Some(&NSOperationQueue::mainQueue()),
                    &changed,
                )
        };
        // The app follows the setting for as long as it runs.
        std::mem::forget(observer);
    }
}
