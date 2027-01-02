//! One machine: its live screen, who has it, and what it is.

use super::{
    live_screen::LiveScreen,
    shell::{AppView, Page, ScreenLayout, empty, title_strip},
    theme::Palette,
    widgets::{
        Weight, WindowButtons, button, icon, icon_button, machine_chip, place_line, section, tip,
    },
};
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement, ObjectFit, Window, div, img,
    prelude::*, px,
};
use sheprd_vm_menubar::{
    capture::save_capture,
    model::{MenuAction, format_bytes},
    overview::{Driving, MachineView},
};

// What the screen's buttons say, with their shortcuts.
#[cfg(target_os = "macos")]
mod tips {
    pub(super) const CAPTURE_TIP: &str = "Capture full-size screenshot (⇧⌘S)";
    pub(super) const COLLAPSE_TIP: &str = "Show sidebar and details (⌘\\)";
    pub(super) const EXPAND_TIP: &str = "Larger screen (⌘\\)";
    pub(super) const EXIT_FULLSCREEN_TIP: &str = "Exit full screen (⌃⌘F)";
    pub(super) const FULLSCREEN_TIP: &str = "Full screen (⌃⌘F)";
}
#[cfg(not(target_os = "macos"))]
mod tips {
    pub(super) const CAPTURE_TIP: &str = "Capture full-size screenshot (Ctrl+Shift+S)";
    pub(super) const COLLAPSE_TIP: &str = "Show sidebar and details (Ctrl+\\)";
    pub(super) const EXPAND_TIP: &str = "Larger screen (Ctrl+\\)";
    pub(super) const EXIT_FULLSCREEN_TIP: &str = "Exit full screen (F11)";
    pub(super) const FULLSCREEN_TIP: &str = "Full screen (F11)";
}
use tips::*;

/// Room left of the title for the window's own buttons, which only a Mac has
/// there.
const WINDOW_BUTTONS: f32 = if cfg!(target_os = "macos") { 86. } else { 16. };

/// Puts `png` on the clipboard, and says whether the system took it.
#[cfg(target_os = "macos")]
fn copy_png(png: Vec<u8>, _: &mut gpui::App) -> bool {
    sheprd_vm_menubar::macos::copy_png_to_pasteboard(&png)
}

#[cfg(not(target_os = "macos"))]
fn copy_png(png: Vec<u8>, cx: &mut gpui::App) -> bool {
    use gpui::{ClipboardItem, Image, ImageFormat};
    let image = Image::from_bytes(ImageFormat::Png, png);
    cx.write_to_clipboard(ClipboardItem::new_image(&image));
    true
}

impl AppView {
    /// Whether the open page is a running machine.
    pub(crate) fn viewing_running_machine(&self) -> bool {
        matches!(
            &self.page,
            Page::Machine(name) if self.machine(name).is_some_and(|machine| machine.has_live_screen())
        )
    }

    pub(crate) fn is_expanded_running(&self, name: &str) -> bool {
        self.screen_layout == ScreenLayout::Expanded
            && self
                .machine(name)
                .is_some_and(|machine| machine.has_live_screen())
    }

    /// Keeps expanded layout in step with native full-screen transitions
    /// (button click, shortcut, or the window's own button). Returns whether layout
    /// state changed; callers outside `Render::render` should notify.
    pub(crate) fn sync_fullscreen(&mut self, window: &Window) -> bool {
        let now = window.is_fullscreen();
        if now == self.was_fullscreen {
            return false;
        }
        self.was_fullscreen = now;
        if now {
            if self.viewing_running_machine() && self.screen_layout == ScreenLayout::Normal {
                self.screen_layout = ScreenLayout::Expanded;
                self.expanded_for_fullscreen = true;
                return true;
            }
        } else if self.expanded_for_fullscreen {
            self.screen_layout = ScreenLayout::Normal;
            self.expanded_for_fullscreen = false;
            return true;
        }
        false
    }

    /// Toggles larger screen mode when viewing a running machine.
    pub(crate) fn toggle_expanded(&mut self, cx: &mut Context<Self>) {
        if !self.viewing_running_machine() {
            return;
        }
        self.screen_layout = match self.screen_layout {
            ScreenLayout::Normal => ScreenLayout::Expanded,
            ScreenLayout::Expanded => ScreenLayout::Normal,
        };
        self.expanded_for_fullscreen = false;
        cx.notify();
    }

    /// Leaves larger screen mode without toggling full screen.
    pub(crate) fn exit_expanded(&mut self, cx: &mut Context<Self>) {
        if self.screen_layout == ScreenLayout::Expanded {
            self.screen_layout = ScreenLayout::Normal;
            self.expanded_for_fullscreen = false;
            cx.notify();
        }
    }

