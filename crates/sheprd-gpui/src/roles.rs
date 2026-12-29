//! Roles as the app shows them: the badge that says what an agent acts as
//! wherever the agent is drawn, and the person's roles, read once from
//! their files (`sheprd_client::roles`) and shared by every window.

use crate::{config::Theme, icons::AgentIcon};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Role, RoleBrief, RoleColor, RoleIcon};
use sheprd_client::roles::{self, Roles};
use std::{cell::Cell, path::PathBuf, sync::Arc};

/// What a badge's mark is drawn in: every fill is dark enough for it.
const INK: u32 = 0xff_ffff;

/// A role's mark: its icon on its color.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Badge {
    pub(crate) icon: RoleIcon,
    pub(crate) color: RoleColor,
}

impl From<&Role> for Badge {
    fn from(role: &Role) -> Self {
        Self {
            icon: role.icon,
            color: role.color,
        }
    }
}

impl Badge {
    /// Its fill. The same in every theme and apart from the terminal's
    /// colors, which say how an agent stands: a role never reads as one.
    pub(crate) const fn fill(self) -> u32 {
        match self.color {
            RoleColor::Orange => 0xb8_5418,
            RoleColor::Blue => 0x3b_6fd4,
            RoleColor::Teal => 0x12_807e,
            RoleColor::Purple => 0x7c_4dcc,
            RoleColor::Pink => 0xc2_407f,
            RoleColor::Slate | RoleColor::Other => 0x5b_6b80,
        }
    }

    /// Its color for a name written on the theme's own background, which
    /// needs text contrast even where colored marks make do with less.
    pub(crate) fn text(self, theme: &Theme) -> u32 {
        let chrome = [theme.background, theme.surface, theme.background];
        crate::contrast::ink_on_chrome(self.fill(), chrome, 4.5)
    }

    pub(crate) const fn path(self) -> &'static str {
        icon_path(self.icon)
    }

    pub(crate) fn element(self, size: f32) -> Div {
        div()
            .flex_none()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(size * 0.28))
            .bg(rgb(self.fill()))
            .child(self.glyph(size * 0.66))
    }

    /// Its icon alone, for a place its color fills already.
    pub(crate) fn glyph(self, size: f32) -> Svg {
        svg()
            .path(self.path())
            .flex_none()
            .size(px(size))
            .text_color(rgb(INK))
    }

    pub(crate) const fn ink(self) -> u32 {
        INK
    }
}

const fn icon_path(icon: RoleIcon) -> &'static str {
    match icon {
        RoleIcon::Hammer => "icons/hammer.svg",
        RoleIcon::Eye => "icons/eye.svg",
        RoleIcon::Shield => "icons/shield.svg",
        RoleIcon::Map => "icons/map.svg",
        RoleIcon::Bug => "icons/bug.svg",
        RoleIcon::Pencil => "icons/pencil.svg",
        RoleIcon::Search => "icons/search.svg",
        RoleIcon::Lightbulb => "icons/lightbulb.svg",
        RoleIcon::Chart => "icons/chart.svg",
        RoleIcon::Star | RoleIcon::Other => "icons/star.svg",
    }
}

/// What stands for an agent in a list: its role's badge while it has one,
/// its logo otherwise.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct AgentMark {
    pub(crate) icon: AgentIcon,
    pub(crate) role: Option<Badge>,
}

impl From<AgentIcon> for AgentMark {
    fn from(icon: AgentIcon) -> Self {
        Self { icon, role: None }
    }
}

impl AgentMark {
    /// Its mark, `size` square; a logo takes `color`.
    pub(crate) fn element(self, size: f32, color: u32) -> AnyElement {
        match self.role {
            Some(role) => role.element(size).into_any_element(),
            None => self.icon.element(size, color),
        }
    }
}

/// What a role asks of the agent's own settings, on one line.
pub(crate) fn defaults(brief: &RoleBrief) -> Option<String> {
    let model = brief.model.clone();
    let mode = brief.modes.first().cloned();
    let parts: Vec<String> = model.into_iter().chain(mode).collect();
    (!parts.is_empty()).then(|| crate::notifications::safe_text(&parts.join(" \u{b7} "), 120))
}

