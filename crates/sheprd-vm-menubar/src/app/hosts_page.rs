//! VM inventories and installation. Saved SSH hosts work on their own. The desktop
//! can also lend its existing connections, including relay-only routes.

mod install;

use crate::app::{
    sheets::{Field, Sheet, words},
    shell::AppView,
    theme::{CARD_RADIUS, Palette},
    widgets::{Weight, button, section},
};
use gpui::{
    AnyElement, ClickEvent, Context, Div, IntoElement, SharedString, Stateful, div, prelude::*, px,
};
use gpui_kit::component::input::Input;
use sheprd_machine_broker::inventory::{self as ssh, Change};
use sheprd_machine_host::remote::inventory::{self, GuestOs, Host, MachineInfo, MachineState};
use sheprd_vm_menubar::{agent_log, overview};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::{Duration, Instant},
};

const INTERVAL: Duration = Duration::from_secs(30);
const PARALLEL: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    Saved(String),
    Desktop(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Saved(String),
    Desktop(Host),
}

impl Target {
    fn key(&self) -> Key {
        match self {
            Self::Saved(host) => Key::Saved(host.clone()),
            Self::Desktop(host) => Key::Desktop(host.id.clone()),
        }
    }

    fn query(self) -> Listing {
        match self {
            Self::Saved(host) => match ssh::status(&host) {
                Ok(ssh::Status::Broker { machines }) => Listing::Broker(machines),
                Ok(ssh::Status::Desktop { machines }) => Listing::Machines(machines),
                Err(error) => Listing::failed(error),
            },
            Self::Desktop(host) => match host.machines() {
                Ok(machines) => Listing::Machines(machines),
                Err(error) => Listing::failed(error),
            },
        }
    }
}

#[derive(Default)]
pub(crate) struct HostsPage {
    hosts: Vec<Host>,
    saved: Vec<String>,
    listings: HashMap<Key, Listing>,
    queue: VecDeque<Target>,
    active: usize,
    discovering: bool,
    saving: bool,
    install: Option<install::State>,
    finished: Option<Instant>,
    problem: Option<String>,
}

enum Listing {
    Broker(Vec<sheprd_machine_broker_client::protocol::MachineInfo>),
    Machines(Vec<MachineInfo>),
    Failed(String),
}

impl Listing {
    fn failed(error: impl std::fmt::Display) -> Self {
        Self::Failed(error.to_string().chars().take(240).collect())
    }
}

impl HostsPage {
    fn busy(&self) -> bool {
        self.discovering || self.active != 0 || !self.queue.is_empty()
    }

    fn discovered(
        &mut self,
        saved: Result<Vec<String>, ssh::Error>,
        desktop: Result<Vec<Host>, inventory::Error>,
    ) {
        self.discovering = false;
        self.problem = saved.as_ref().err().map(ToString::to_string);
        self.saved = saved.unwrap_or_default();
        self.hosts = desktop.unwrap_or_else(|error| {
            tracing::debug!(%error, "No Sheprd desktop inventory");
            Vec::new()
        });
        let mut labels = HashSet::new();
        let mut duplicates = HashSet::new();
        for host in &self.hosts {
            if !labels.insert(host.label.clone()) {
                duplicates.insert(host.label.clone());
            }
        }
        for host in &mut self.hosts {
            if duplicates.contains(&host.label) {
                host.label = format!("{} · {}", host.label, host.id);
            }
        }
        self.queue = self
            .saved
            .iter()
            .cloned()
            .map(Target::Saved)
            .chain(
                self.hosts
                    .iter()
                    .filter(|host| host.online())
                    .cloned()
                    .map(Target::Desktop),
            )
            .collect();
        let online: HashSet<_> = self.queue.iter().map(Target::key).collect();
        self.listings.retain(|id, _| online.contains(id));
        self.finish_if_idle();
    }

    fn finish_if_idle(&mut self) {
        if !self.busy() {
            self.finished = Some(Instant::now());
        }
    }

    fn next_host(&mut self) -> Option<Target> {
        if self.active >= PARALLEL {
            return None;
        }
        let target = self.queue.pop_front()?;
        self.active += 1;
        Some(target)
    }

    fn received(&mut self, key: Key, listing: Listing) {
        self.active -= 1;
        if !matches!(&key, Key::Saved(host) if !self.saved.contains(host)) {
            self.listings.insert(key, listing);
        }
        self.finish_if_idle();
    }

    fn changed(&mut self, change: Change, host: String) {
        match change {
            Change::Add => {
                self.saved.insert(0, host.clone());
                self.queue.push_front(Target::Saved(host));
            }
            Change::Remove => {
                if self
                    .install
                    .as_ref()
                    .is_some_and(|state| state.host == host)
                {
                    self.install = None;
                }
                self.saved.retain(|name| name != &host);
                self.queue
                    .retain(|target| !matches!(target, Target::Saved(name) if name == &host));
                self.listings.remove(&Key::Saved(host));
            }
        }
        self.finish_if_idle();
    }
}

