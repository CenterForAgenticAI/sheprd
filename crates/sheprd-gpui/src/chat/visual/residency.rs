//! A transcript may hold hundreds of screenshots. Keep their reload keys,
//! and give recently displayed pixels a short grace period for backscroll.
use crate::chat::visual::{Output, Phase, Shown, Source, VisualId, Visuals};
use gpui::RenderImage;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const SWEEP: Duration = Duration::from_secs(5);

impl Output {
    /// Bytes of its texture; code has none.
    pub(super) fn texture_bytes(&self) -> usize {
        match self {
            Self::Image(drawn) => drawn.texture.as_bytes(0).map_or(usize::MAX, |bytes| {
                bytes.len().saturating_mul(drawn.texture.frame_count())
            }),
            Self::Thumbnail(preview) => preview
                .image
                .as_ref()
                .as_ref()
                .ok()
                .and_then(|drawn| drawn.texture.as_bytes(0))
                .map_or(0, |bytes| bytes.len()),
            Self::Evicted { .. } | Self::Code(_) | Self::LazyMediaMiss { .. } => 0,
        }
    }

    pub(super) fn texture(self) -> Option<Arc<RenderImage>> {
        match self {
            Self::Image(drawn) => Some(drawn.texture),
            Self::Thumbnail(preview) => preview
                .image
                .as_ref()
                .as_ref()
                .ok()
                .map(|drawn| drawn.texture.clone()),
            Self::Evicted { .. } | Self::Code(_) | Self::LazyMediaMiss { .. } => None,
        }
    }
}

impl Visuals {
    /// Include lazy pictures outside the viewport, without implicitly fetching
    /// web links that the user has not opened.
    pub(in crate::chat) fn browsable(&self, id: VisualId) -> bool {
        match self.shown(id) {
            Shown::Ready(_) => true,
            Shown::Failed(_) => false,
            Shown::Pending => self.items.get(&id).is_some_and(|item| {
                matches!(
                    item.source,
                    Some(Source::LazyImage { .. } | Source::LazyImageData { .. })
                )
            }),
        }
    }

    pub(in crate::chat) fn evicted_size(&self, id: VisualId) -> Option<(f32, f32)> {
        match self.items.get(&id)?.shown.as_ref()?.as_ref().ok()? {
            Output::Evicted { width, height } => Some((*width, *height)),
            _ => None,
        }
    }

    /// Two consecutive sweeps outside the viewport release both the CPU
    /// buffer and the atlas entry. Hidden panes have no fresh frame marks.
    pub(in crate::chat) fn trim_images(&mut self, now: Instant, shown: bool) {
        if self.next_image_sweep.is_none_or(|at| now < at) {
            return;
        }
        self.next_image_sweep = None;
        let visible = self.visible_images.get_mut();
        for (id, item) in &mut self.items {
            if !matches!(item.source, Some(Source::LazyImage { .. }))
                || !matches!(item.shown, Some(Ok(Output::Image(_))))
            {
                continue;
            }
            if shown && visible.contains(id) {
                item.checked_at = None;
            } else if item.checked_at.replace(now).is_some() {
                if let Some(Ok(Output::Image(drawn))) = item.shown.take() {
                    item.shown = Some(Ok(Output::Evicted {
                        width: drawn.width,
                        height: drawn.height,
                    }));
                    self.released.push(drawn.texture);
                }
                item.checked_at = None;
                item.phase = Phase::Queued;
                continue;
            }
            self.next_image_sweep = Some(now + SWEEP);
        }
    }
}