    /// Toggles native macOS full screen. `sync_fullscreen` is the single source
    /// of truth for `was_fullscreen` and layout transitions so AppKit's async
    /// `toggleFullScreen:` never bounces layout on an intermediate frame.
    pub(crate) fn toggle_fullscreen_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.toggle_fullscreen();
        if self.sync_fullscreen(window) {
            cx.notify();
        }
    }

    /// Captures the running machine's full-size native screen as a lossless PNG
    /// off the UI thread, saves it to the screenshot folder, and copies it to
    /// the pasteboard.
    pub(crate) fn capture_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.capturing {
            return;
        }
        let Page::Machine(name) = &self.page else {
            return;
        };
        if !self
            .machine(name)
            .is_some_and(|machine| machine.has_live_screen())
        {
            return;
        }
        let Some(frame) = self
            .live
            .as_ref()
            .filter(|live| live.machine() == name)
            .and_then(|live| live.snapshot(cx))
        else {
            self.say("Waiting for the screen to appear…", false, cx);
            return;
        };
        let machine = name.clone();
        self.capturing = true;
        cx.notify();

        let save = cx
            .background_executor()
            .spawn(async move { save_capture(&machine, frame, None) });
        self.capture_task = Some(cx.spawn_in(window, async move |view, cx| {
            let result = save.await;
            let _ = view.update(cx, |view, cx| {
                view.capturing = false;
                view.capture_task = None;
                match result {
                    Ok(saved) => {
                        let copied = copy_png(saved.png, cx);
                        let summary = if copied {
                            format!(
                                "Saved {} ({}×{}) · Copied",
                                saved.file_name, saved.width, saved.height
                            )
                        } else {
                            format!(
                                "Saved {} ({}×{})",
                                saved.file_name, saved.width, saved.height
                            )
                        };
                        view.say_capture(summary, saved.path, cx);
                    }
                    Err(error) => {
                        view.say(format!("Could not capture screen: {error}"), true, cx);
                    }
                }
            });
        }));
    }

    /// Capture, larger-screen, and full-screen controls shown in the header of
    /// a running machine.
    pub(crate) fn screen_buttons(
        &self,
        machine: &MachineView,
        window: &Window,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if !machine.has_live_screen() {
            return Vec::new();
        }
        let has_frame = self
            .live
            .as_ref()
            .is_some_and(|live| live.machine() == machine.name && live.guest_size().is_some());
        let capture_enabled = !self.capturing && has_frame;
        let capture_label = if self.capturing {
            "Capturing…"
        } else {
            "Capture"
        };
        let capture_tip = if self.capturing {
            "Saving full-size screenshot…"
        } else if has_frame {
            CAPTURE_TIP
        } else {
            "Waiting for the screen…"
        };
        let capture = button(
            "capture-screen",
            Some("icons/camera.svg"),
            capture_label,
            Weight::Plain,
            capture_enabled,
            colors,
        )
        .tooltip(tip(capture_tip))
        .when(capture_enabled, |button| {
            button.on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.capture_screen(window, cx);
            }))
        })
        .into_any_element();

        let expanded = self.screen_layout == ScreenLayout::Expanded;
        let (expand_icon, expand_tip) = if expanded {
            ("icons/collapse.svg", COLLAPSE_TIP)
        } else {
            ("icons/expand.svg", EXPAND_TIP)
        };
        let expand = icon_button(
            "toggle-expanded",
            expand_icon,
            expand_tip,
            Weight::Plain,
            colors,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.toggle_expanded(cx);
        }))
        .into_any_element();

        let fullscreen = window.is_fullscreen();
        let fs_tip = if fullscreen {
            EXIT_FULLSCREEN_TIP
        } else {
            FULLSCREEN_TIP
        };
        let fs = icon_button(
            "toggle-fullscreen",
            "icons/zoom.svg",
            fs_tip,
            Weight::Plain,
            colors,
        )
        .when(fullscreen, |button| button.bg(colors.selected))
        .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
            view.toggle_fullscreen_screen(window, cx);
        }))
        .into_any_element();

        let divider = div()
            .flex_none()
            .w(px(1.))
            .h(px(18.))
            .mx(px(2.))
            .bg(colors.line)
            .into_any_element();

        let mut buttons = vec![capture, expand, fs, divider];
        if let Some(mode) = self.note_button(machine, colors, cx) {
            buttons.push(mode);
        }
        buttons
    }

    /// Full-window view of a running machine, hiding the sidebar, details
    /// aside, and recent activity so the screen takes every pixel available.
    pub(crate) fn expanded_machine_window(
        &self,
        name: &str,
        window: &Window,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(machine) = self.machine(name) else {
            return div()
                .p(px(20.))
                .child(empty("This machine no longer exists.", colors));
        };
        let fullscreen = window.is_fullscreen();
        let guest_size = self
            .live
            .as_ref()
            .filter(|live| live.machine() == machine.name)
            .and_then(LiveScreen::guest_size);
        let header = title_strip("expanded-title")
            .when(fullscreen, |strip| strip.h(px(44.)).pl(px(16.)).pr(px(16.)))
            .when(!fullscreen, |strip| {
                strip.pl(px(WINDOW_BUTTONS)).pr(px(16.))
            })
            .border_b_1()
            .border_color(colors.line)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(10.))
                    .overflow_hidden()
                    .child(
                        div()
                            .min_w_0()
                            .flex_shrink(1.)
                            .max_w(px(240.))
                            .truncate()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(machine.name.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_shrink(1.)
                            .child(machine_chip(&machine, colors)),
                    )
                    .children(guest_size.map(|(w, h)| {
                        div()
                            .flex_none()
                            .text_size(px(11.5))
                            .text_color(colors.faint)
                            .child(format!("{w}×{h}"))
                    })),
            )
            .children(self.screen_buttons(&machine, window, colors, cx))
            .children(self.primary_button(&machine, colors, cx))
            .children(self.power_buttons(&machine, colors, cx))
            .when(!fullscreen, |strip| strip.child(WindowButtons(*colors)));

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .children(
                need_notice(&machine, colors)
                    .map(|notice| div().flex_none().px(px(12.)).pt(px(8.)).child(notice)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .when(!fullscreen, |area| area.p(px(8.)))
                    .child(self.expanded_screen(&machine, fullscreen, colors)),
            )
    }

    fn expanded_screen(&self, machine: &MachineView, fullscreen: bool, colors: &Palette) -> Div {
        let driving = machine.driving();
        let border = if driving != Driving::Nobody {
            px(3.)
        } else if fullscreen {
            px(0.)
        } else {
            px(1.)
        };
        let frame_bg = if driving == Driving::Nobody {
            colors.line
        } else {
            colors.driving(driving).0
        };
        let radius = if fullscreen { px(0.) } else { px(6.) };
        let Some(live) = self
            .live
            .as_ref()
            .filter(|live| machine.has_live_screen() && live.machine() == machine.name)
        else {
            return self.expanded_picture(machine, fullscreen, colors);
        };
        div()
            .relative()
            .size_full()
            .p(border)
            .rounded(radius)
            .overflow_hidden()
            .bg(frame_bg)
            .child(div().size_full().when(
                !matches!(self.sheet, Some(super::sheets::Sheet::HandBack)),
                |d| d.child(live.element()),
            ))
            .children(live.status().map(|status| {
                div()
                    .absolute()
                    .left(px(12.))
                    .bottom(px(12.))
                    .max_w(gpui::relative(0.9))
                    .px(px(9.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .bg(colors.ink)
                    .text_color(colors.window)
                    .text_size(px(12.))
                    .child(status)
            }))
    }

    fn expanded_picture(&self, machine: &MachineView, fullscreen: bool, colors: &Palette) -> Div {
        let driving = machine.driving();
        let radius = if fullscreen { px(0.) } else { px(8.) };
        let frame = div()
            .relative()
            .size_full()
            .rounded(radius)
            .overflow_hidden()
            .bg(colors.selected)
            .border_2()
            .border_color(if driving == Driving::Nobody {
                colors.line
            } else {
                colors.driving(driving).0
            });
        match self.screens.image(&machine.name) {
            Some(image) => frame.child(img(image).size_full().object_fit(ObjectFit::Contain)),
            None => frame
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .text_color(colors.sub)
                .child("Connecting…"),
        }
    }
    pub(crate) fn machine_page(
        &self,
        name: &str,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(machine) = self.machine(name) else {
            return empty("This machine no longer exists.", colors).into_any_element();
        };
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .children(need_notice(&machine, colors))
            .child(
                div()
                    .flex()
                    .gap(px(20.))
                    .items_start()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(18.))
                            .child(if machine.sandbox {
                                self.sandbox_card(&machine, colors, cx)
                            } else {
                                self.screen(&machine, colors)
                            })
                            .child(self.recent_activity(&machine, colors)),
                    )
                    .child(self.machine_aside(&machine, colors, cx)),
            )
            .into_any_element()
    }

    fn sandbox_card(&self, machine: &MachineView, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let command = sandbox_command(&self.data.snapshot, &machine.name);
        let busy = machine.who.is_some() && !machine.yours;
        let copy = button(
            "copy-command",
            Some("icons/copy.svg"),
            "Copy command",
            Weight::Plain,
            true,
            colors,
        )
        .on_click(cx.listener({
            let command = command.clone();
            move |view, _: &ClickEvent, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(command.clone()));
                view.say("Copied the sandbox command", false, cx);
            }
        }));
        let command_line = div()
            .id("sandbox-command")
            .w_full()
            .overflow_x_scroll()
            .bg(colors.selected)
            .rounded(px(6.))
            .p(px(10.))
            .text_size(px(12.))
            .child(command);
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(12.))
            .p(px(18.))
            .bg(colors.side)
            .rounded(super::theme::CARD_RADIUS)
            .child(div().flex().items_center().gap(px(8.))
                .child(icon("icons/terminal.svg", colors.sub).size(px(18.)))
                .child(section("Linux sandbox")))
            .child(div().text_color(colors.sub).child(
                "This sandbox runs commands without a desktop. Try this example in a local terminal. It starts the sandbox if needed."
            ))
            .child(command_line)
            .child(copy)
            .when(busy, |card| card.child(div().text_color(colors.need)
                .child("Wait for the current user to release the sandbox before running another command.")))
    }

    /// The live screen when it runs, the last picture or a word otherwise.
    fn screen(&self, machine: &MachineView, colors: &Palette) -> Div {
        let Some(live) = self
            .live
            .as_ref()
            .filter(|live| machine.has_live_screen() && live.machine() == machine.name)
        else {
            return self.picture(machine, colors);
        };
        let driving = machine.driving();
        let (width, height) = live.guest_size().unwrap_or((16, 10));
        div()
            .relative()
            .w_full()
            .p(px(3.))
            .rounded(px(5.))
            .bg(if driving == Driving::Nobody {
                colors.line
            } else {
                colors.driving(driving).0
            })
            .child(
                div()
                    .w_full()
                    .aspect_ratio(width as f32 / height.max(1) as f32)
                    .when(
                        !matches!(self.sheet, Some(super::sheets::Sheet::HandBack)),
                        |d| d.child(live.element()),
                    ),
            )
            .children(live.status().map(|status| {
                div()
                    .absolute()
                    .left(px(12.))
                    .bottom(px(12.))
                    .max_w(gpui::relative(0.9))
                    .px(px(9.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .bg(colors.ink)
                    .text_color(colors.window)
                    .text_size(px(12.))
                    .child(status)
            }))
    }

    fn machine_aside(
        &self,
        machine: &MachineView,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(256.))
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .child(section("In use by"))
                    .child(if machine.sandbox && machine.who.is_none() {
                        div()
                            .text_size(px(12.))
                            .text_color(colors.sub)
                            .child("Nobody")
                    } else {
                        machine_chip(machine, colors)
                    })
                    .children(machine.who.as_ref().and_then(|who| place_line(who, colors)))
                    .children(
                        machine
                            .detail()
                            .filter(|_| machine.need.is_none())
                            .map(|detail| {
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors.sub)
                                    .child(detail)
                            }),
                    ),
            )
            .child(facts(
                machine,
                self.live
                    .as_ref()
                    .filter(|live| live.machine() == machine.name)
                    .and_then(LiveScreen::guest_size),
                colors,
            ))
            .child(self.manage(machine, colors, cx))
    }

    /// What the person can do to the machine itself.
    fn manage(&self, machine: &MachineView, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let name = machine.name.clone();
        let busy = self.pending(&name).is_some();
        // Its disk must be whole, without a state saved beside it.
        let why_not = if machine.offline {
            Some("Offline sandboxes cannot be saved or duplicated")
        } else if machine.is_live() {
            Some("Shut it down first")
        } else if machine.saved {
            Some("It is suspended. Resume it, then shut it down first")
        } else {
            None
        };
        type Ask = fn(&mut AppView, String, &mut Window, &mut Context<AppView>);
        let mut asks: Vec<(&'static str, &'static str, &'static str, Option<&str>, Ask)> = vec![
            (
                "save-image",
                "icons/library.svg",
                if machine.sandbox {
                    "Save as template"
                } else {
                    "Save as image"
                },
                why_not,
                AppView::ask_save_image,
            ),
            (
                "duplicate",
                "icons/fan-out.svg",
                if machine.sandbox {
                    "Clone"
                } else {
                    "Duplicate"
                },
                why_not,
                AppView::ask_duplicate,
            ),
        ];
        if machine.sandbox {
            asks.insert(
                0,
                (
                    "resources",
                    "icons/settings.svg",
                    "CPU and memory",
                    machine
                        .who
                        .as_ref()
                        .map(|_| "Wait for the current user to release this sandbox"),
                    AppView::ask_resources,
                ),
            );
        }
        if !machine.temporary {
            asks.push((
                "rename",
                "icons/pencil.svg",
                "Rename",
                why_not,
                AppView::ask_rename_machine,
            ));
        }
        if machine.is_live() {
            asks.push((
                "force-off",
                "icons/plug.svg",
                "Force power off",
                None,
                AppView::ask_force_off,
            ));
        }
        asks.push((
            "delete",
            "icons/trash.svg",
            "Delete",
            machine.is_live().then_some("Shut it down first"),
            AppView::ask_delete_machine,
        ));
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(7.))
            .when(machine.temporary && !machine.offline, |list| {
                let name = name.clone();
                list.child(
                    button(
                        "keep-machine",
                        Some("icons/pin.svg"),
                        "Keep this machine",
                        Weight::Plain,
                        !busy,
                        colors,
                    )
                    .when(!busy, |button| {
                        button.on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                            view.act(MenuAction::KeepVm(name.clone()), cx);
                        }))
                    }),
                )
            })
            .children(asks.into_iter().map(|(id, path, label, why_not, ask)| {
                let weight = if matches!(id, "delete" | "force-off") {
                    Weight::Danger
                } else {
                    Weight::Plain
                };
                let enabled = !busy && why_not.is_none();
                let name = name.clone();
                button(id, Some(path), label, weight, enabled, colors)
                    .when_some(why_not, |button, why| button.tooltip(tip(why.to_owned())))
                    .when(enabled, |button| {
                        button.on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                            ask(view, name.clone(), window, cx);
                        }))
                    })
            }))
    }
}

