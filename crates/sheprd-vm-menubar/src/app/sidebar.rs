//! The main window's sidebar: every machine, and the pages.

use super::{
    sheets::Source,
    shell::{AppView, Page, title_strip},
    theme::Palette,
    widgets::{Weight, icon, icon_button, state_dot},
    windows,
};
use gpui::{
    ClickEvent, Context, Div, FontWeight, IntoElement, Role, SharedString, Stateful, div,
    prelude::*, px,
};
use sheprd_vm_menubar::{
    model::install,
    overview::{self, Driving, MachineView},
};

impl AppView {
    pub(super) fn sidebar(&self, colors: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let heading = |title: &'static str| {
            div()
                .px(px(8.))
                .pt(px(14.))
                .pb(px(4.))
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.faint)
                .child(title)
        };
        let machines = overview::machines(&self.data.snapshot);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(226.))
            .h_full()
            .bg(colors.side)
            .border_r_1()
            .border_color(colors.line)
            .child(title_strip("sidebar-title"))
            .child(
                div()
                    .id("sidebar")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(9.))
                    .child(
                        self.nav_row("nav-overview", Page::Overview, colors, cx)
                            .child(icon("icons/computer.svg", colors.sub))
                            .child("Overview"),
                    )
                    .child(
                        self.nav_row("nav-hosts", Page::Hosts, colors, cx)
                            .debug_selector(|| "nav-hosts".into())
                            .child(icon("icons/fan-out.svg", colors.sub))
                            .child("All hosts"),
                    )
                    .child(heading("Machines"))
                    .children(
                        machines
                            .iter()
                            .map(|machine| self.machine_row(machine, colors, cx)),
                    )
                    .children(self.making(&machines, colors))
                    .when(machines.is_empty(), |list| {
                        list.child(div().px(px(8.)).py(px(6.)).text_color(colors.faint).child(
                            if self.data.snapshot.connected {
                                "None yet"
                            } else {
                                "Not connected"
                            },
                        ))
                    })
                    .child(
                        self.row("nav-new", false, colors)
                            .text_color(colors.sub)
                            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                                view.ask_new_machine(None, window, cx);
                            }))
                            .child(icon("icons/plus.svg", colors.sub))
                            .child("New machine"),
                    )
                    .child(
                        self.row("nav-sandbox", false, colors)
                            .text_color(colors.sub)
                            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                                view.ask_new_machine(Some(Source::Sandbox), window, cx);
                            }))
                            .child(icon("icons/terminal.svg", colors.sub))
                            .child("New sandbox"),
                    )
                    .child(heading("Manage"))
                    .children(
                        [
                            ("nav-images", Page::Images, "icons/library.svg", "Images"),
                            ("nav-agents", Page::Agents, "icons/plug.svg", "Agents"),
                            (
                                "nav-recordings",
                                Page::Recordings,
                                "icons/play.svg",
                                "Recordings",
                            ),
                            (
                                "nav-activity",
                                Page::Activity,
                                "icons/pulse.svg",
                                "Activity",
                            ),
                        ]
                        .into_iter()
                        .map(|(id, page, path, label)| {
                            self.nav_row(id, page, colors, cx)
                                .child(icon(path, colors.sub))
                                .child(label)
                        }),
                    )
                    // Apart from the machines: these words come from agents,
                    // wherever they work.
                    .child(heading("From agents"))
                    .child(
                        self.nav_row("nav-agent-log", Page::AgentLog, colors, cx)
                            .child(icon("icons/pencil.svg", colors.sub))
                            .child("Agent log"),
                    ),
            )
            .children(self.update_line(colors, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pl(px(16.))
                    .pr(px(10.))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(colors.line)
                    .text_size(px(12.))
                    .text_color(colors.sub)
                    .child(overview::slots_label(&self.data.snapshot))
                    .child(
                        icon_button(
                            "settings",
                            "icons/settings.svg",
                            "Settings",
                            Weight::Plain,
                            colors,
                        )
                        .on_click(cx.listener(
                            |_, _: &ClickEvent, _, cx| {
                                cx.defer(windows::open_settings);
                            },
                        )),
                    ),
            )
    }

    pub(crate) fn nav_row(
        &self,
        id: impl Into<SharedString>,
        page: Page,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.row(id, self.page == page, colors)
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| view.open(page.clone(), cx)))
    }

    /// Machines on their way, which the broker does not list yet.
    fn making(&self, machines: &[MachineView], colors: &Palette) -> Vec<Div> {
        let known = |name: &str| machines.iter().any(|machine| machine.name == name);
        let mut coming: Vec<(String, String)> = self
            .pending
            .values()
            .filter_map(|pending| Some((pending.makes.clone()?, pending.label.to_owned())))
            .collect();
        if let Some(install) = self.data.snapshot.install.as_ref().filter(|i| i.running()) {
            let label = match install::share(install) {
                Some(share) if install.percent.is_some() => {
                    format!("Installing, {:.0}%", share * 100.)
                }
                Some(share) => format!("Downloading, {:.0}%", share * 100.),
                None => "Installing…".to_owned(),
            };
            coming.retain(|(name, _)| *name != install.machine);
            coming.push((install.machine.clone(), label));
        }
        coming.sort();
        coming
            .into_iter()
            .filter(|(name, _)| !known(name))
            .map(|(name, label)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .px(px(9.))
                    .py(px(7.))
                    .child(
                        div()
                            .flex_none()
                            .size(px(8.))
                            .rounded_full()
                            .bg(colors.need),
                    )
                    .child(
                        div().min_w_0().child(div().truncate().child(name)).child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(colors.sub)
                                .child(label),
                        ),
                    )
            })
            .collect()
    }

    fn row(&self, id: impl Into<SharedString>, on: bool, colors: &Palette) -> Stateful<Div> {
        let (hover, ring) = (colors.hover, colors.agent);
        div()
            .id(id.into())
            .role(Role::Button)
            .aria_selected(on)
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(9.))
            .px(px(8.))
            .py(px(6.))
            .rounded(super::theme::RADIUS)
            .border_1()
            .border_color(gpui::transparent_black())
            .focus_visible(move |style| style.border_color(ring))
            .cursor_pointer()
            .when(on, |row| row.bg(colors.selected))
            .when(!on, |row| row.hover(move |style| style.bg(hover)))
    }

    fn machine_row(
        &self,
        machine: &MachineView,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let place = machine.who.as_ref().and_then(|who| who.place_label());
        let place = if machine.sandbox {
            Some(place.map_or_else(
                || "Sandbox".to_owned(),
                |place| format!("Sandbox · {place}"),
            ))
        } else {
            place
        };
        let mark = machine.who.as_ref().map(|who| {
            let path = if who.kind == Driving::NeedsYou {
                "icons/hand.svg"
            } else {
                who.icon
            };
            icon(path, colors.driving(who.kind).0)
        });
        self.nav_row(
            format!("nav-machine-{}", machine.name),
            Page::Machine(machine.name.clone()),
            colors,
            cx,
        )
        .aria_label(format!(
            "{}, {}, {}",
            machine.name,
            machine.system,
            machine.who_label()
        ))
        .child(state_dot(machine, colors))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(machine.name.clone()))
                .children(place.map(|place| {
                    div()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(colors.sub)
                        .child(place)
                })),
        )
        .children(mark)
    }
}
