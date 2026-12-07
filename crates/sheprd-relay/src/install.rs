//! Install links: an iOS or Android app a computer shares, installed over
//! the air through the relay, when its operator turns them on
//! (`--install-links`).
//!
//! iOS installs an app from a manifest and an `.ipa` it fetches itself,
//! over plain HTTPS from a server with a public certificate, without
//! signing in: the relay is that server. Android installs an `.apk` from
//! the browser (or from an unpaired phone) through the same relay routes.
//! The package stays on the computer, and the relay holds nothing; it
//! dials the computer for each fetch:
//!
//! - `GET /install/{route}/{secret}?b=BUNDLE&v=VERSION&t=TITLE[&p=android]`:
//!   a page with the Install button (an `itms-services` link for iOS, or
//!   the direct `app.apk` download for Android).
//! - `GET /install/{route}/{secret}/manifest.plist?b=…&v=…&t=…`: the
//!   iOS manifest, which the relay writes from the query; nothing in it
//!   comes from the computer.
//! - `GET /install/{route}/{secret}/app.ipa` and
//!   `GET /install/{route}/{secret}/app.apk`: the app. The relay derives a
//!   dial key from the secret ([`crate::route::install_dial_key`]) and
//!   dials `route` with it, as any device dials, so the computer is reached
//!   only while it names that key. The computer answers in the clear, not
//!   end to end: an 8-byte big-endian length, then that many bytes. The
//!   relay passes them on as the response.
//!
//! So unlike a session, an install link's app crosses the relay readable:
//! whoever holds the link, the relay included, can fetch it. Its secret is
//! the only key to it, as for any over-the-air install link.

use serde::Deserialize;

#[cfg(feature = "websocket-server")]
mod serve;
#[cfg(feature = "websocket-server")]
pub(crate) use serve::routes;

/// The largest app the relay passes on.
pub const MAX_PACKAGE: u64 = 2 * 1024 * 1024 * 1024;
/// The longest bundle id, version, and title a link may carry.
const MAX_BUNDLE: usize = 155;
const MAX_VERSION: usize = 32;
const MAX_TITLE: usize = 64;

/// Which mobile OS an install link targets. Absent `p` defaults to iOS so
/// links created before Android support stay unchanged.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    #[default]
    Ios,
    Android,
}

/// What the phone or browser needs to know of the app before it fetches it,
/// from the link's query: `b`, `v`, `t`, and optional `p`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct App {
    #[serde(rename = "b")]
    pub bundle: String,
    #[serde(rename = "v")]
    pub version: String,
    #[serde(rename = "t")]
    pub title: String,
    #[serde(rename = "p", default)]
    pub platform: Platform,
}

impl App {
    /// Whether each field is one the phone takes and the relay can write
    /// safely: a bundle/application id of letters, digits, dots, hyphens,
    /// and underscores; a version of those and `+`; a title without
    /// control characters.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let bundle = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_';
        let version = |c: char| bundle(c) || c == '+';
        (1..=MAX_BUNDLE).contains(&self.bundle.len())
            && self.bundle.chars().all(bundle)
            && (1..=MAX_VERSION).contains(&self.version.len())
            && self.version.chars().all(version)
            && !self.title.trim().is_empty()
            && self.title.chars().count() <= MAX_TITLE
            && !self.title.chars().any(char::is_control)
    }

    /// The query a link carries, percent-encoded.
    #[must_use]
    pub fn query(&self) -> String {
        let mut serializer = url::form_urlencoded::Serializer::new(String::new());
        serializer
            .append_pair("b", &self.bundle)
            .append_pair("v", &self.version)
            .append_pair("t", &self.title);
        if self.platform == Platform::Android {
            serializer.append_pair("p", "android");
        }
        serializer.finish()
    }
}

/// Escapes text for XML and HTML alike.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// The `itms-services` link that installs the app the manifest at `url`
/// names.
#[must_use]
pub fn itms_services(manifest: &str) -> String {
    let encoded: String = url::form_urlencoded::byte_serialize(manifest.as_bytes()).collect();
    format!("itms-services://?action=download-manifest&url={encoded}")
}

/// The manifest iOS reads: one app, fetched from this relay.
#[must_use]
pub fn manifest_text(app: &App, package: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>items</key>
  <array>
    <dict>
      <key>assets</key>
      <array>
        <dict>
          <key>kind</key><string>software-package</string>
          <key>url</key><string>{package}</string>
        </dict>
      </array>
      <key>metadata</key>
      <dict>
        <key>bundle-identifier</key><string>{bundle}</string>
        <key>bundle-version</key><string>{version}</string>
        <key>kind</key><string>software</string>
        <key>title</key><string>{title}</string>
      </dict>
    </dict>
  </array>
</dict>
</plist>
"#,
        package = escape(package),
        bundle = escape(&app.bundle),
        version = escape(&app.version),
        title = escape(&app.title),
    )
}