/// What an agent asks of the person, over everything else on the page.
fn need_notice(machine: &MachineView, colors: &Palette) -> Option<impl IntoElement> {
    let need = machine.need.as_ref()?;
    let who = machine.who.as_ref()?;
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(9.))
            .bg(colors.need_wash)
            .child(icon("icons/hand.svg", colors.need))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(need.clone()))
                    .child(div().text_size(px(12.)).text_color(colors.sub).child(
                        if machine.sandbox {
                            format!("Reply to {} in its chat.", who.described())
                        } else {
                            format!(
                                "{} waits. Take over, do it, then hand the machine back.",
                                who.described()
                            )
                        },
                    )),
            ),
    )
}

fn facts(
    machine: &MachineView,
    guest_size: Option<(u32, u32)>,
    colors: &Palette,
) -> impl IntoElement {
    let rows = [
        ("System", Some(machine.system.to_owned())),
        ("State", Some(machine.state_label().to_owned())),
        (
            "Display",
            guest_size.map(|(width, height)| format!("{width}×{height}")),
        ),
        ("Disk used", Some(format_bytes(machine.disk_bytes))),
        ("Made from", machine.source_image.clone()),
        (
            "When released",
            Some(if machine.temporary { "Deleted" } else { "Kept" }.to_owned()),
        ),
    ];
    div()
        .flex()
        .flex_col()
        .gap(px(5.))
        .text_size(px(12.5))
        .children(rows.into_iter().filter_map(|(label, value)| {
            Some(
                div()
                    .flex()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex_none()
                            .w(px(96.))
                            .text_color(colors.sub)
                            .child(label),
                    )
                    .child(div().min_w_0().truncate().child(value?)),
            )
        }))
}

impl AppView {
    /// The last few things done on this machine.
    fn recent_activity(&self, machine: &MachineView, colors: &Palette) -> Div {
        div()
            .child(section("Recent activity"))
            .child(self.activity(Some(&machine.name), 5, colors))
    }
}

/// Both paths can contain spaces or shell metacharacters, including in a Mac app bundle.
fn sandbox_command(snapshot: &sheprd_vm_menubar::model::BrokerSnapshot, name: &str) -> String {
    fn quote(arg: &str) -> String {
        if !arg.is_empty()
            && arg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        {
            arg.to_owned()
        } else {
            format!("'{}'", arg.replace('\'', "'\\''"))
        }
    }
    let program = if snapshot.broker_bin_path.is_empty() {
        "sheprd-machine-broker".to_owned()
    } else {
        quote(&snapshot.broker_bin_path)
    };
    let socket = if snapshot.socket_display.is_empty() {
        String::new()
    } else {
        format!(" --socket {}", quote(&snapshot.socket_display))
    };
    format!("{program} sandbox run {}{socket} -- uname -a", quote(name))
}

#[cfg(test)]
mod tests;
