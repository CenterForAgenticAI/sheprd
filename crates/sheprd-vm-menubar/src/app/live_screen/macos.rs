//! The screen as the `NSView` that shows the machine service's frames.

use gpui::{App, IntoElement, NativeView, Window};
use sheprd_vm_menubar::{
    capture::Pixels, guest_view::GuestView, overview::MachineView, viewer::HumanLeases,
};

/// A machine's screen embedded in the window. The handle to it goes first,
/// so the window lets go of the view before its stream stops.
pub(crate) struct LiveScreen {
    native: NativeView,
    guest: GuestView,
}

impl LiveScreen {
    pub(crate) fn open(
        machine: &MachineView,
        leases: HumanLeases,
        broker: std::path::PathBuf,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Self> {
        let guest = GuestView::open(&machine.name, machine.offline, leases, broker)?;
        // SAFETY: the pointer is to a live NSView in no view hierarchy, which
        // `guest` keeps alive for longer than the window's handle to it.
        #[allow(unsafe_code)]
        let native = unsafe { NativeView::new(guest.as_ptr(), window, cx) };
        match native {
            Ok(native) => Some(Self { native, guest }),
            Err(error) => {
                tracing::warn!(%error, "Could not embed the machine's screen");
                None
            }
        }
    }

    pub(crate) fn matches(&self, machine: &MachineView) -> bool {
        self.machine() == machine.name && self.guest.current(machine.offline)
    }

    pub(crate) fn machine(&self) -> &str {
        self.guest.machine()
    }

    pub(crate) fn element(&self) -> impl IntoElement {
        self.native.clone()
    }

    /// See [`GuestView::keep_up`].
    pub(crate) fn keep_up(&self) {
        self.guest.keep_up();
    }

    pub(crate) fn status(&self) -> Option<&'static str> {
        self.guest.status()
    }

    pub(crate) fn guest_size(&self) -> Option<(u32, u32)> {
        self.guest.guest_size()
    }

    /// The screen as it is, to be read off the UI thread.
    pub(crate) fn snapshot(
        &self,
        _: &App,
    ) -> Option<impl FnOnce() -> Option<Pixels> + Send + use<>> {
        let frame = self.guest.snapshot_frame()?;
        Some(move || {
            let read = frame.into_rgb()?;
            Some(Pixels {
                width: read.width,
                height: read.height,
                rgb: read.rgb,
            })
        })
    }
}
