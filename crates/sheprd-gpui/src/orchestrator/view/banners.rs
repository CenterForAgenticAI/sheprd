//! Sync problems on screen: the header's problems chip and the list it
//! opens, grouped with one fix each, and a banner only for what needs the
//! person now: a missing Azure DevOps token, or a project that synced and
//! stopped. A problem the view opened on stays in the chip's list.

use super::{
    Event, Menu, OrchestratorView,
    look::{Look, RED, YELLOW},
    problems::{Fix, Group, Kind, ProblemId, first_line},
};
use crate::{config::corners, i18n::fl, orchestrator::Provider};
use gpui::{prelude::*, *};

/// The problems list's width.
const LIST_WIDTH: f32 = 460.;

impl OrchestratorView {
    /// The header's chip: how many projects have a problem, red or yellow
    /// until their list is opened, quiet after.
    pub(super) fn render_problems_chip(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let problems = self.problems();
        if problems.is_empty() {
            return None;
        }
        let look = &self.look;
        let theme = &look.theme;
        // Projects by repository key: two may share a name.
        let mut projects: Vec<&str> = Vec::new();
        for problem in &problems {
            if !projects.contains(&problem.at.0.as_str()) {
                projects.push(&problem.at.0);
            }
        }
        let unseen = problems
            .iter()
            .filter(|problem| !self.problem_state.seen.contains(&problem.id()));
        let hue = unseen.fold(None, |hue, problem| match hue {
            Some(RED) => Some(RED),
            _ => Some(problem.hue),
        });
        let color = hue.map_or(theme.subtext(), |hue| look.hue(hue));
        let open = self.menu == Some(Menu::Problems);
        let label = fl!("orchestrator-problems", count = projects.len());
        Some(
            div()
                .id("orchestrator-problems")
                .debug_selector(|| "orchestrator-problems".into())
                .role(Role::Button)
                .aria_label(label)
                .flex_none()
                .relative()
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py(px(2.))
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgb(if hue.is_some() { color } else { theme.active }))
                .when_some(hue.filter(|_| open), |el, hue| el.bg(rgb(look.wash(hue))))
                .text_size(look.small())
                .text_color(rgb(color))
                .cursor_pointer()
                .child(self.measure_room(Menu::Problems))
                .child(look.icon("icons/error.svg", 12., color))
                .child(projects.len().to_string())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_problems();
                    cx.notify();
                }))
                .when(open, |el| el.child(self.render_problems_list(cx))),
        )
    }

    /// Opens or shuts the problems list; opening it marks them all seen.
    pub(super) fn toggle_problems(&mut self) {
        self.toggle_menu(Menu::Problems);
        if self.menu == Some(Menu::Problems) {
            self.problem_state.seen = self
                .problems()
                .into_iter()
                .map(|problem| problem.id())
                .collect();
        }
    }

    fn render_problems_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let look = &self.look;
        let theme = &look.theme;
        let problems = self.problems();
        let details: String = problems
            .iter()
            .map(|problem| problem.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n"); // i18n: data
        let rows = self
            .problem_groups(&problems)
            .into_iter()
            .enumerate()
            .map(|(index, group)| self.render_group(index, group, cx))
            .collect::<Vec<_>>();
        let heading = div()
            .px_2()
            .pt_1()
            .pb_2()
            .flex()
            .items_center()
            .gap_2()
            .text_size(look.small())
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("orchestrator-problems-title")),
            )
            .child(
                look.compact_button(
                    "orchestrator-problems-copy",
                    fl!("orchestrator-problems-copy"),
                )
                .debug_selector(|| "orchestrator-problems-copy".into())
                .on_click(move |_, _, cx| {
                    crate::window::clipboard::write::write_item(
                        ClipboardItem::new_string(details.clone()),
                        cx,
                    );
                }),
            );
        self.drop_down_at(
            Menu::Problems,
            Anchor::TopLeft,
            crate::motion::pop_in(
                self.bounded_menu(
                    Menu::Problems,
                    LIST_WIDTH,
                    "orchestrator-problems-list",
                    div()
                        .id("orchestrator-problems-rows")
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .child(heading)
                        .children(rows)
                        .text_color(rgb(theme.foreground)),
                ),
                "orchestrator-problems-menu",
            ),
            cx,
        )
    }

    /// One group: its dot, what it is with the projects it holds, its fix.
    fn render_group(&self, index: usize, group: Group, cx: &mut Context<Self>) -> AnyElement {
        let look = &self.look;
        let theme = &look.theme;
        let fix = group.kind.fix().map(|fix| {
            let label = match fix {
                Fix::SignIn(_) if group.kind == Kind::AppNotInstalled => {
                    fl!("orchestrator-problem-fix-install")
                }
                Fix::SignIn(Provider::Github) => fl!("orchestrator-problem-fix-github"),
                Fix::SignIn(_) => fl!("orchestrator-problem-fix-connect"),
                Fix::StartDolt => fl!("orchestrator-problem-fix-dolt"),
                Fix::Retry => fl!("orchestrator-problem-fix-retry"),
            };
            let sources = group.sources.clone();
            look.compact_button(("orchestrator-problem-fix", index), label)
                .debug_selector(move || format!("orchestrator-problem-fix-{index}"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    match fix {
                        Fix::SignIn(provider) => cx.emit(Event::SignIn(provider)),
                        Fix::StartDolt => this.start_dolt(&sources),
                        Fix::Retry => this.ask_refresh(),
                    }
                    cx.notify();
                }))
        });
        div()
            .debug_selector(move || format!("orchestrator-problem-{index}"))
            .px_2()
            .py(px(6.))
            .flex()
            .items_start()
            .gap_2()
            .border_t_1()
            .border_color(rgb(theme.active))
            .text_size(look.small())
            .child(div().pt(px(5.)).child(look.dot(look.hue(group.hue), 6.)))
            .child(div().flex_1().min_w_0().child(group.title()))
            .children(fix)
            .into_any_element()
    }

    /// What needs the person now: each missing Azure DevOps token, then
    /// the projects that stopped syncing, as one line that opens the list.
    pub(super) fn render_banners(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let look = &self.look;
        let problems = self.problems();
        let mut banners: Vec<AnyElement> = problems
            .iter()
            .filter(|problem| {
                problem.kind.urgent() && !self.problem_state.dismissed.contains(&problem.id())
            })
            .enumerate()
            .map(|(index, problem)| {
                banner(
                    look,
                    problem.hue,
                    "icons/azure-devops.svg",
                    problem.text.clone(),
                )
                .debug_selector(|| "orchestrator-banner-sign-in".into())
                .id(("orchestrator-banner-sign-in", index))
                .cursor_pointer()
                .child(self.dismiss(
                    format!("orchestrator-banner-sign-in-dismiss-{index}"),
                    vec![problem.id()],
                    cx,
                ))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::SignIn(Provider::Azure))))
                .into_any_element()
            })
            .collect();
        let fresh = self.fresh_problems(&problems);
        if let [first, ..] = fresh.as_slice() {
            let text = match fresh.as_slice() {
                [only] => first_line(&only.text),
                many => {
                    let mut keys: Vec<&str> = Vec::new();
                    let mut projects: Vec<&str> = Vec::new();
                    for problem in many {
                        if !keys.contains(&problem.at.0.as_str()) {
                            keys.push(&problem.at.0);
                            projects.push(&problem.project);
                        }
                    }
                    fl!(
                        "orchestrator-problems-stopped",
                        count = projects.len(),
                        projects = projects.join(", ") // i18n: data
                    )
                }
            };
            let ids = fresh.iter().map(|problem| problem.id()).collect();
            banners.push(
                banner(look, first.hue, "icons/error.svg", text)
                    .debug_selector(|| "orchestrator-banner".into())
                    .id("orchestrator-banner")
                    .cursor_pointer()
                    .child(self.dismiss("orchestrator-banner-dismiss".into(), ids, cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.menu != Some(Menu::Problems) {
                            this.toggle_problems();
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        banners
    }

    /// A banner's ×, which hides the problems `ids` until they change or
    /// their source syncs again.
    fn dismiss(&self, id: String, ids: Vec<ProblemId>, cx: &mut Context<Self>) -> Stateful<Div> {
        let selector = id.clone();
        self.look
            .icon_button(
                SharedString::from(id),
                "icons/close.svg",
                fl!("orchestrator-dismiss"),
            )
            .debug_selector(move || selector)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.problem_state.dismissed.extend(ids.iter().cloned());
                cx.notify();
            }))
    }
}

/// One banner's line, cut short with an ellipsis.
fn banner(look: &Look, hue: usize, icon: &'static str, text: String) -> Div {
    let hue = if hue == RED { RED } else { YELLOW };
    div()
        .flex_none()
        .mx_4()
        .mb_2()
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_1()
        .rounded(px(corners::CONTROL))
        .bg(rgb(look.wash(hue)))
        .text_size(look.small())
        .child(look.icon(icon, 13., look.hue(hue)))
        .child(div().flex_1().min_w_0().truncate().child(text))
}
