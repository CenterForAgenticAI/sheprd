//! A script's webhooks as the phone shows them: whether GitHub reaches this
//! computer and what the last deliveries did. Never a URL or a secret, and
//! nothing the phone could change.

use super::clean;
use serde_json::{Value, json};
use sheprd_automation::report::{ScriptStatus, Status, WebhookDelivery};

/// Deliveries the phone lists.
const SHOWN: usize = 10;

pub(super) fn rows(status: &Status, script: &ScriptStatus) -> Vec<Value> {
    status
        .webhooks
        .iter()
        .filter(|hook| hook.script.as_ref() == Some(&script.path))
        .map(|hook| {
            let state = match &hook.repo {
                None => "not_connected",
                Some(_) if status.receiving && !hook.out_of_date && !hook.unused => "connected",
                Some(_) => "unreachable",
            };
            let deliveries: Vec<_> = hook.deliveries.iter().take(SHOWN).map(delivery).collect();
            json!({
                "trigger": clean(&hook.trigger, 120),
                "repo": hook.repo.as_deref().map(|repo| clean(repo, 200)),
                "state": state, "last": hook.last_delivery, "deliveries": deliveries,
            })
        })
        .collect()
}

fn delivery(delivery: &WebhookDelivery) -> Value {
    let (text, tone) = did(delivery);
    let mut event = clean(&delivery.event, 64);
    if event.is_empty() {
        event = "unknown".to_owned();
    }
    if !delivery.about.action.is_empty() {
        event = format!("{event} · {}", clean(&delivery.about.action, 100));
    }
    json!({
        "at": delivery.at, "event": event, "text": text, "tone": tone, "run": delivery.run,
    })
}

/// What it did, and the color that says so: `done`, `working` for what needs
/// a look, `blocked` for what was refused, else `unknown`.
fn did(delivery: &WebhookDelivery) -> (String, &'static str) {
    let (text, tone) = match delivery.outcome.as_str() {
        "fired" => {
            return match (delivery.run, delivery.late) {
                (Some(run), false) => (format!("Started run #{run}"), "done"),
                (Some(run), true) => (format!("Started run #{run}, late"), "working"),
                (None, _) => ("Accepted, no run of its own".to_owned(), "unknown"),
            };
        }
        "filtered" => return (skipped(delivery), "unknown"),
        "nudged" => ("Refreshed pull requests", "done"),
        "ping" => ("GitHub’s test delivery", "done"),
        "stale" => ("Skipped: too old", "unknown"),
        "duplicate" => ("Skipped: came before", "unknown"),
        "requested" => ("Asked GitHub to send it again", "unknown"),
        "unsigned" => ("Refused: wrong signature", "blocked"),
        "not_github" => ("Refused: not sent by GitHub", "blocked"),
        "rate" | "queue_full" => ("Refused: too many at once", "working"),
        "no_addresses" => ("Refused: GitHub’s addresses not known yet", "working"),
        _ => return (format!("Answered {}", delivery.status), "unknown"),
    };
    (text.to_owned(), tone)
}

fn skipped(delivery: &WebhookDelivery) -> String {
    let field = match delivery.about.missed.as_deref() {
        None => return "Skipped".to_owned(),
        Some("event") => return "Skipped: not an event the script asks for".to_owned(),
        Some("fork") => return "Skipped: from a fork".to_owned(),
        Some(path) => match path.rsplit('.').next().unwrap_or(path) {
            "head_branch" | "ref" => "branch".to_owned(),
            field => clean(field, 64),
        },
    };
    match &delivery.about.found {
        Some(found) => format!("Skipped: {field} is {}", clean(found, 100)),
        None => format!("Skipped: {field} does not match"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use sheprd_automation::report::{DeliveryAbout, ScriptState, WebhookStatus};

    #[test]
    fn a_script_shows_its_own_webhooks_without_their_urls() {
        let script = ScriptStatus {
            path: "/r/fix-ci.luau".into(),
            name: "fix-ci".into(),
            repo: Some("/r".into()),
            hash: "h".into(),
            state: ScriptState::Active,
            reason: None,
            caps: None,
            triggers: Vec::new(),
            plan: None,
            last_run: None,
            running: None,
            tokens_today: None,
        };
        let came = |outcome: &str, run, late, about| WebhookDelivery {
            at: 5,
            event: "workflow_run".into(),
            about,
            status: 200,
            outcome: outcome.into(),
            run,
            late,
        };
        let branch = DeliveryAbout {
            action: "failure".into(),
            branch: "x".into(),
            missed: Some("body.workflow_run.head_branch".into()),
            found: Some("fix/\u{202e}tabs".into()),
        };
        let hook = WebhookStatus {
            script: Some(script.path.clone()),
            trigger: "main-ci".into(),
            repo: Some("o/r".into()),
            last_delivery: Some(5),
            deliveries: vec![
                came("fired", Some(212), false, DeliveryAbout::default()),
                came("fired", Some(209), true, DeliveryAbout::default()),
                came("filtered", None, false, branch),
                came("unsigned", None, false, DeliveryAbout::default()),
            ],
            ..WebhookStatus::default()
        };
        let other = WebhookStatus {
            script: None,
            ..hook.clone()
        };
        let mut status = Status {
            receiving: true,
            webhooks: vec![hook, other],
            ..Status::default()
        };
        let rows = rows(&status, &script);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["state"], "connected");
        let said: Vec<_> = rows[0]["deliveries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| (row["text"].as_str().unwrap(), row["tone"].as_str().unwrap()))
            .collect();
        assert_eq!(said[0], ("Started run #212", "done"));
        assert_eq!(said[1], ("Started run #209, late", "working"));
        assert!(said[2].0.starts_with("Skipped: branch is fix/"));
        assert!(!said[2].0.contains('\u{202e}'), "{}", said[2].0);
        assert_eq!(said[3], ("Refused: wrong signature", "blocked"));
        assert_eq!(rows[0]["deliveries"][2]["event"], "workflow_run · failure");

        let state = |status: &Status| super::rows(status, &script)[0]["state"].clone();
        // As while the automation daemon is stopped, whatever the relay says.
        status.receiving = false;
        assert_eq!(state(&status), "unreachable");
        status.receiving = true;
        status.webhooks[0].unused = true;
        assert_eq!(state(&status), "unreachable");
        status.webhooks[0].repo = None;
        assert_eq!(state(&status), "not_connected");
    }
}
