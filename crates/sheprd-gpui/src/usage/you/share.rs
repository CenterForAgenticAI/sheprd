//! Sharing the You page on X. X's new-post address cannot carry an image,
//! so the card is drawn off the UI thread, put on the clipboard, and saved
//! beside the person's downloads; then X opens with the post's text filled
//! in, and a toast says to paste the card.

use super::app_now;
use crate::{SheprdWindow, i18n::fl};
use gpui::{ClipboardItem, Context, Image, ImageFormat};
use sheprd_traces::habits::{Summary, card, share};
use std::path::{Path, PathBuf};

/// Where the card is saved: Downloads when there is one, else the
/// system's temporary directory.
fn folder() -> PathBuf {
    std::env::home_dir()
        .map(|home| home.join("Downloads")) // i18n: data
        .filter(|downloads| downloads.is_dir())
        .unwrap_or_else(std::env::temp_dir)
}

/// `Sheprd-You-30d-2026-12-09.png`.
fn name(summary: &Summary) -> String {
    format!(
        "Sheprd-You-{}-{}.png", // i18n: data
        summary.range.as_str(),
        chrono::Local::now().date_naive()
    )
}

/// Why the card could not be made.
#[derive(Debug)]
enum Failure {
    Draw(card::Error),
    Save(PathBuf, std::io::Error),
}

impl Failure {
    fn message(&self) -> String {
        match self {
            Self::Draw(error) => fl!("usage-you-share-draw-failed", error = error.to_string()),
            Self::Save(path, error) => fl!(
                "usage-you-share-save-failed",
                path = path.display().to_string(),
                error = error.to_string()
            ),
        }
    }
}

/// Draws the card and saves it in `folder`, returning its bytes and path.
fn draw(summary: &Summary, folder: &Path) -> Result<(Vec<u8>, PathBuf), Failure> {
    let png = card::png(summary).map_err(Failure::Draw)?;
    let path = folder.join(name(summary));
    std::fs::write(&path, &png).map_err(|error| Failure::Save(path.clone(), error))?;
    Ok((png, path))
}

impl SheprdWindow {
    pub(crate) fn usage_you_sharing(&self) -> bool {
        self.usage_you.sharing.is_some()
    }

    /// Copies and saves the card for the summary shown, then opens X.
    pub(super) fn share_usage_you(&mut self, cx: &mut Context<Self>) {
        if self.usage_you.sharing.is_some() {
            return;
        }
        let Some(shown) = self.usage_you.summary.clone() else {
            return;
        };
        let mut summary = (*shown).clone();
        summary.app = app_now(&shown, &self.usage_you.seen);
        let intent = share::intent(&summary);
        let work = cx
            .background_executor()
            .spawn(async move { draw(&summary, &folder()) });
        self.usage_you.sharing = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.usage_you.sharing = None;
                match result {
                    Ok((png, path)) => {
                        cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
                            ImageFormat::Png,
                            png,
                        )));
                        cx.open_url(&intent);
                        this.local_transfer_notice(
                            &fl!("usage-you-share-done-title"),
                            fl!("usage-you-share-done", path = path.display().to_string()),
                            cx,
                        );
                    }
                    Err(error) => this.local_transfer_notice(
                        &fl!("usage-you-share-failed-title"),
                        error.message(),
                        cx,
                    ),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{draw, name};
    use sheprd_traces::habits::{Query, Range, Summary, card};

    #[test]
    fn the_card_is_saved_under_a_dated_name() {
        let summary = Summary::empty(&Query::ending(Range::Week, 1_794_916_800_000, 0, None));
        assert!(name(&summary).starts_with("Sheprd-You-7d-"));
        let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        // A computer without fonts cannot draw; any other failure is a bug.
        match draw(&summary, dir.path()) {
            Ok((png, path)) => {
                assert!(png.starts_with(b"\x89PNG"));
                assert!(path.exists());
            }
            Err(error) => assert!(
                matches!(error, super::Failure::Draw(card::Error::NoFonts)),
                "{error:?}"
            ),
        }
    }
}