/// A name for narrow places: the last word of a long one, which in English
/// says what someone is, as `Auditor` does of `Security auditor`.
pub(crate) fn short_name(name: &str) -> String {
    let last = name.split_whitespace().next_back().unwrap_or(name);
    if name.chars().count() <= 12 || last.len() == name.len() {
        return name.to_owned();
    }
    let mut chars = last.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// The person's roles, as last read from their files.
pub(crate) struct Store {
    /// `None` where the configuration directory is unknown, and in tests:
    /// only the built-in roles show then, and none can be written.
    dir: Option<PathBuf>,
    /// Closed once the last requested change has published its snapshot.
    pending: Cell<Option<async_channel::Receiver<()>>>,
    roles: Arc<Roles>,
}

impl Global for Store {}

impl Store {
    /// Offers the built-in roles at once and reads the person's own.
    pub(crate) fn install(cx: &mut App) {
        cx.set_global(Self::at(roles::dir().ok()));
        Self::reload(cx);
    }

    fn at(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            pending: Cell::new(None),
            roles: Arc::new(Roles {
                roles: roles::builtins(),
                broken: Vec::new(),
            }),
        }
    }

    #[cfg(test)]
    pub(crate) fn install_at(dir: PathBuf, cx: &mut App) {
        let mut store = Self::at(Some(dir.clone()));
        store.roles = Arc::new(roles::list(&dir));
        cx.set_global(store);
    }

    pub(crate) fn current(cx: &App) -> Arc<Roles> {
        cx.try_global::<Self>()
            .map_or_else(|| Self::at(None).roles, |store| Arc::clone(&store.roles))
    }

    pub(crate) fn dir(cx: &App) -> Option<PathBuf> {
        cx.try_global::<Self>()?.dir.clone()
    }

    /// Reads the files again, off the UI thread: the person may edit them
    /// in an editor of their own.
    pub(crate) fn reload(cx: &mut App) {
        Self::change(|_| Ok(()), cx).detach();
    }

    /// Runs `change` on the roles' directory off the UI thread, then shows
    /// what the files hold.
    pub(crate) fn change(
        change: impl FnOnce(&std::path::Path) -> Result<(), roles::Error> + Send + 'static,
        cx: &mut App,
    ) -> Task<Result<(), roles::Error>> {
        let Some(dir) = Self::dir(cx) else {
            return Task::ready(Ok(()));
        };
        // Serialize disk work through publication. A reload queued during a
        // save must read the new file, and an older read cannot land last.
        let (done, waiting) = async_channel::bounded(1);
        let previous = cx.global::<Self>().pending.replace(Some(waiting));
        let work = cx.background_executor().spawn(async move {
            if let Some(previous) = previous {
                let _ = previous.recv().await;
            }
            let result = change(&dir);
            (result, roles::list(&dir))
        });
        cx.spawn(async move |cx| {
            let (result, roles) = work.await;
            cx.update(|cx| {
                if *Self::current(cx) != roles {
                    cx.global_mut::<Self>().roles = Arc::new(roles);
                }
            });
            drop(done);
            result
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[gpui::test]
    fn refreshes_and_saves_publish_in_request_order(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (release, waiting) = async_channel::bounded(1);
        cx.update(|cx| {
            Store::install_at(dir.path().to_owned(), cx);
            // Hold the first read open while the person saves and reopens the menu.
            cx.global::<Store>().pending.set(Some(waiting));
            Store::reload(cx);
            for instructions in ["First edit.", "Second edit."] {
                let mut brief = Store::current(cx).get("reviewer").unwrap().brief.clone();
                brief.instructions = instructions.into();
                Store::change(move |dir| roles::save(dir, &brief), cx).detach();
                Store::reload(cx);
            }
        });
        cx.run_until_parked();
        assert!(!dir.path().join("reviewer.md").exists());
        drop(release);
        cx.run_until_parked();
        let shown = cx.update(|cx| Store::current(cx));
        assert_eq!(
            shown.get("reviewer").unwrap().brief.instructions,
            "Second edit."
        );
        assert_eq!(*shown, roles::list(dir.path()));
    }

    #[test]
    fn every_badge_keeps_its_mark_readable() {
        let channel = |color: u32, shift: u32| {
            let value = ((color >> shift) & 255) as f32 / 255.;
            if value <= 0.040_45 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        for &color in RoleColor::ALL {
            let badge = Badge {
                icon: RoleIcon::Star,
                color,
            };
            let fill = badge.fill();
            let luminance =
                0.2126 * channel(fill, 16) + 0.7152 * channel(fill, 8) + 0.0722 * channel(fill, 0);
            assert!(1.05 / (luminance + 0.05) >= 4.5, "{color:?}");
        }
    }

    #[test]
    fn a_name_in_its_color_reads_as_text() {
        let theme = Theme {
            background: 0x1e_1e2e,
            surface: 0x31_3244,
            ..Theme::default()
        };
        for &color in RoleColor::ALL {
            let badge = Badge {
                icon: RoleIcon::Star,
                color,
            };
            let text = badge.text(&theme);
            // Ink that already reads comes back unchanged.
            for behind in [theme.background, theme.surface] {
                assert_eq!(crate::contrast::ink(text, &[behind], 4.5), text);
            }
        }
    }

    #[test]
    fn every_icon_is_embedded() {
        for &icon in RoleIcon::ALL {
            let path = icon_path(icon);
            assert!(crate::icons::Icons.load(path).unwrap().is_some(), "{path}");
        }
    }

    #[test]
    fn a_long_name_shortens_to_what_the_agent_is() {
        assert_eq!(short_name("Security auditor"), "Auditor");
        assert_eq!(short_name("Reviewer"), "Reviewer");
        assert_eq!(short_name("Documentationwriter"), "Documentationwriter");
        assert_eq!(short_name("QA lead"), "QA lead");
    }
}
