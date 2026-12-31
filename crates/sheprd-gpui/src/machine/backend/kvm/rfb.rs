//! A machine's screen as pictures GPUI draws, over the shared RFB client of
//! `sheprd-machine-screen`.

use crate::{
    display::recording::Feed,
    machine::{Error, Result},
};
use gpui::RenderImage;
use sheprd_machine_screen::rfb::Session;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

pub(crate) use sheprd_machine_screen::rfb::Input as RfbInput;

/// Snapshot of the latest guest screen ready for GPUI `img(frame.image.clone())`.
#[derive(Clone)]
pub(crate) struct RfbFrame {
    pub(crate) width: u16,
    pub(crate) height: u16,
    pub(crate) image: Arc<RenderImage>,
}

/// Live local RFB display session for one running KVM VM.
#[derive(Clone)]
pub(crate) struct RfbSession {
    pub(crate) feed: Feed,
    latest: Arc<Mutex<Option<RfbFrame>>>,
    session: Session,
}

impl RfbSession {
    /// Connects to `display_sock` on a background thread and invokes `on_frame`
    /// whenever a new framebuffer snapshot is ready.
    pub(crate) fn start(
        display_sock: PathBuf,
        on_frame: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        let latest = Arc::new(Mutex::new(None));
        let feed = Feed::default();
        let (shown, fed, over) = (Arc::clone(&latest), feed.clone(), feed.clone());
        let session = Session::start(
            display_sock,
            move |frame| {
                let (width, height) = (frame.width, frame.height);
                let Some(pixels) =
                    image::RgbaImage::from_raw(width.into(), height.into(), frame.bgra)
                else {
                    return;
                };
                // Already in the order GPUI draws, blue first.
                let image = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
                fed.bgra(Arc::clone(&image));
                if let Ok(mut shown) = shown.lock() {
                    *shown = Some(RfbFrame {
                        width,
                        height,
                        image,
                    });
                }
                on_frame();
            },
            move || over.end(),
        )
        .map_err(|source| Error::Framework(format!("cannot spawn RFB thread: {source}")))?;
        Ok(Self {
            feed,
            latest,
            session,
        })
    }

    /// Returns the most recent framebuffer snapshot, if any.
    pub(crate) fn frame(&self) -> Option<RfbFrame> {
        self.latest.lock().ok().and_then(|guard| guard.clone())
    }

    /// See [`Session::mark_drawn`].
    pub(crate) fn mark_drawn(&self) {
        self.session.mark_drawn();
    }

    /// Sends a pointer or keyboard event to the guest.
    pub(crate) fn send_input(&self, input: RfbInput) {
        self.session.send_input(input);
    }

    /// Stops the RFB session thread cleanly.
    pub(crate) fn close(&self) {
        self.session.close();
    }
}
