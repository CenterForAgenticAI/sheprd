//! On-demand lazy image fetching over a chat connection (`Command::LoadMedia`),
//! deduplicated per pane and prioritizing images currently visible on screen.

use super::ChatPane;

impl ChatPane {
    /// Applies any `ServerMessage::Media` replies received on this poll tick,
    /// queuing successful payloads for background verification/caching/decoding
    /// and resolving missing media to a clean failure placeholder.
    pub(super) fn apply_received_media(&mut self) -> bool {
        let mut changed = false;
        for (media_id, maybe_image) in self.session.take_received_media() {
            match maybe_image {
                Some(image) if image.validate_inline() => {
                    changed |= self.prepared.visuals.deliver_remote_media(&media_id, image);
                }
                _ => {
                    let failed = self.prepared.visuals.fail_remote_media(&media_id);
                    if !failed.is_empty() {
                        changed = true;
                        for visual_id in failed {
                            let entries: Vec<_> = self.prepared.drawing(visual_id).collect();
                            for entry in entries {
                                self.remeasure(entry);
                            }
                        }
                    }
                }
            }
        }
        changed
    }

    /// Sends deduplicated `Command::LoadMedia` requests for local-cache misses,
    /// prioritizing images currently visible in the viewport.
    pub(crate) fn flush_media_requests(&mut self) -> bool {
        if self.link.is_none() || !self.session.welcomed() {
            return false;
        }
        let pending = self.prepared.visuals.pending_remote_media();
        if pending.is_empty() {
            return false;
        }
        let mut sent_any = false;
        for media_id in pending {
            let Some(message) = self.session.request_media(&media_id) else {
                continue;
            };
            let Some((_, link)) = &self.link else {
                self.session.cancel_media_request(&media_id);
                break;
            };
            if link.send(message).is_err() {
                self.session.cancel_media_request(&media_id);
                break;
            }
            sent_any = true;
        }
        sent_any
    }
}
