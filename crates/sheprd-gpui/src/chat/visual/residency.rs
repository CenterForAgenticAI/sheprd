//! A transcript may hold hundreds of screenshots. Keep their reload keys,
//! and give recently displayed pixels a short grace period for backscroll.
use crate::chat::visual::{Output, Phase, Shown, Source, VisualId, Visuals};
use std::time::{Duration, Instant};

const SWEEP: Duration = Duration::from_secs(5);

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
                if let Some(Ok(drawn)) = item.shown.take() {
                    self.released.extend(drawn.texture());
                }
                item.checked_at = None;
                item.phase = Phase::Queued;
                continue;
            }
            self.next_image_sweep = Some(now + SWEEP);
        }
    }
}
