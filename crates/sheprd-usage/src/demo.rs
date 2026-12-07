//! Plan usage for Sheprd's demo (`docs/demo-mode-plan.md`): made-up
//! reports for a few providers, read from no sign-in and no network. Each
//! window fills a little with every read, as agents at work would fill it,
//! and Codex's runs close to its limit so the warnings show.

use crate::{
    Result,
    model::{Account, Balance, Kind, Provider, Report, Unit, Window},
    registry,
    text::Text,
};
use std::time::{Duration, SystemTime};

/// How a made-up plan looks: its provider, account, and how full each of
/// its windows starts.
struct Plan {
    provider: &'static str,
    email: &'static str,
    plan: &'static str,
    session: f64,
    weekly: f64,
}

const PLANS: [Plan; 5] = [
    Plan {
        provider: "claude",
        email: "sam@acme.example",
        plan: "Max 20x",
        session: 34.,
        weekly: 41.,
    },
    Plan {
        provider: "codex",
        email: "sam@acme.example",
        plan: "Pro",
        session: 81.,
        weekly: 88.,
    },
    Plan {
        provider: "cursor",
        email: "sam@acme.example",
        plan: "Ultra",
        session: 12.,
        weekly: 27.,
    },
    Plan {
        provider: "copilot",
        email: "sam-acme",
        plan: "Business",
        session: 22.,
        weekly: 35.,
    },
    Plan {
        provider: "gemini",
        email: "sam@acme.example",
        plan: "AI Ultra",
        session: 6.,
        weekly: 18.,
    },
];

/// Every made-up report, as of `now`.
pub(crate) fn reports(now: SystemTime) -> Vec<(Provider, Result<Report>)> {
    // Minutes into the hour, so each read finds a little more used.
    let minutes = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() / 60 % 60) as f64;
    PLANS
        .iter()
        .filter_map(|plan| {
            let provider = registry::find(plan.provider)?;
            let account = Account {
                email: Some(Text::service(plan.email)),
                plan: Some(Text::service(plan.plan)),
            };
            let session_reset = now + Duration::from_secs((60 - minutes as u64) * 60 + 2 * 3600);
            let weekly_reset = now + Duration::from_secs(3 * 86_400 + 5 * 3600);
            let report = Report::new(
                provider,
                account,
                vec![
                    Window::new(
                        Kind::Session,
                        plan.session + minutes / 4.,
                        Some(session_reset),
                        Kind::Session.length(),
                    ),
                    Window::new(
                        Kind::Weekly,
                        plan.weekly + minutes / 20.,
                        Some(weekly_reset),
                        Kind::Weekly.length(),
                    ),
                ],
            );
            let report = if plan.provider == "cursor" {
                report.with_balances([Balance {
                    label: Text::service("On-demand"),
                    amount: 14.20 + minutes / 10.,
                    unit: Unit::Currency("USD".to_owned()),
                    total: Some(50.),
                }])
            } else {
                report
            };
            Some((provider, Ok(report)))
        })
        .collect()
}
