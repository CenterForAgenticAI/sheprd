//! `automation approve`: opens the app's approval dialog for one script,
//! pointed at the host the caller names or runs on. It never approves:
//! the user reads the plan and confirms in the dialog.

use super::Place;
use crate::{
    SheprdWindow,
    automations::{Action, Error, Machine, match_automations},
    control::protocol::{Caller, ErrorCode, Response},
};
use gpui::{Context, Window};
use sheprd_automation::report::{InputKind, ItemRef, RunInput, ScriptState};

pub(super) fn approve(
    view: &mut SheprdWindow,
    caller: &Caller,
    path: &str,
    host: Option<&str>,
    window: &mut Window,
    cx: &mut Context<SheprdWindow>,
) -> Response {
    if !view.activity_panel_listed(crate::sidebar::ActivityPanel::Automations) {
        return refused(&Error::Off);
    }
    let machine = match host {
        Some(name) => match named(view, name) {
            Some(machine) => machine,
            None => return refused(&Error::UnknownHost(name.to_owned())),
        },
        None => callers(view, caller),
    };
    match view.ask_to_approve_automation(&machine, path, window, cx) {
        Ok(true) => {
            super::super::work::bring_forward(window, cx);
            let host = view
                .automations
                .host(&machine)
                .map_or_else(String::new, |host| host.label.clone());
            Response::done(format!(
                "Asked to approve {path} on {host}; it is approved only once the user confirms"
            ))
        }
        Ok(false) => Response::error(
            ErrorCode::WindowBusy,
            "A dialog is open in the window; close it first",
        ),
        Err(error) => {
            if matches!(error, Error::NotRead { .. }) {
                view.automations.refresh();
            }
            refused(&error)
        }
    }
}

