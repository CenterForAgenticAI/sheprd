//! What reaches the person outside the app's windows: a notification when an
//! agent needs them, and the system-wide shortcut that disconnects every one.

#[cfg(target_os = "macos")]
use super::Running;
#[cfg(target_os = "macos")]
use super::shortcut::Shortcut;
use super::{shell::Page, windows};
use gpui::{App, Global, SystemNotification};
use sheprd_vm_menubar::{
    controller::{MenuController, Ticket},
    model::BrokerSnapshot,
    overview,
};
use std::{collections::BTreeMap, rc::Rc, time::Duration};

const TICK: Duration = Duration::from_millis(300);
/// Whether the system-wide shortcut can be had. Wayland gives none to apps.
pub(crate) const HAS_SHORTCUT: bool = cfg!(target_os = "macos");
/// The shortcut's keys as macOS writes them.
pub(crate) const KEYS_LABEL: &str = "⌃⌥⌘.";
const DISCONNECTED: &str = "disconnected";
const NEEDS: &str = "needs/";

struct Alerts {
    #[cfg(target_os = "macos")]
    shortcut: Shortcut,
    /// What each machine that needs the person asked for.
    needs: BTreeMap<String, String>,
    disconnecting: Option<Ticket>,
}

impl Global for Alerts {}

/// Watches the controller for as long as the app runs.
pub(crate) fn start(controller: Rc<MenuController>, cx: &mut App) {
    cx.set_global(Alerts {
        #[cfg(target_os = "macos")]
        shortcut: Shortcut::default(),
        needs: BTreeMap::new(),
        disconnecting: None,
    });
    cx.on_system_notification_response(|response, cx| {
        let machine = response.tag.strip_prefix(NEEDS).map(str::to_owned);
        windows::open_main(machine.map(Page::Machine), cx);
    });
    #[cfg(target_os = "macos")]
    {
        let presses = Shortcut::presses();
        cx.spawn(async move |cx| {
            while presses.recv().await.is_ok() {
                cx.update(disconnect);
            }
        })
        .detach();
    }
    cx.spawn(async move |cx| {
        loop {
            cx.update(|cx| tick(&controller, cx));
            cx.background_executor().timer(TICK).await;
        }
    })
    .detach();
}

/// Whether the shortcut is wanted but another app has it.
#[cfg(target_os = "macos")]
pub(crate) fn shortcut_refused(cx: &App) -> bool {
    cx.try_global::<Alerts>()
        .is_some_and(|alerts| alerts.shortcut.refused())
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn shortcut_refused(_: &App) -> bool {
    false
}

#[cfg(target_os = "macos")]
fn disconnect(cx: &mut App) {
    let ticket = cx
        .global::<Running>()
        .controller
        .dispatch(sheprd_vm_menubar::model::MenuAction::EmergencyDisconnect);
    cx.global_mut::<Alerts>().disconnecting = Some(ticket);
    say(DISCONNECTED, "Disconnecting all agents…", "", cx);
}

fn say(tag: &str, title: &str, body: &str, cx: &App) {
    cx.show_system_notification(SystemNotification {
        tag: tag.to_owned().into(),
        title: title.to_owned().into(),
        body: body.to_owned().into(),
        actions: Vec::new(),
    });
}

fn tick(controller: &MenuController, cx: &mut App) {
    let snapshot = controller.snapshot();
    #[cfg(target_os = "macos")]
    cx.global_mut::<Alerts>()
        .shortcut
        .hold(snapshot.prefs.shortcut);
    super::update::advance(controller, &snapshot, cx);

    let alerts = cx.global_mut::<Alerts>();
    if let Some(ticket) = alerts.disconnecting
        && controller.is_done(ticket)
    {
        alerts.disconnecting = None;
        let failed = controller
            .feedback()
            .filter(|said| said.ticket == ticket && said.failed);
        match failed {
            Some(said) => say(DISCONNECTED, "Agents are still connected", &said.text, cx),
            None => say(
                DISCONNECTED,
                "Every agent is disconnected",
                "Connect each one again when you’re ready.",
                cx,
            ),
        }
    }

    // A broker that restarts has not answered anyone's question.
    if !snapshot.connected {
        return;
    }
    let now = needs(&snapshot);
    let alerts = cx.global_mut::<Alerts>();
    if alerts.needs == now {
        return;
    }
    let before = std::mem::replace(&mut alerts.needs, now.clone());
    for machine in before.keys().filter(|name| !now.contains_key(*name)) {
        cx.dismiss_system_notification(&format!("{NEEDS}{machine}"))
            .detach();
    }
    // An open window already shows it.
    if !snapshot.prefs.notify || cx.active_window().is_some() {
        return;
    }
    for machine in overview::machines(&snapshot) {
        if let Some((title, body)) = alert(&machine, before.get(&machine.name)) {
            say(&format!("{NEEDS}{}", machine.name), &title, &body, cx);
        }
    }
}

/// What each machine that waits for the person asked for.
fn needs(snapshot: &BrokerSnapshot) -> BTreeMap<String, String> {
    overview::machines(snapshot)
        .into_iter()
        .filter_map(|machine| Some((machine.name, machine.need?)))
        .collect()
}

/// The notification for `machine`, unless it asked the same `before`.
fn alert(machine: &overview::MachineView, before: Option<&String>) -> Option<(String, String)> {
    let need = machine.need.as_ref()?;
    if before == Some(need) {
        return None;
    }
    let who = machine.who.as_ref()?;
    let place = who.place.as_ref().map(overview::Place::label);
    let machine = match place {
        Some(place) => format!("{} · {place}", machine.name),
        None => machine.name.clone(),
    };
    Some((
        format!("{} needs you", who.name),
        format!("{need}\n{machine}"),
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use sheprd_machine_broker_client::protocol::{
        GuestOs, LeaseRole, LeaseSummary, MachineInfo, MachineState, Owner, OwnerContext, OwnerKind,
    };
    use std::collections::BTreeSet;

    #[test]
    fn each_new_need_is_said_once_with_who_and_where() {
        let owner = Owner::new("codex", "Codex", OwnerKind::Agent)
            .unwrap()
            .with_context(OwnerContext::new("storefront", Some("apple-pay".into())).ok());
        let info = MachineInfo {
            network: Default::default(),
            name: "qa".into(),
            guest_os: GuestOs::Macos,
            sandbox: false,
            state: MachineState::Running,
            saved: false,
            ready: true,
            disk_bytes: 0,
            driver: Some(LeaseSummary {
                handoff_notes: false,
                owner,
                role: LeaseRole::Driver,
                disposable: false,
                source_image: None,
                expires_in_seconds: 60,
                paused_for_human: Some("Sign in".into()),
            }),
            watchers: 0,
            disposable: false,
            source_image: None,
            parked: None,
        };
        let machine = overview::MachineView::new(&info, &BTreeSet::new());
        assert_eq!(
            alert(&machine, None),
            Some((
                "Codex needs you".to_owned(),
                "Sign in\nqa · storefront / apple-pay".to_owned()
            ))
        );
        assert_eq!(alert(&machine, Some(&"Sign in".to_owned())), None);
        assert!(alert(&machine, Some(&"Approve 2FA".to_owned())).is_some());
    }
}
