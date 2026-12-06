//! `sheprd notifications [status]`: what `sheprd-notify`, which posts system
//! notifications about this computer's agents while Sheprd is closed, is
//! doing, as the daemon itself reports it (`sheprd-notify status --json`).

use super::Output;
use serde_json::Value;

pub(in crate::control::client) fn status() -> crate::Result<Output> {
    let Some((daemon, _)) = crate::window::system_notifications::programs() else {
        return Ok(Output::data(
            // i18n: data
            "sheprd-notify is not installed beside Sheprd",
            &serde_json::json!({ "available": false }),
        )?
        .nothing());
    };
    let output = crate::window::system_notifications::daemon_command(&daemon)
        .args(["status", "--json"])
        .stdin(std::process::Stdio::null())
        .output()?;
    let mut report: Value = serde_json::from_slice(&output.stdout)?;
    if let Some(fields) = report.as_object_mut() {
        fields.insert("available".into(), Value::Bool(true));
    }
    Output::data(text(&report), &report)
}

/// The report for a person.
fn text(report: &Value) -> String {
    let flag = |key: &str| report[key].as_bool().unwrap_or(false);
    // i18n: data
    let state = match (flag("running"), flag("app_posting"), flag("installed")) {
        (true, true, _) => "running; Sheprd is open and posts its own notifications",
        (true, false, _) => "running; posting while Sheprd is closed",
        (false, _, true) => "installed but not running",
        (false, _, false) if flag("wanted") => {
            "not installed yet; Sheprd sets it up when it starts"
        }
        (false, _, false) => "off",
    };
    let mut lines = vec![
        format!("sheprd-notify: {state}"), // i18n: data
        format!(
            // i18n: data
            "delivery: {}; when closed: {}",
            report["delivery"].as_str().unwrap_or("?"),
            if flag("when_closed") { "on" } else { "off" }
        ),
    ];
    if let Some(error) = report["error"].as_str() {
        lines.push(format!("last error: {error}")); // i18n: data
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn says_who_posts() {
        let text = super::text(&json!({
            "running": true, "app_posting": false, "installed": true,
            "delivery": "system", "when_closed": true, "error": "refused"
        }));
        assert_eq!(
            text,
            "sheprd-notify: running; posting while Sheprd is closed\n\
             delivery: system; when closed: on\nlast error: refused"
        );
        let off = super::text(&json!({"delivery": "app", "when_closed": true}));
        assert!(off.starts_with("sheprd-notify: off"), "{off}");
    }
}
