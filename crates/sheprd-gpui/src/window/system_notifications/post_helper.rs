//! `sheprd __notification-post`: posts one notification that the
//! `sheprd-notify` daemon hands over as JSON on standard input, as the app,
//! and exits. The daemon runs it while no window does. macOS accepts a post
//! only from a process signed as the app, which a helper beside it is not,
//! and Windows names a toast after the app whose ID posts it, so the app's
//! own executable posts. No window, no GPUI, and never a permission prompt:
//! the app asks for that when the user chooses system notifications.
//!
//! A click finds no process to answer it, so the system starts the app:
//! macOS hands it the notification at launch, and Windows its
//! `sheprd://notification` link; either opens the agent by its tag.

use sheprd_notify::text::{Notification, POST_HELPER};
use std::{ffi::OsString, io::Read, process::ExitCode};

/// Runs the helper when `args` ask for it.
pub(crate) fn run_helper(args: &[OsString]) -> Option<ExitCode> {
    if args.first()? != POST_HELPER {
        return None;
    }
    Some(match read().and_then(|notification| post(&notification)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sheprd: {error}"); // i18n: data
            ExitCode::FAILURE
        }
    })
}

/// The notification on standard input.
fn read() -> Result<Notification, String> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(Notification::MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    parse(&bytes)
}

fn parse(bytes: &[u8]) -> Result<Notification, String> {
    if bytes.len() > Notification::MAX_BYTES {
        return Err("the notification is too large".into()); // i18n: data
    }
    let notification: Notification =
        serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    if notification.tag.is_empty() {
        return Err("the notification has no tag".into()); // i18n: data
    }
    Ok(notification)
}

#[cfg(target_os = "macos")]
fn post(notification: &Notification) -> Result<(), String> {
    use block2::RcBlock;
    use objc2_foundation::{NSBundle, NSError, NSString};
    use objc2_user_notifications::{
        UNMutableNotificationContent, UNNotificationRequest, UNUserNotificationCenter,
    };
    use std::{sync::mpsc, time::Duration};

    // The notification center aborts a process outside an app bundle.
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        return Err("not running from the app bundle".into()); // i18n: data
    }
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&notification.title));
    content.setBody(&NSString::from_str(&notification.body));
    // The tag is the request's identifier, so a newer post about the same
    // agent replaces the older one, whether the app or the daemon made it.
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&notification.tag),
        &content,
        None,
    );
    let (sender, answer) = mpsc::channel::<bool>();
    // Runs on a notification-center queue. Whether it failed is all the
    // daemon reports; the system's log has the reason.
    let completion = RcBlock::new(move |error: *mut NSError| {
        let _ = sender.send(error.is_null());
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .addNotificationRequest_withCompletionHandler(&request, Some(&completion));
    match answer.recv_timeout(Duration::from_secs(10)) {
        Ok(true) => Ok(()),
        // Most often: notifications are not allowed for Sheprd.
        Ok(false) => Err("the notification center refused the notification".into()), // i18n: data
        Err(_) => Err("the notification center did not answer".into()),              // i18n: data
    }
}

#[cfg(windows)]
fn post(notification: &Notification) -> Result<(), String> {
    // Names the app to the notification center, as the app does first.
    let shell = super::toast::prepare();
    if !shell.links {
        tracing::warn!("sheprd:// links are not registered; a click will not open the app");
    }
    super::toast::Toasts::default()
        .show(&gpui::SystemNotification {
            tag: notification.tag.clone().into(),
            title: notification.title.clone().into(),
            body: notification.body.clone().into(),
            actions: Vec::new(),
        })
        .map_err(|error| error.to_string())
}

/// The daemon posts over the session bus itself on Linux, where it stays to
/// hear the click.
#[cfg(not(any(target_os = "macos", windows)))]
fn post(_: &Notification) -> Result<(), String> {
    Err("sheprd-notify posts over the session bus here".into()) // i18n: data
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_its_own_argument_runs_the_helper() {
        assert!(run_helper(&[]).is_none());
        assert!(run_helper(&["--help".into()]).is_none());
    }

    #[test]
    fn reads_a_bounded_tagged_notification() {
        let notification =
            parse(br#"{"tag":"herdr-core:t1","title":"Claude finished","body":"api"}"#).unwrap();
        assert_eq!(notification.tag, "herdr-core:t1");
        assert!(parse(br#"{"tag":"","title":"t","body":""}"#).is_err());
        assert!(parse(b"not json").is_err());
        let large = format!(
            r#"{{"tag":"t","title":"t","body":"{}"}}"#,
            "x".repeat(Notification::MAX_BYTES)
        );
        assert!(parse(large.as_bytes()).is_err());
    }
}
