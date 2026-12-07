//! Handing a notification to the OS. On macOS only the app's own executable
//! may post as the app (the notification center checks the poster's
//! signing identifier against the app's), and Windows names a toast after
//! the app that posts it, so there the app's executable posts each one
//! ([`POST_HELPER`]) and a click starts the app on its own. On Linux the
//! daemon posts over the session bus itself, as the app does, and stays to
//! hear the click, which it hands to the app as a link.

#[cfg(target_os = "linux")]
mod linux;

use sheprd_notify::text::Notification;
#[cfg(not(target_os = "linux"))]
use sheprd_notify::text::POST_HELPER;
use std::path::PathBuf;
#[cfg(not(target_os = "linux"))]
use std::time::{Duration, Instant};

/// How long the app's executable may take to post one.
#[cfg(not(target_os = "linux"))]
const HELPER_WAIT: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: {source}", app.display())]
    Start {
        app: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[cfg(not(target_os = "linux"))]
    #[error("the app could not post: {0}")]
    Helper(String),
    #[cfg(not(target_os = "linux"))]
    #[error("the app took longer than ten seconds to post")]
    Timeout,
    #[cfg(target_os = "linux")]
    #[error("the session bus: {0}")]
    Bus(#[from] zbus::Error),
    #[cfg(not(target_os = "linux"))]
    #[error("{0}")]
    Encode(#[from] serde_json::Error),
}

/// Posts notifications for the app at `app`, its executable.
pub struct Poster {
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    app: PathBuf,
    #[cfg(target_os = "linux")]
    bus: Option<linux::Bus>,
}

impl Poster {
    pub fn new(app: PathBuf) -> Self {
        Self {
            #[cfg(target_os = "linux")]
            bus: None,
            app,
        }
    }

    /// Posts `notification`, replacing the one with its tag where the
    /// platform allows. Blocks until the OS took it.
    pub fn post(&mut self, notification: &Notification) -> Result<(), Error> {
        #[cfg(target_os = "linux")]
        {
            if self.bus.is_none() {
                self.bus = Some(linux::Bus::connect(self.app.clone())?);
            }
            let result = match &mut self.bus {
                Some(bus) => bus.post(notification),
                None => Ok(()),
            };
            // A bus that failed is opened afresh for the next one.
            if result.is_err() {
                self.bus = None;
            }
            result
        }
        #[cfg(not(target_os = "linux"))]
        post_through_app(&self.app, notification)
    }
}

/// Runs the app's executable to post `notification`, read from its input.
#[cfg(not(target_os = "linux"))]
fn post_through_app(app: &std::path::Path, notification: &Notification) -> Result<(), Error> {
    use std::{io::Write, process::Stdio};
    let start = |source| Error::Start {
        app: app.to_owned(),
        source,
    };
    let mut child = sheprd_client::new_command(app)
        .arg(POST_HELPER)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(start)?;
    let bytes = serde_json::to_vec(notification)?;
    if let Some(mut input) = child.stdin.take() {
        input.write_all(&bytes).map_err(start)?;
    }
    let deadline = Instant::now() + HELPER_WAIT;
    loop {
        match child.try_wait().map_err(start)? {
            Some(status) if status.success() => return Ok(()),
            Some(status) => {
                let mut said = String::new();
                if let Some(mut stderr) = child.stderr.take() {
                    use std::io::Read;
                    let _ = (&mut stderr).take(2048).read_to_string(&mut said);
                }
                return Err(Error::Helper(format!("{status}: {}", said.trim())));
            }
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Timeout);
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// The link that opens the notification tagged `tag` in the app.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn link(tag: &str) -> String {
    let mut link = String::from("sheprd://notification?tag=");
    for byte in tag.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            link.push(char::from(byte));
        } else {
            link.push_str(&format!("%{byte:02X}"));
        }
    }
    link
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_tag_travels_whole_in_its_link() {
        assert_eq!(
            super::link("herdr-core:a/b c"),
            "sheprd://notification?tag=herdr-core%3Aa%2Fb%20c"
        );
    }
}
