//! Roles: what an agent can act as. Sheprd's own can be edited and reset;
//! the person's can be added, duplicated, and deleted. Each edited one is a
//! Markdown file (`sheprd_client::roles`), which an editor may change too.

use super::{SettingsWindow, ui};
use crate::{
    config::{Feature, corners},
    i18n::{Localize, fl},
    multiline_input::MultilineInput,
    notifications::safe_text,
    roles::{Badge, Store, defaults},
    search_input::SearchInput,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{MAX_ROLE_NAME, Role, RoleBrief, RoleColor, RoleIcon};
use sheprd_client::roles::{self, Kept, MAX_ROLES};

/// The badge of a listed role, and one to pick from in the form.
const BADGE: f32 = 26.;
const CHOICE: f32 = 24.;

#[derive(Default)]
pub(in crate::settings_window) struct RolesPage {
    editing: Option<Editing>,
    saving: bool,
    /// Why the last change was not kept.
    failed: Option<String>,
    /// Redraws the page when the files changed.
    watch: Option<Subscription>,
}

/// One role while it is written.
struct Editing {
    /// The role's own, or `None` for one that gets it from its name.
    id: Option<String>,
    icon: RoleIcon,
    color: RoleColor,
    name: Entity<SearchInput>,
    instructions: Entity<MultilineInput>,
    model: Entity<SearchInput>,
    modes: Entity<SearchInput>,
    _typing: [Subscription; 4],
}

impl Editing {
    /// Use a valid placeholder until creation assigns an id on disk.
    fn brief(&self, cx: &App) -> RoleBrief {
        let model = self.model.read(cx).text().trim().to_owned();
        RoleBrief {
            role: Role {
                id: self.id.clone().unwrap_or_else(|| "new".into()),
                name: self.name.read(cx).text().trim().to_owned(),
                icon: self.icon,
                color: self.color,
            },
            instructions: self.instructions.read(cx).text().trim().to_owned(),
            model: (!model.is_empty()).then_some(model),
            modes: roles::split_modes(self.modes.read(cx).text()),
        }
    }
}

/// The first line of `instructions` that says something, for a list.
fn opening(instructions: &str) -> &str {
    instructions
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

/// Opens Settings at Roles, as the chat's role menu does.
pub(crate) fn open(source: WeakEntity<crate::SheprdWindow>, cx: &mut App) {
    crate::settings_window::open(source, cx);
    crate::settings_window::open::once_open(
        |view, window, cx| {
            view.select_section(crate::settings_window::Section::Roles, window, cx);
        },
        cx,
    );
}

/// `name` with "copy" after it, within the length a name may have.
fn copy_name(name: &str) -> String {
    let copy = fl!("settings-roles-copy", name = name);
    copy.chars().take(MAX_ROLE_NAME).collect()
}

impl SettingsWindow {
    pub(in crate::settings_window) fn open_roles_page(&mut self, cx: &mut Context<Self>) {
        if self.roles.watch.is_none() {
            self.roles.watch = Some(cx.observe_global::<Store>(|_, cx| cx.notify()));
        }
        if !self.roles.saving {
            Store::reload(cx);
        }
    }

    /// The role page's fields, for tests to type in.
    #[cfg(test)]
    pub(in crate::settings_window) fn role_fields(
        &self,
    ) -> Option<(Entity<SearchInput>, Entity<MultilineInput>)> {
        let editing = self.roles.editing.as_ref()?;
        Some((editing.name.clone(), editing.instructions.clone()))
    }

    #[cfg(test)]
    pub(in crate::settings_window) fn role_options(&self) -> Option<[Entity<SearchInput>; 2]> {
        let editing = self.roles.editing.as_ref()?;
        Some([editing.model.clone(), editing.modes.clone()])
    }

    /// Starts writing `brief`, as a new role unless it has an id.
    fn edit_role(&mut self, brief: RoleBrief, window: &mut Window, cx: &mut Context<Self>) {
        if self.roles.saving {
            return;
        }
        let (font, theme) = (self.config.ui.clone(), self.theme.clone());
        let mut line = |text: &str, placeholder: fn() -> String| {
            cx.new(|cx| {
                let mut input = SearchInput::new(cx);
                input.set_appearance(font.clone(), theme.clone(), cx);
                input.set_placeholder_with(placeholder, cx);
                input.set_text_at(text, text.len(), cx);
                input
            })
        };
        let name = line(&brief.role.name, || fl!("settings-roles-name-placeholder"));
        let model = line(brief.model.as_deref().unwrap_or_default(), || {
            fl!("settings-roles-model-placeholder")
        });
        let modes = line(&brief.modes.join(", "), || {
            fl!("settings-roles-modes-placeholder")
        });
        let instructions = cx.new(|cx| {
            let mut input = MultilineInput::new(cx);
            input.set_appearance(font.clone(), theme.clone(), cx);
            input.set_placeholder_with(|| fl!("settings-roles-instructions-placeholder"), cx);
            input.set_text_at(&brief.instructions, 0, cx);
            input
        });
        let focus = name.read(cx).focus.clone();
        // Typing redraws the page, which enables Save once the role is whole.
        let typing = [
            cx.observe(&name, |_, _, cx| cx.notify()),
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&modes, |_, _, cx| cx.notify()),
            cx.observe(&instructions, |_, _, cx| cx.notify()),
        ];
        self.roles.failed = None;
        self.roles.editing = Some(Editing {
            id: (!brief.role.id.is_empty()).then_some(brief.role.id),
            icon: brief.role.icon,
            color: brief.role.color,
            name,
            instructions,
            model,
            modes,
            _typing: typing,
        });
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(in crate::settings_window) fn save_role(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editing) = &self.roles.editing else {
            return;
        };
        let brief = editing.brief(cx);
        if !brief.is_valid() {
            return;
        }
        if editing.id.is_none() {
            let save = Store::change(move |dir| roles::create(dir, &brief), cx);
            self.finish_role_change(save, None, cx);
        } else {
            let saved = brief.clone();
            let save = Store::change(move |dir| roles::save(dir, &saved), cx);
            self.finish_role_change(save, Some(brief), cx);
        }
        window.focus(&self.focus, cx);
    }

    /// Deletes a role of the person's own, or brings a built-in one back.
    fn remove_role(&mut self, id: String, cx: &mut Context<Self>) {
        if self.roles.saving {
            return;
        }
        let shipped = roles::builtins()
            .into_iter()
            .find(|kept| kept.brief.role.id == id)
            .map(|kept| kept.brief);
        let remove = Store::change(move |dir| roles::remove(dir, &id), cx);
        self.finish_role_change(remove, shipped, cx);
    }

    /// Closes the form once `change` is kept, and tells the chats acting in
    /// the role of its new version; says why otherwise, keeping the form.
    fn finish_role_change(
        &mut self,
        change: Task<Result<(), roles::Error>>,
        now: Option<RoleBrief>,
        cx: &mut Context<Self>,
    ) {
        // Take the form out of the UI until its write completes. Retain the
        // singleton so reopening Settings cannot start a competing save.
        let editing = self.roles.editing.take();
        self.roles.saving = true;
        self.roles.failed = None;
        cx.notify();
        let this = cx.entity();
        cx.spawn(async move |_, cx| {
            let result = change.await;
            let kept = result.is_ok();
            this.update(cx, |view, cx| {
                view.roles.saving = false;
                if let Err(error) = result {
                    tracing::warn!(%error, "Could not change a role");
                    let error = error.localize();
                    view.roles.editing = editing;
                    view.roles.failed = Some(fl!("settings-roles-failed", error = error));
                }
                cx.notify();
            });
            if let Some(brief) = now.filter(|_| kept) {
                for handle in cx.update(|cx| crate::window::main_window::MainWindow::all(cx)) {
                    let _ = handle.update(cx, |window, _, cx| {
                        window.chats.role_edited(&brief);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    fn open_roles_folder(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = Store::dir(cx) else {
            return;
        };
        let made = Store::change(
            |dir| Ok(sheprd_client::config_migration::create_config_dir(dir)?),
            cx,
        );
        cx.spawn(async move |_, cx| {
            if made.await.is_ok() {
                cx.update(|cx| super::text_shortcuts::open_prompt_path(dir, cx));
            }
        })
        .detach();
    }

    pub(in crate::settings_window) fn render_roles(&self, cx: &mut Context<Self>) -> Div {
        let switch = self.feature_row(Feature::AgentRoles, cx);
        let theme = &self.theme;
        let known = Store::current(cx);
        let editing = self.roles.editing.as_ref();
        let enabled = editing.is_none() && !self.roles.saving;
        let can_add = enabled && known.roles.len() < MAX_ROLES;
        let add = ui::row(theme, "roles-add", fl!("settings-roles-add"))
            .description(fl!("settings-roles-add-description"))
            .control(
                ui::button(
                    theme,
                    "roles-add-button",
                    fl!("settings-roles-add-button"),
                    can_add,
                )
                .when(can_add, |button| {
                    button.on_click(cx.listener(|this, _, window, cx| {
                        let role = Role {
                            icon: RoleIcon::Star,
                            color: RoleColor::Slate,
                            ..Role::default()
                        };
                        let brief = RoleBrief {
                            role,
                            ..RoleBrief::default()
                        };
                        this.edit_role(brief, window, cx);
                    }))
                }),
            );
        let new = editing
            .filter(|editing| editing.id.is_none())
            .map(|editing| self.role_form(editing, cx));
        let rows: Vec<AnyElement> = known
            .roles
            .iter()
            .map(|kept| {
                let id = Some(&kept.brief.role.id);
                match editing.filter(|editing| editing.id.as_ref() == id) {
                    Some(editing) => self.role_form(editing, cx).into_any_element(),
                    None => self.role_row(kept, enabled, can_add, cx).into_any_element(),
                }
            })
            .collect();
        let broken = (!known.broken.is_empty()).then(|| {
            let files = safe_text(&known.broken.join(", "), 200);
            div()
                .debug_selector(|| "roles-broken".into())
                .py(px(8.))
                .text_size(px(11.))
                .text_color(rgb(theme.ink(theme.palette[3])))
                .child(fl!("settings-roles-broken", files = files))
        });
        let failed = self.roles.failed.clone().map(|failed| {
            div()
                .debug_selector(|| "roles-failed".into())
                .py(px(8.))
                .text_size(px(11.))
                .text_color(rgb(theme.ink(theme.palette[1])))
                .child(failed)
        });
        let folder = ui::row(theme, "roles-folder", fl!("settings-roles-folder"))
            .description(fl!("settings-roles-folder-description"))
            .control(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(
                        ui::button(
                            theme,
                            "roles-refresh",
                            fl!("settings-roles-folder-refresh"),
                            true,
                        )
                        .on_click(cx.listener(|_, _, _, cx| Store::reload(cx))),
                    )
                    .child(
                        ui::button(
                            theme,
                            "roles-open-folder",
                            fl!("settings-roles-folder-open"),
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.open_roles_folder(cx))),
                    ),
            );
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(switch)
            .child(add)
            .when(self.roles.saving, |page| {
                page.child(
                    div()
                        .debug_selector(|| "role-saving".into())
                        .child(fl!("settings-roles-saving")),
                )
            })
            .children(failed)
            .children(new)
            .child(ui::section(theme, &fl!("settings-roles-list"), None))
            .children(rows)
            .children(broken)
            .child(folder)
    }

    /// One role: its badge, name, the start of its instructions, and what
    /// can be done with it.
    fn role_row(&self, kept: &Kept, enabled: bool, can_add: bool, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let role = &kept.brief.role;
        let id = role.id.clone();
        let button = |name: &str, label: String, on: bool| {
            ui::button(theme, format!("role-{name}-{id}"), label, on)
        };
        let edit = button("edit", fl!("settings-roles-edit"), enabled).when(enabled, |button| {
            let brief = kept.brief.clone();
            button.on_click(cx.listener(move |this, _, window, cx| {
                this.edit_role(brief.clone(), window, cx);
            }))
        });
        let duplicate =
            button("duplicate", fl!("settings-roles-duplicate"), can_add).when(can_add, |button| {
                let mut brief = kept.brief.clone();
                brief.role.id.clear();
                brief.role.name = copy_name(&role.name);
                button.on_click(cx.listener(move |this, _, window, cx| {
                    this.edit_role(brief.clone(), window, cx);
                }))
            });
        let remove = kept.edited.then(|| {
            let (name, label) = if kept.builtin {
                ("reset", fl!("settings-roles-reset"))
            } else {
                ("delete", fl!("settings-roles-delete"))
            };
            let id = id.clone();
            button(name, label, enabled).when(enabled, |button| {
                button.on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_role(id.clone(), cx);
                }))
            })
        });
        let edited = (kept.edited && kept.builtin).then(|| {
            div()
                .flex_none()
                .px(px(5.))
                .py(px(1.))
                .rounded(px(corners::SMALL))
                .bg(rgb(theme.active))
                .text_size(px(10.))
                .text_color(rgb(theme.subtext()))
                .child(fl!("settings-roles-edited"))
        });
        let defaults = defaults(&kept.brief).map(|defaults| {
            div()
                .flex_none()
                .text_size(px(11.))
                .text_color(rgb(theme.subtext()))
                .child(defaults)
        });
        let selector = id.clone();
        div()
            .debug_selector(move || format!("role-{selector}"))
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(8.))
            .border_b_1()
            .border_color(rgb(theme.active))
            .child(Badge::from(role).element(BADGE))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(safe_text(&role.name, 80)),
                            )
                            .children(edited)
                            .children(defaults),
                    )
                    .child(
                        div()
                            .line_clamp(2)
                            .text_size(px(11.))
                            .line_height(px(15.))
                            .text_color(rgb(theme.subtext()))
                            .child(safe_text(opening(&kept.brief.instructions), 300)),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(6.))
                    .child(edit)
                    .child(duplicate)
                    .children(remove),
            )
    }

    /// The role being written, with its badge picked from every icon and
    /// color.
    fn role_form(&self, editing: &Editing, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let brief = editing.brief(cx);
        let blank = brief.role.name.is_empty() || brief.instructions.is_empty();
        let ready = brief.is_valid();
        let label = |text: String| {
            div()
                .text_size(px(11.))
                .text_color(rgb(theme.subtext()))
                .child(text)
        };
        let field = |selector: &'static str| {
            div()
                .debug_selector(move || selector.into())
                .px(px(8.))
                .py(px(6.))
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgb(theme.active))
                .bg(rgb(theme.background))
        };
        let choice = |id: String, badge: Badge, name: &'static str, chosen: bool| {
            let selector = id.clone();
            div()
                .id(SharedString::from(id))
                .debug_selector(move || selector.clone())
                .role(gpui::Role::RadioButton)
                .aria_label(name)
                .aria_selected(chosen)
                .p(px(2.))
                .rounded(px(CHOICE * 0.28 + 3.))
                .border_2()
                .border_color(if chosen {
                    rgb(theme.foreground).into()
                } else {
                    transparent_black()
                })
                .cursor_pointer()
                .child(badge.element(CHOICE))
        };
        let icons = RoleIcon::ALL.iter().map(|&icon| {
            let badge = Badge {
                icon,
                color: editing.color,
            };
            let id = format!("role-icon-{}", icon.name());
            choice(id, badge, icon.name(), icon == editing.icon).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(editing) = &mut this.roles.editing {
                        editing.icon = icon;
                        cx.notify();
                    }
                },
            ))
        });
        let icons = div().flex().flex_wrap().gap(px(4.)).children(icons);
        let colors = RoleColor::ALL.iter().map(|&color| {
            let badge = Badge {
                icon: editing.icon,
                color,
            };
            let id = format!("role-color-{}", color.name());
            choice(id, badge, color.name(), color == editing.color).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(editing) = &mut this.roles.editing {
                        editing.color = color;
                        cx.notify();
                    }
                },
            ))
        });
        let colors = div().flex().flex_wrap().gap(px(4.)).children(colors);
        let text = editing.instructions.clone();
        div()
            .debug_selector(|| "role-form".into())
            .flex()
            .flex_col()
            .gap(px(6.))
            .my(px(8.))
            .p(px(12.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .child(label(fl!("settings-roles-name")))
            .child(field("role-name").child(editing.name.clone()))
            .child(label(fl!("settings-roles-icon")))
            .child(icons)
            .child(label(fl!("settings-roles-color")))
            .child(colors)
            .child(label(fl!("settings-roles-instructions")))
            .child(
                field("role-instructions")
                    // The field takes several lines: Enter starts a new one.
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let modifiers = event.keystroke.modifiers;
                        if event.keystroke.key != "enter"
                            || modifiers.control
                            || modifiers.alt
                            || modifiers.platform
                            || text.read(cx).is_composing()
                        {
                            return;
                        }
                        text.update(cx, |input, cx| {
                            input.replace_text_in_range(None, "\n", window, cx);
                        });
                        cx.stop_propagation();
                    })
                    .child(editing.instructions.clone()),
            )
            .child(label(fl!("settings-roles-model")))
            .child(field("role-model").child(editing.model.clone()))
            .child(label(fl!("settings-roles-modes")))
            .child(field("role-modes").child(editing.modes.clone()))
            .when(!ready && !blank, |form| {
                form.child(
                    div()
                        .debug_selector(|| "role-invalid".into())
                        .text_size(px(11.))
                        .text_color(rgb(theme.ink(theme.palette[1])))
                        .child(fl!("settings-roles-invalid")),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        ui::button(theme, "role-cancel", fl!("settings-roles-cancel"), true)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.roles.editing = None;
                                this.roles.failed = None;
                                window.focus(&this.focus, cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        ui::button(theme, "role-save", fl!("settings-roles-save"), ready).when(
                            ready,
                            |button| {
                                button.on_click(cx.listener(|this, _, window, cx| {
                                    this.save_role(window, cx);
                                }))
                            },
                        ),
                    ),
            )
    }
}
