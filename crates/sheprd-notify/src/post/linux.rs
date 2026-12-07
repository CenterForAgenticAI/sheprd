//! Freedesktop notifications over the session bus, as the app posts them:
//! silent, named after the app, replacing the one with the same tag. The
//! notification server answers a click with a signal to whoever listens, so
//! a thread here hears it and hands the app the notification's link, which
//! reaches the running app or starts it (`sheprd LINK`).

use super::Error;
use sheprd_notify::text::Notification;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
};
use zbus::{
    MatchRule,
    blocking::{Connection, MessageIterator},
    message::Type,
    zvariant::Value,
};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const DEFAULT_ACTION: &str = "default";
/// The app's name in the notification center, as the app posts.
const APP_NAME: &str = "Sheprd";
/// The app's desktop entry, which names its icon.
const DESKTOP_ENTRY: &str = "org.sheprd.Sheprd";
/// Tags remembered for clicks; the oldest go first beyond this.
const MAX_POSTED: usize = 64;

/// The server's id of each notification posted, and its tag.
type Posted = Arc<Mutex<Vec<(u32, String)>>>;

pub(super) struct Bus {
    connection: Connection,
    /// Whether the server reads markup in bodies, so text must be escaped.
    markup: bool,
    posted: Posted,
}

impl Bus {
    pub(super) fn connect(app: PathBuf) -> Result<Self, Error> {
        let connection = Connection::session()?;
        let markup = connection
            .call_method(Some(NAME), PATH, Some(NAME), "GetCapabilities", &())
            .ok()
            .and_then(|reply| reply.body().deserialize::<Vec<String>>().ok())
            .is_some_and(|capabilities| capabilities.iter().any(|c| c == "body-markup"));
        let posted = Posted::default();
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(NAME)?
            .member("ActionInvoked")?
            .build();
        let clicks = MessageIterator::for_match_rule(rule, &connection, Some(64))?;
        let heard = posted.clone();
        std::thread::Builder::new()
            .name("notify-clicks".into())
            .spawn(move || listen(clicks, &heard, &app))
            .map_err(|source| Error::Start {
                app: PathBuf::from("notify-clicks"),
                source,
            })?;
        Ok(Self {
            connection,
            markup,
            posted,
        })
    }

    pub(super) fn post(&mut self, notification: &Notification) -> Result<(), Error> {
        let replaces = lock(&self.posted)
            .iter()
            .rev()
            .find(|(_, tag)| *tag == notification.tag)
            .map_or(0, |(id, _)| *id);
        // Silent: sounds stay with the app's sound settings.
        let hints = HashMap::from([
            ("suppress-sound", Value::from(true)),
            ("desktop-entry", Value::from(DESKTOP_ENTRY)),
        ]);
        let body = if self.markup {
            escape(&notification.body)
        } else {
            notification.body.clone()
        };
        let reply = self.connection.call_method(
            Some(NAME),
            PATH,
            Some(NAME),
            "Notify",
            &(
                APP_NAME,
                replaces,
                "",
                notification.title.as_str(),
                body.as_str(),
                [DEFAULT_ACTION, DEFAULT_ACTION].as_slice(),
                hints,
                -1_i32,
            ),
        )?;
        let id = reply.body().deserialize::<u32>()?;
        let mut posted = lock(&self.posted);
        posted.retain(|(_, tag)| *tag != notification.tag);
        if posted.len() == MAX_POSTED {
            posted.remove(0);
        }
        posted.push((id, notification.tag.clone()));
        Ok(())
    }
}

fn lock(posted: &Posted) -> std::sync::MutexGuard<'_, Vec<(u32, String)>> {
    posted.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Hands each click on a notification posted here to the app.
fn listen(clicks: MessageIterator, posted: &Posted, app: &std::path::Path) {
    for message in clicks {
        let Ok(message) = message else {
            continue;
        };
        let Ok((id, action)) = message.body().deserialize::<(u32, String)>() else {
            continue;
        };
        if action != DEFAULT_ACTION {
            continue;
        }
        let tag = lock(posted)
            .iter()
            .find(|(posted, _)| *posted == id)
            .map(|(_, tag)| tag.clone());
        let Some(tag) = tag else {
            continue;
        };
        match sheprd_client::new_command(app)
            .arg(super::link(&tag))
            .stdin(std::process::Stdio::null())
            .spawn()
        {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
            Err(error) => tracing::warn!(%error, "Cannot open Sheprd for a notification"),
        }
    }
}

/// `text` as markup that shows it as written.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
