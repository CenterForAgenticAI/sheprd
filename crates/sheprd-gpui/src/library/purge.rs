//! Purging old files: a dialog that counts the copies older than an age
//! here and on each connected machine, and removes them once confirmed.
//! Captions, links, and thumbnails stay listed.
use super::service::{self, Remote, Service, Swept};
use crate::{
    SheprdWindow,
    automations::bytes,
    i18n::fl,
    menu::Page,
    remote::dialog::{Tone, button},
    window::Flash,
};
use gpui::{prelude::*, *};
use sheprd_library::Purged;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// The ages offered, in days.
pub(super) const AGES: [i64; 4] = [30, 90, 180, 365];

/// The open question.
pub(crate) struct Purge {
    pub(super) days: i64,
    /// The time the count was made for, which the purge uses too, so it
    /// removes what it said it would.
    pub(super) before: i64,
    /// `None` while the machines are being asked.
    pub(super) counted: Option<Vec<Swept>>,
    /// The machines asked; only those that answered are purged.
    pub(super) asked: Vec<Remote>,
    pub(super) _count: Option<Task<()>>,
}

impl Purge {
    /// Whether this computer, and which machines, were counted: what the
    /// person confirms.
    pub(super) fn counted_on(&self) -> (bool, Vec<Remote>) {
        let counted = self.counted.as_deref().unwrap_or_default();
        let local = counted
            .iter()
            .any(|(host, result)| host.is_none() && result.is_ok());
        // Answers come in the order the machines were asked.
        let answers = counted.iter().filter(|(host, _)| host.is_some());
        let remotes = self
            .asked
            .iter()
            .zip(answers)
            .filter(|(_, (_, result))| result.is_ok())
            .map(|(remote, _)| remote.clone())
            .collect();
        (local, remotes)
    }

    pub(super) fn total(&self) -> Option<Purged> {
        let mut total = Purged::default();
        for (_, result) in self.counted.as_ref()? {
            if let Ok(purged) = result {
                total += *purged;
            }
        }
        Some(total)
    }
}

/// The machines that did not answer, by name.
fn silent(swept: &[Swept]) -> Vec<String> {
    swept
        .iter()
        .filter(|(_, result)| result.is_err())
        .map(|(host, _)| {
            host.as_deref().map_or_else(
                || fl!("library-this-computer"),
                |host| crate::notifications::safe_text(host, 60),
            )
        })
        .collect()
}

impl SheprdWindow {
    pub(crate) fn ask_to_purge_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.page.is_some() || !self.open_menu(window, cx) {
            return;
        }
        self.menu.page = Some(Page::PurgeLibrary);
        self.count_library_purge(AGES[1], cx);
    }

    /// Asks every machine what is older than `days`.
    pub(super) fn count_library_purge(&mut self, days: i64, cx: &mut Context<Self>) {
        let before = chrono::Utc::now().timestamp_millis() - days * DAY_MS;
        let asked = cx
            .try_global::<Service>()
            .map(Service::remotes)
            .unwrap_or_default();
        let counting = cx.try_global::<Service>().map(|service| {
            let (path, remotes) = (service.path().to_owned(), asked.clone());
            cx.background_executor()
                .spawn(async move { service::purge(&path, true, &remotes, before, true) })
        });
        let count = counting.map(|counting| {
            cx.spawn(async move |this, cx| {
                let counted = counting.await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(purge) = &mut this.menu.library_purge
                        && purge.before == before
                    {
                        purge.counted = Some(counted);
                        cx.notify();
                    }
                });
            })
        });
        self.menu.library_purge = Some(Purge {
            days,
            before,
            counted: None,
            asked,
            _count: count,
        });
        cx.notify();
    }

    /// Removes what was counted. Does nothing until there is a count, or
    /// when there is nothing to remove.
    pub(crate) fn confirm_library_purge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ready = self
            .menu
            .library_purge
            .as_ref()
            .and_then(Purge::total)
            .is_some_and(|total| total.files > 0);
        if !ready {
            return;
        }
        let purge = self.menu.library_purge.take();
        self.dismiss_menu(window, cx);
        let (Some(purge), Some(service)) = (purge, cx.try_global::<Service>()) else {
            return;
        };
        let (path, before) = (service.path().to_owned(), purge.before);
        // A machine that came back since was not counted, so it is left.
        let (local, remotes) = purge.counted_on();
        let unasked = purge.counted.as_deref().map(silent).unwrap_or_default();
        self.show_flash(Flash::success(fl!("library-purging")), cx);
        let purging = cx
            .background_executor()
            .spawn(async move { service::purge(&path, local, &remotes, before, false) });
        cx.spawn(async move |this, cx| {
            let swept = purging.await;
            let _ = this.update(cx, |this, cx| {
                let mut total = Purged::default();
                for (_, result) in &swept {
                    if let Ok(purged) = result {
                        total += *purged;
                    }
                }
                let done = fl!(
                    "library-purge-done",
                    count = total.files,
                    size = bytes(total.bytes)
                );
                let silent = [unasked, silent(&swept)].concat();
                let flash = if silent.is_empty() {
                    Flash::success(done)
                } else {
                    Flash::warning(format!(
                        "{done} {}",
                        fl!("library-purge-silent", hosts = silent.join(", "))
                    ))
                };
                this.show_flash(flash, cx);
            });
        })
        .detach();
    }

    pub(crate) fn render_library_purge(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let look = self.library_look();
        let Some(purge) = &self.menu.library_purge else {
            return div();
        };
        let total = purge.total();
        let ready = total.is_some_and(|total| total.files > 0);
        let sum = match total {
            None => fl!("library-purge-counting"),
            Some(total) if total.files == 0 => fl!("library-purge-nothing"),
            Some(total) => fl!(
                "library-purge-count",
                count = total.files,
                size = bytes(total.bytes)
            ),
        };
        let silent = purge.counted.as_deref().map(silent).unwrap_or_default();
        div()
            .debug_selector(|| "library-purge-dialog".into())
            .flex()
            .flex_col()
            .p(px(8.))
            .gap(px(12.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("library-purge-title")),
            )
            .child(
                div()
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("library-purge-detail")),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(AGES.into_iter().map(|days| {
                        look.pill(format!("library-purge-{days}"), purge.days == days)
                            .child(fl!("library-purge-age", days = days))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.count_library_purge(days, cx);
                            }))
                    })),
            )
            .child(
                div()
                    .debug_selector(|| "library-purge-sum".into())
                    .child(sum),
            )
            .when(!silent.is_empty(), |body| {
                body.child(
                    div()
                        .text_color(rgb(theme.subtext()))
                        .child(fl!("library-purge-silent", hosts = silent.join(", "))),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        button(
                            theme,
                            "library-purge-cancel",
                            fl!("library-purge-cancel"),
                            Tone::Plain,
                            true,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.dismiss_menu(window, cx);
                        })),
                    )
                    .child(
                        button(
                            theme,
                            "library-purge-submit",
                            fl!("library-purge-submit"),
                            Tone::Danger,
                            ready,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.confirm_library_purge(window, cx);
                        })),
                    ),
            )
    }
}
