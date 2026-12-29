//! The page a browser shows once a sign-in is over. It loads nothing, and
//! everything a server said is escaped and cut short.
use crate::client::owner::{Owner, SHEPRD};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write as _,
    io::{Read, Write},
    net::{Shutdown, TcpStream},
    time::{Duration, Instant},
};

const STYLE: &str = include_str!("page.css");
const SCRIPT: &str = include_str!("page.js");
pub(in crate::client) const LOGO: &str = r##"<svg class="logo" viewBox="0 0 100 100" aria-hidden="true"><defs><linearGradient id="g" x1="0" y1="0" x2=".35" y2="1"><stop offset="0" stop-color="#f39a5a"/><stop offset="1" stop-color="#d65f2a"/></linearGradient></defs><rect width="100" height="100" rx="22" fill="url(#g)"/><g fill="#fff8f0"><path d="M50 50C60 50 70 60 72 68C74 76 68 80 61 79C56 78 54 76 50 76C46 76 44 78 39 79C32 80 26 76 28 68C30 60 40 50 50 50Z"/><ellipse cx="27" cy="45" rx="7" ry="9" transform="rotate(-25 27 45)"/><ellipse cx="41" cy="31" rx="7" ry="10" transform="rotate(-8 41 31)"/><ellipse cx="59" cy="31" rx="7" ry="10" transform="rotate(8 59 31)"/><ellipse cx="73" cy="45" rx="7" ry="9" transform="rotate(25 73 45)"/></g></svg>"##;

/// What the browser shows when it returns from a sign-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReturnPage {
    /// The app it returns to: its name, logo and links.
    pub owner: &'static Owner,
    /// The server's name, or empty to leave it out.
    pub server: String,
    /// A link back to the app, of its own scheme. Others are ignored.
    pub link: Option<String>,
    pub text: PageText,
}

/// Every word on the page. Plain text, not HTML.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageText {
    /// The language of the other fields, such as `en`.
    pub lang: String,
    pub signed_in: String,
    pub signed_in_detail: String,
    pub declined: String,
    pub declined_detail: String,
    pub failed: String,
    pub failed_detail: String,
    /// For a return that belongs to no waiting sign-in.
    pub expired: String,
    pub expired_detail: String,
    /// Why it failed, when the server gave no words of its own.
    pub no_token: String,
    pub other_server: String,
    pub open: String,
}

impl Default for ReturnPage {
    fn default() -> Self {
        Self::of(&SHEPRD)
    }
}

impl Default for PageText {
    fn default() -> Self {
        Self::of(SHEPRD.name)
    }
}

impl PageText {
    /// The words in English, for the app `name`.
    pub fn of(name: &str) -> Self {
        Self {
            lang: "en".into(),
            signed_in: "Signed in".into(),
            signed_in_detail: format!("You can close this tab and return to {name}."),
            declined: "Sign-in declined".into(),
            declined_detail: format!("Nothing was connected. To try again, sign in from {name}."),
            failed: "Sign-in did not finish".into(),
            // One sign-in can answer in two tabs, an error in one of them.
            failed_detail: format!(
                "If another tab signed you in, {name} uses that. Otherwise, try again from {name}."
            ),
            expired: "This sign-in is over".into(),
            expired_detail: format!("Start a new one from {name}."),
            no_token: format!("The server did not give {name} access."),
            other_server: "Another server answered this sign-in.".into(),
            open: format!("Open {name}"),
        }
    }
}

/// How the sign-in the browser returned from went.
#[derive(Debug)]
pub(super) enum Outcome {
    SignedIn,
    /// The person or the server said no. Holds the server's words, if any.
    Declined(Option<String>),
    Failed(String),
    Expired,
}

impl ReturnPage {
    /// The page for a sign-in of `owner`, with nothing said about the server.
    pub fn of(owner: &'static Owner) -> Self {
        Self {
            owner,
            server: String::new(),
            link: None,
            text: PageText::of(owner.name),
        }
    }

