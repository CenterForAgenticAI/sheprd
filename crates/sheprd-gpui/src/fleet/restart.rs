//! Restarting a remote machine's `sheprd-remote-control` daemon or
//! `sheprd-relay-agent` service over SSH from Settings > Fleet.

use super::{Error, Fleet, Machine, Standing, agent};
use crate::teleport::Host;
use gpui::App;
use sheprd_client::{ConnectTarget, ScriptLimits};
use sheprd_remote_control::app::service::{LABEL as REMOTE_LABEL, UNIT as REMOTE_UNIT};
use std::{sync::atomic::AtomicBool, time::Duration};

const OUTPUT: u64 = 4 * 1024;
const IDLE: Duration = Duration::from_secs(20);

/// Which user service to restart on a remote machine.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Service {
    RemoteControl,
    RelayAgent,
}

/// The service a machine with `standing` runs, if one can be restarted from
/// Settings > Fleet.
pub(crate) fn service_for(standing: Standing) -> Option<Service> {
    match standing {
        Standing::Agent => Some(Service::RelayAgent),
        Standing::Member | Standing::Outside | Standing::Elsewhere | Standing::Failed => {
            Some(Service::RemoteControl)
        }
        Standing::NoDaemon | Standing::Unchecked | Standing::Removed | Standing::Unknown => None,
    }
}

/// The shell script that restarts `service` on macOS (launchd) or Linux
/// (systemd user unit).
pub(crate) fn script(service: Service) -> String {
    let (label, unit) = match service {
        Service::RemoteControl => (REMOTE_LABEL, REMOTE_UNIT),
        Service::RelayAgent => (agent::LABEL, agent::UNIT),
    };
    let domain = agent::LAUNCHD_DOMAIN;
    format!(
        // i18n: data
        r#"case "$(uname -s)" in
Darwin)
{domain}  plist="$HOME/Library/LaunchAgents/{label}.plist"
  job="$domain/{label}"
  if launchctl print "$job" >/dev/null 2>&1; then
    launchctl kickstart -k "$job" >&2
  elif [ -f "$plist" ]; then
    tries=0
    until launchctl bootstrap "$domain" "$plist" 2>/dev/null; do
      tries=$((tries + 1))
      if [ "$tries" -ge 10 ]; then launchctl bootstrap "$domain" "$plist" >&2; exit 1; fi
      sleep 1
    done
    launchctl kickstart -k "$job" >&2
  else
    echo "service {label} is not installed on this host" >&2
    exit 1
  fi
  ;;
*)
  systemctl --user daemon-reload >&2 || true
  systemctl --user restart {unit} >&2
  ;;
esac
"#
    )
}

/// Runs the restart script on `target` over SSH. Blocking: call off the UI
/// thread.
pub(crate) fn run(
    target: &ConnectTarget,
    service: Service,
    cancelled: &AtomicBool,
) -> Result<(), Error> {
    let host = Host::new(target).map_err(|_| Error::Unsupported)?;
    let mut output = Vec::new();
    host.stream(
        &script(service),
        &[][..],
        &mut output,
        ScriptLimits {
            output: OUTPUT,
            idle: IDLE,
        },
        cancelled,
    )
    .map(drop)
    .map_err(Error::Run)
}

/// Restarts each `(id, machine, service)` in `targets`. All targets enter the
/// acting state synchronously before any SSH work runs.
pub(crate) fn restart_all(
    cx: &mut App,
    targets: Vec<(String, Machine, Service)>,
    done: impl FnOnce(Option<String>, &mut App) + 'static,
) {
    restart_all_with(cx, targets, run, done);
}

pub(crate) fn restart_all_with(
    cx: &mut App,
    targets: Vec<(String, Machine, Service)>,
    runner: fn(&ConnectTarget, Service, &AtomicBool) -> Result<(), Error>,
    done: impl FnOnce(Option<String>, &mut App) + 'static,
) {
    let active: Vec<(String, Machine, Service)> = targets
        .into_iter()
        .filter(|(id, _, _)| !Fleet::acting(cx, id))
        .collect();
    if active.is_empty() {
        done(None, cx);
        return;
    }
    for (id, _, _) in &active {
        Fleet::set_acting(cx, id, true);
    }
    let count = active.len();
    let executor = cx.background_executor().clone();
    cx.spawn(async move |cx| {
        let mut first_failure: Option<String> = None;
        for (id, machine, service) in active {
            let target = machine.target.clone();
            let result = executor
                .spawn(async move { runner(&target, service, &AtomicBool::new(false)) })
                .await;
            let error = result.err().map(|error| {
                if count > 1 {
                    format!("{}: {error}", machine.label)
                } else {
                    error.to_string()
                }
            });
            if first_failure.is_none() {
                first_failure = error;
            }
            cx.update(|cx| {
                Fleet::set_acting(cx, &id, false);
                Fleet::resync_machine(cx, &id);
            });
        }
        cx.update(|cx| {
            Fleet::refresh(cx);
            done(first_failure, cx);
        });
    })
    .detach();
}
