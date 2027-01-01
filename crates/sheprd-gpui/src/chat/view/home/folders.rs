//! The project a new chat's first prompt runs in, beside its computer.

use super::{ChatPane, Menu, first::folder_mark, first::shown_path, icon};
use crate::{
    SheprdWindow,
    chat::home::{
        Place,
        first::folders::{Folder, Places},
    },
    config::corners,
    i18n::fl,
    notifications::safe_text,
};
use gpui::{prelude::*, *};

/// Projects shown at most.
const SHOWN: usize = 8;

impl SheprdWindow {
    pub(super) fn home_folder_button(
        &self,
        chat: &ChatPane,
        place: &Place,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let open = chat.menu == Some(Menu::HomeFolders);
        let name = place.folder.as_ref().map_or_else(
            || {
                self.home_project(chat)
                    .map_or_else(String::new, |project| project.label.clone())
            },
            Folder::name,
        );
        // Another computer runs its own checkout of this project.
        let enabled = place.host.is_none();
        let key = chat.target.pane_id.clone();
        div()
            .id("chat-home-folder")
            .debug_selector(|| "chat-home-folder".into())
            .flex()
            .items_center()
            .min_w_0()
            .gap(px(6.))
            .px(px(6.))
            .py(px(5.))
            .rounded(px(corners::CONTROL))
            .when(open, |row| row.bg(rgb(theme.active)))
            .child(folder_mark(13., theme.primary()))
            .child(
                div()
                    .min_w_0()
                    .max_w(px(165.))
                    .truncate()
                    .child(safe_text(&name, 80)),
            )
            .when(enabled, |row| {
                row.cursor_pointer()
                    .hover(|row| row.bg(rgb(theme.active)))
                    .child(icon(
                        if open {
                            "icons/chevron-up.svg"
                        } else {
                            "icons/chevron-down.svg"
                        },
                        theme.muted,
                    ))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.toggle_chat_menu(&key, Menu::HomeFolders, window, cx);
                        let open = this
                            .chats
                            .pane(&key)
                            .is_some_and(|chat| matches!(chat.menu, Some(Menu::HomeFolders)));
                        if open {
                            this.load_home_folders(cx);
                        }
                    }))
            })
    }

    /// Reads the recent projects, once the menu is already open.
    fn load_home_folders(&mut self, cx: &mut Context<Self>) {
        if self.chats.home.folders_reading || cfg!(test) {
            return;
        }
        self.chats.home.folders_reading = true;
        let search = cx.background_executor().spawn(async {
            let mut found = Vec::new();
            if let Some(places) = Places::here() {
                places.search(|folders| {
                    found.extend(folders);
                    true
                });
            }
            found
        });
        cx.spawn(async move |this, cx| {
            let found = search.await;
            let _ = this.update(cx, |this, cx| {
                this.chats.home.folders = Some(found);
                this.chats.home.folders_reading = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn home_folders(&self, chat: &ChatPane, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let folders = self.chats.home.folders.as_deref();
        // With another project picked, the chat's own one leads back.
        let picked = chat
            .place
            .as_ref()
            .is_some_and(|place| place.folder.is_some());
        let listed = folders.unwrap_or_default();
        let listed = &listed[..listed.len().min(SHOWN)];
        let own = self
            .pane_folder(&chat.target.pane_id)
            .filter(|_| {
                picked
                    && !listed
                        .iter()
                        .any(|folder| self.works_in(chat, &folder.path))
            })
            .map(|path| Folder { path, branch: None });
        let rows = own.iter().chain(listed).take(SHOWN).enumerate();
        let rows = rows.map(|(index, folder)| {
            let key = chat.target.pane_id.clone();
            let folder = folder.clone();
            self.home_card(("chat-home-project", index).into())
                .debug_selector(move || format!("chat-home-project-{index}"))
                .flex_basis(relative(0.47))
                .min_w(px(200.))
                .items_center()
                .child(folder_mark(14., theme.primary()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(theme.foreground))
                                .child(safe_text(&folder.name(), 80)),
                        )
                        .child(div().truncate().child(shown_path(&folder))),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.pick_home_folder(&key, folder.clone(), cx);
                    this.toggle_chat_menu(&key, Menu::HomeFolders, window, cx);
                }))
        });
        let key = chat.target.pane_id.clone();
        div()
            .debug_selector(|| "chat-home-folders".into())
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .text_color(rgb(theme.foreground))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(match folders {
                        Some(_) => fl!("chat-first-recent"),
                        None => fl!("chat-first-looking-folder"),
                    }),
            )
            .child(div().flex().flex_wrap().gap(px(8.)).children(rows))
            .child(
                div()
                    .id("chat-home-browse")
                    .cursor_pointer()
                    .py(px(6.))
                    .text_color(rgb(theme.primary()))
                    .child(fl!("chat-first-browse"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.toggle_chat_menu(&key, Menu::HomeFolders, window, cx);
                        this.browse_home_folder(key.clone(), cx);
                    })),
            )
    }

    /// Runs the first prompt in `folder`, or here when it is the chat's own.
    pub(in crate::chat) fn pick_home_folder(
        &mut self,
        key: &str,
        folder: Folder,
        cx: &mut Context<Self>,
    ) {
        let here = self
            .chats
            .pane(key)
            .is_some_and(|chat| self.works_in(chat, &folder.path));
        if let Some(pane) = self.chats.pane_mut(key)
            && let Some(place) = &mut pane.place
        {
            place.folder = (!here).then_some(folder);
            place.host = None;
            place.worktree = false;
            pane.error = None;
        }
        cx.notify();
    }

    fn browse_home_folder(&mut self, key: String, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            directories: true,
            files: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let folder = cx
                .background_executor()
                .spawn(async move { Folder::chosen(path) })
                .await;
            let _ = this.update(cx, |this, cx| this.pick_home_folder(&key, folder, cx));
        })
        .detach();
    }
}