impl AppView {
    pub(crate) fn follow_hosts(&mut self, cx: &mut Context<Self>) {
        if !self.hosts.saving
            && !self.hosts.installing()
            && !self.hosts.busy()
            && self
                .hosts
                .finished
                .is_none_or(|at| at.elapsed() >= INTERVAL)
        {
            self.hosts.discovering = true;
            cx.notify();
            let job = cx
                .background_executor()
                .spawn(async { (ssh::saved(), inventory::hosts()) });
            cx.spawn(async move |view, cx| {
                let (saved, desktop) = job.await;
                let _ = view.update(cx, |view, cx| {
                    view.hosts.discovered(saved, desktop);
                    cx.notify();
                });
            })
            .detach();
        }
        while let Some(target) = self.hosts.next_host() {
            let key = target.key();
            let job = cx
                .background_executor()
                .spawn(async move { target.query() });
            cx.spawn(async move |view, cx| {
                let listing = job.await;
                let _ = view.update(cx, |view, cx| {
                    view.hosts.received(key, listing);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(super) fn change_host(&mut self, change: Change, host: String, cx: &mut Context<Self>) {
        if self.hosts.saving || self.hosts.discovering || self.hosts.installing() {
            return;
        }
        self.hosts.saving = true;
        self.hosts.problem = None;
        cx.notify();
        let job = cx.background_executor().spawn(async move {
            let result = ssh::update(change, &host);
            (host, result)
        });
        cx.spawn(async move |view, cx| {
            let (host, result) = job.await;
            let _ = view.update(cx, |view, cx| {
                view.hosts.saving = false;
                match result {
                    Ok(()) => view.hosts.changed(change, host),
                    Err(error) => view.hosts.problem = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn host_problem(&self, name: &str) -> Option<&'static str> {
        if self.hosts.saved.iter().any(|host| host == name) {
            return Some("This SSH host is already saved.");
        }
        agent_log::host_problem(name)
    }

    pub(super) fn new_host(&self, field: &Field, cx: &Context<Self>) -> Option<String> {
        let name = field.input.read(cx).value();
        let name = name.trim();
        (!name.is_empty()
            && self.host_problem(name).is_none()
            && !self.hosts.discovering
            && !self.hosts.saving
            && !self.hosts.installing())
        .then(|| name.to_owned())
    }

    pub(super) fn host_form(
        &self,
        field: &Field,
        colors: &Palette,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let name = field.input.read(cx).value();
        let mut form = vec![
            words("Enter an SSH alias or user@host. Sheprd VM reads the machine list over SSH while All hosts is visible.", colors).into_any_element(),
            Input::new(&field.input).aria_label("SSH host").into_any_element(),
            words("Open Sheprd VM on that computer or run its broker. SSH must already work without a password prompt.",colors).into_any_element(),
        ];
        if let Some(problem) = self.host_problem(name.trim()) {
            form.push(
                words(problem, colors)
                    .text_color(colors.danger)
                    .into_any_element(),
            );
        }
        form
    }

    pub(super) fn host_buttons(
        &self,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let editable = !self.hosts.saving && !self.hosts.discovering && !self.hosts.installing();
        let add = button(
            "add-host",
            Some("icons/plus.svg"),
            if self.hosts.saving {
                "Saving…"
            } else {
                "Add SSH host"
            },
            Weight::Primary,
            editable,
            colors,
        )
        .debug_selector(|| "add-host".into())
        .when(editable, |b| {
            b.on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                let field = Self::field_with(String::new(), window, cx);
                field.input.update(cx, |input, cx| {
                    input.set_placeholder("me@server", window, cx)
                });
                view.show_sheet(Sheet::AddHost(field), window, cx);
            }))
        });
        let busy = self.hosts.busy() || self.hosts.finished.is_none();
        let refresh = button(
            "hosts-refresh",
            None,
            if busy { "Refreshing…" } else { "Refresh" },
            Weight::Plain,
            !busy && editable,
            colors,
        )
        .when(!busy && editable, |b| {
            b.on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.hosts.finished = None;
                view.follow_hosts(cx);
            }))
        });
        vec![refresh, add]
    }

    pub(crate) fn hosts_page(&self, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let local = &self.data.snapshot;
        let mut page = div().flex().flex_col().gap(px(12.));
        if let Some(problem) = &self.hosts.problem {
            page = page.child(note(problem, colors).text_color(colors.danger));
        } else if self.hosts.saved.is_empty() && self.hosts.hosts.is_empty() && !self.hosts.busy() {
            page = page.child(note(
                "Add an SSH host to see machines on another computer.",
                colors,
            ));
        }
        let here = group("This computer", "", None, colors).debug_selector(|| "host-local".into());
        page = page.child(if !local.connected {
            here.child(note("Connecting to local machines…", colors))
        } else {
            broker_rows(here, &local.machines, colors)
        });
        for name in &self.hosts.saved {
            let host = name.clone();
            let editable =
                !self.hosts.saving && !self.hosts.discovering && !self.hosts.installing();
            let remove = button(
                SharedString::from(format!("remove-{name}")),
                None,
                "Remove",
                Weight::Plain,
                editable,
                colors,
            )
            .when(editable, |b| {
                b.on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                    view.change_host(Change::Remove, host.clone(), cx);
                }))
            });
            let key = Key::Saved(name.clone());
            let source = match self.hosts.listings.get(&key) {
                Some(Listing::Machines(_)) => "SSH · Sheprd",
                Some(Listing::Broker(_)) => "SSH · VM broker",
                _ => "SSH",
            };
            let card = group(name, source, Some(remove), colors)
                .debug_selector(|| format!("saved-{name}"));
            let card = self.listing(card, &key, colors);
            page = page.child(self.host_install_card(card, name, colors, cx));
        }
        for host in &self.hosts.hosts {
            let card = group(
                &host.label,
                &format!("Sheprd · {}", host.status),
                None,
                colors,
            )
            .debug_selector(|| format!("host-{}", host.id));
            page = page.child(if host.online() {
                self.listing(card, &Key::Desktop(host.id.clone()), colors)
            } else {
                card
            });
        }
        page
    }

    fn listing(&self, card: Div, key: &Key, colors: &Palette) -> Div {
        match self.hosts.listings.get(key) {
            None => card.child(note("Checking machines…", colors)),
            Some(Listing::Failed(reason)) => card.child(note(reason, colors)),
            Some(Listing::Broker(machines)) => broker_rows(card, machines, colors),
            Some(Listing::Machines(machines)) if machines.is_empty() => {
                card.child(note("No machines", colors))
            }
            Some(Listing::Machines(machines)) => card.children(machines.iter().map(|machine| {
                let system = match machine.os {
                    GuestOs::Custom => "Custom",
                    GuestOs::Linux => "Linux",
                    GuestOs::Macos => "macOS",
                    GuestOs::Windows => "Windows",
                };
                let state = match machine.state {
                    MachineState::Stopped => "Stopped",
                    MachineState::Suspended => "Suspended",
                    MachineState::Running => "Running",
                    MachineState::Starting => "Starting…",
                    MachineState::Saving => "Suspending…",
                    MachineState::Failed => "Failed",
                };
                row(
                    &machine.name,
                    system,
                    state,
                    machine.state == MachineState::Running,
                    colors,
                )
            })),
        }
    }
}

fn broker_rows(
    card: Div,
    machines: &[sheprd_machine_broker_client::protocol::MachineInfo],
    colors: &Palette,
) -> Div {
    if machines.is_empty() {
        return card.child(note("No machines", colors));
    }
    card.children(machines.iter().map(|machine| {
        let view = overview::MachineView::new(machine, &Default::default());
        row(
            &view.name,
            view.system,
            view.state_label(),
            view.is_running(),
            colors,
        )
    }))
}
fn group(label: &str, status: &str, remove: Option<Stateful<Div>>, colors: &Palette) -> Div {
    div()
        .flex_none()
        .rounded(CARD_RADIUS)
        .overflow_hidden()
        .border_1()
        .border_color(colors.line)
        .bg(colors.card)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(12.))
                .py(px(8.))
                .bg(colors.side)
                .child(section(label.to_owned()).flex_1().min_w_0().truncate())
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.sub)
                        .child(status.to_owned()),
                )
                .children(remove),
        )
}

fn note(message: &str, colors: &Palette) -> Div {
    div()
        .px(px(12.))
        .py(px(8.))
        .text_color(colors.sub)
        .child(message.to_owned())
}

fn row(
    name: &str,
    system: &'static str,
    state: &'static str,
    running: bool,
    colors: &Palette,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(7.))
        .border_t_1()
        .border_color(colors.line)
        .child(div().flex_1().min_w_0().truncate().child(name.to_owned()))
        .child(
            div()
                .text_size(px(12.))
                .text_color(colors.sub)
                .child(system),
        )
        .child(
            div()
                .w(px(96.))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(if running { colors.running } else { colors.sub })
                .child(
                    div()
                        .size(px(7.))
                        .rounded_full()
                        .when(running, |dot| dot.bg(colors.running)),
                )
                .child(state),
        )
}

#[cfg(test)]
mod tests;