/// `automation run`: starts an already-approved script on its host, optionally
/// fed by the window's active selection (`--selection`), explicit typed inputs,
/// or the caller's pane. Never approves a script.
#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    view: &mut SheprdWindow,
    caller: &Caller,
    path_or_name: &str,
    trigger: Option<&str>,
    host: Option<&str>,
    selection: bool,
    input: Option<RunInput>,
    cx: &mut Context<SheprdWindow>,
) -> Response {
    if !view.activity_panel_listed(crate::sidebar::ActivityPanel::Automations) {
        return refused(&Error::Off);
    }
    if selection && input.is_some() {
        return Response::error(
            ErrorCode::InvalidRequest,
            "Cannot combine --selection with explicit input flags",
        );
    }
    let active_ctx = selection
        .then(|| view.active_automation_context(cx))
        .flatten();
    if selection && active_ctx.is_none() {
        return Response::error(
            ErrorCode::NotFound,
            "Nothing is selected in the window to pass to the automation",
        );
    }
    let machine = match host {
        Some(name) => match named(view, name) {
            Some(machine) => machine,
            None => return refused(&Error::UnknownHost(name.to_owned())),
        },
        None => active_ctx
            .as_ref()
            .map(|(m, _)| m.clone())
            .unwrap_or_else(|| callers(view, caller)),
    };
    let Some(host_entry) = view.automations.host(&machine) else {
        return refused(&Error::UnknownHost(host.unwrap_or("local").to_owned()));
    };
    let host_label = host_entry.label.clone();
    if host_entry.busy.is_some() {
        return Response::error(
            ErrorCode::Busy,
            format!("{host_label} is busy running another automation command; try again"),
        );
    }
    let Some(status) = host_entry.status() else {
        view.automations.refresh();
        return refused(&Error::NotRead { host: host_label });
    };

    // Match by exact path, else unique script name when no path separator is present.
    let script = status
        .scripts
        .iter()
        .find(|s| s.path == path_or_name)
        .or_else(|| {
            if path_or_name.contains('/') || path_or_name.contains('\\') {
                return None;
            }
            let matches: Vec<_> = status
                .scripts
                .iter()
                .filter(|s| s.name == path_or_name)
                .collect();
            (matches.len() == 1).then(|| matches[0])
        });
    let Some(script) = script.cloned() else {
        return refused(&Error::NoScript {
            path: path_or_name.to_owned(),
            host: host_label,
        });
    };
    if script.state != ScriptState::Active {
        return Response::error(
            ErrorCode::Failed,
            format!(
                "{} is not approved ({:?}); approve it first",
                script.name, script.state
            ),
        );
    }

    let requested_trigger = match trigger {
        Some(wanted) => {
            let Some(found) = resolve_trigger(&script.triggers, wanted) else {
                return Response::error(
                    ErrorCode::NotFound,
                    format!("{} has no trigger named {wanted}", script.name),
                );
            };
            Some(found)
        }
        None => None,
    };

    let (resolved_trigger, resolved_input) = if let Some(explicit) = input {
        (trigger.map(str::to_owned), Some(explicit))
    } else if let Some((sel_machine, items)) = active_ctx {
        if sel_machine != machine {
            return Response::error(
                ErrorCode::InvalidRequest,
                "The active selection belongs to a different host than --host",
            );
        }
        let target_index = requested_trigger.map(|t| t.index);
        let matched = match_automations(status, &items)
            .into_iter()
            .find(|m| m.path == script.path && target_index.is_none_or(|idx| m.index == idx));
        let Some(matched) = matched else {
            return Response::error(
                ErrorCode::Failed,
                format!("The current selection does not match {}", script.name),
            );
        };
        (Some(matched.trigger), matched.input)
    } else {
        let caller_pane = caller.terminal_id.as_deref().or(caller.pane_id.as_deref());
        let trigger_entry = requested_trigger.or_else(|| {
            script
                .triggers
                .iter()
                .find(|t| t.schedule == "manual")
                .or_else(|| script.triggers.first())
        });
        let inferred = match (trigger_entry.and_then(|t| t.for_each), caller_pane) {
            (Some(InputKind::Pr), Some(pane)) => Some(RunInput::pr_pane(pane)),
            (Some(InputKind::Pane), Some(pane)) => Some(RunInput::new(
                InputKind::Pane,
                vec![ItemRef::Pane {
                    id: pane.to_owned(),
                }],
            )),
            _ => None,
        };
        let chosen_trigger = trigger.map(str::to_owned).or_else(|| {
            trigger_entry.map(|t| t.name.clone().unwrap_or_else(|| (t.index + 1).to_string()))
        });
        (chosen_trigger, inferred)
    };

    view.automation_action(
        &machine,
        Action::RunNow {
            path: script.path.clone(),
            trigger: resolved_trigger,
            input: resolved_input,
        },
        cx,
    );
    Response::done(format!("Started {} on {host_label}", script.name))
}

/// Resolves a requested trigger matching daemon precedence: exact trigger name
/// first, falling back to 1-based trigger number only when no name matches.
fn resolve_trigger<'a>(
    triggers: &'a [sheprd_automation::report::TriggerStatus],
    wanted: &str,
) -> Option<&'a sheprd_automation::report::TriggerStatus> {
    triggers
        .iter()
        .find(|t| t.name.as_deref() == Some(wanted))
        .or_else(|| {
            triggers
                .iter()
                .find(|t| (t.index + 1).to_string() == wanted)
        })
}

/// The machine a host named by endpoint ID, or else by label, reaches.
fn named(view: &SheprdWindow, name: &str) -> Option<Machine> {
    let hosts = &view.automations.hosts;
    hosts
        .iter()
        .find(|host| host.endpoint.as_deref() == Some(name))
        .or_else(|| hosts.iter().find(|host| host.label == name))
        .map(|host| host.machine.clone())
}

/// The machine the caller's workspace runs on, or this one.
fn callers(view: &SheprdWindow, caller: &Caller) -> Machine {
    Place::of(view, caller)
        .ok()
        .and_then(|place| Machine::of(&view.endpoints[place.index].connection.target))
        .unwrap_or(Machine::Local)
}

pub(super) fn code(error: &Error) -> ErrorCode {
    match error {
        Error::UnknownHost(_) | Error::NoScript { .. } => ErrorCode::NotFound,
        Error::NotRead { .. } => ErrorCode::Busy,
        Error::Off | Error::UnsupportedHost => ErrorCode::Unsupported,
        _ => ErrorCode::Failed,
    }
}

fn refused(error: &Error) -> Response {
    Response::error(code(error), error.to_string())
}