    /// Whether `link` opens the app.
    pub(crate) fn opens(&self, link: &str) -> bool {
        self.owner
            .scheme
            .and_then(|scheme| link.strip_prefix(scheme))
            .is_some_and(|rest| rest.starts_with("://"))
    }

    pub(super) fn render(&self, outcome: &Outcome) -> String {
        const DONE: &str = r#"<circle cx="12" cy="12" r="9.5"/><path d="m8 12.5 2.7 2.7L16 9.5"/>"#;
        const STOP: &str =
            r#"<circle cx="12" cy="12" r="9.5"/><path d="m8.6 8.6 6.8 6.8M15.4 8.6l-6.8 6.8"/>"#;
        const ALERT: &str =
            r#"<circle cx="12" cy="12" r="9.5"/><path d="M12 7.5v5.2M12 16.4v.1"/>"#;
        let text = &self.text;
        let (class, icon, title, detail, reason) = match outcome {
            Outcome::SignedIn => ("good", DONE, &text.signed_in, &text.signed_in_detail, None),
            Outcome::Declined(reason) => (
                "bad",
                STOP,
                &text.declined,
                &text.declined_detail,
                reason.as_ref(),
            ),
            Outcome::Failed(reason) => (
                "bad",
                ALERT,
                &text.failed,
                &text.failed_detail,
                Some(reason),
            ),
            Outcome::Expired => ("rest", ALERT, &text.expired, &text.expired_detail, None),
        };
        let expired = matches!(outcome, Outcome::Expired);
        let title = escape(title);
        let logo = self.owner.logo.unwrap_or_default();
        let app = escape(self.owner.name);
        let mut body = format!(
            "{logo}<h1><svg viewBox=\"0 0 24 24\" aria-hidden=\"true\">{icon}</svg>{title}</h1>"
        );
        let mut line = |class: &str, text: &str| {
            let text = escape(&plain(text));
            if !text.is_empty() {
                let _ = write!(body, "<p{class}>{text}</p>");
            }
        };
        // Any page can cause an expired return, so it learns nothing.
        if !expired {
            line(" class=\"server\"", &self.server);
        }
        line("", detail);
        line(" class=\"reason\"", reason.map_or("", String::as_str));
        if let Some(link) = self
            .link
            .as_deref()
            .filter(|link| !expired && self.opens(link))
        {
            let _ = write!(
                body,
                "<a href=\"{}\" data-auto>{}</a>",
                escape(link),
                escape(&text.open)
            );
        }
        format!(
            "<!doctype html><html lang=\"{}\"><head><meta charset=\"utf-8\">\
             <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
             <title>{title} · {app}</title><link rel=\"icon\" href=\"data:,\">\
             <style>{STYLE}</style></head><body><main class=\"{class}\">{body}</main>\
             <script>{SCRIPT}</script></body></html>",
            escape(&text.lang)
        )
    }

    /// Answers the browser and closes the connection.
    pub(super) fn send(&self, stream: &mut TcpStream, outcome: &Outcome) {
        let body = self.render(outcome);
        let hash = |text: &str| STANDARD.encode(Sha256::digest(text.as_bytes()));
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
             Content-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\
             Referrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\n\
             Content-Security-Policy: default-src 'none'; style-src 'sha256-{}'; \
             script-src 'sha256-{}'; img-src data:; base-uri 'none'; form-action 'none'; \
             frame-ancestors 'none'\r\n\r\n{body}",
            body.len(),
            hash(STYLE),
            hash(SCRIPT),
        );
        if stream.write_all(reply.as_bytes()).is_err() || stream.shutdown(Shutdown::Write).is_err()
        {
            return;
        }
        // Closing with headers still unread resets the connection, and the
        // browser can then lose the page.
        let deadline = Instant::now() + Duration::from_millis(500);
        let mut rest = [0; 4096];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero()
                || stream.set_read_timeout(Some(left)).is_err()
                || !matches!(stream.read(&mut rest), Ok(1..))
            {
                return;
            }
        }
    }
}

/// Someone else's words, safe to show on one line.
pub(super) fn plain(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(240)
        .collect()
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            c => escaped.push(c),
        }
    }
    escaped
}
