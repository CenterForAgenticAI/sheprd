//! Web sessions read from this machine's browsers, for providers whose usage
//! is only behind a signed-in dashboard. Only providers the config asks for
//! reach this, and only on this machine: remote hosts have no browser here.
//!
//! Chromium browsers encrypt cookie values with a key kept in the OS keyring
//! ("Chrome Safe Storage" and the like). On macOS (`v10`), the first read asks
//! the user for Keychain access and keeps the key for the life of the worker.
//! On Linux, `v10` cookies use Chromium's fixed fallback password (`"peanuts"`)
//! while `v11` cookies use the password stored in the freedesktop Secret
//! Service (GNOME Keyring, KWallet, KeePassXC), queried lazily only when a
//! matching `v11` cookie is present and never popping unlock dialogs on locked
//! collections. Safari's store needs Full Disk Access; without it Safari is
//! skipped quietly. Other apps' Keychain items the user refused are kept here
//! too, so a denied prompt is not shown again on every refresh; pressing Allow
//! in the panel again forgets them so the OS keyring can be tried once more.

#[cfg(target_os = "linux")]
pub(super) mod secret_service;

use super::model::Provider;
use secrecy::SecretString;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};
use zeroize::Zeroizing;

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(super) const CHROME_SECRET_SCHEMA: &str = "chrome_libsecret_os_crypt_password_v2";
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const CHROME_DUMMY_SCHEMA: &str = "_chrome_dummy_schema_for_unlocking";
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(super) const LINUX_PBKDF2_ROUNDS: u32 = 1;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const MACOS_PBKDF2_ROUNDS: u32 = 1003;
#[cfg_attr(target_os = "macos", allow(dead_code))]
const LINUX_V10_PASSWORD: &[u8] = b"peanuts";

/// How long a missing/timed-out browser keyring lookup is cached before
/// retrying, so providers within one refresh share the miss while later
/// refreshes pick up a newly started Secret Service or browser sign-in.
#[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
pub(super) const MISSING_KEY_RETRY: Duration = Duration::from_secs(60);

/// Result of querying the OS keyring for one browser's cookie key.
#[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
#[derive(Clone)]
pub(super) enum KeyLookup {
    Found(Zeroizing<[u8; 16]>),
    /// No keyring service was available, lookup timed out, or this browser had
    /// no stored password at the recorded instant; retried after
    /// [`MISSING_KEY_RETRY`] or on manual refresh.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Missing(Instant),
    /// The keyring prompt was denied or the collection/item is locked.
    Refused,
}

#[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
impl KeyLookup {
    fn key(&self) -> Option<Zeroizing<[u8; 16]>> {
        match self {
            Self::Found(key) => Some(key.clone()),
            Self::Missing(_) | Self::Refused => None,
        }
    }

    fn is_found(&self) -> bool {
        matches!(self, Self::Found(_))
    }

    fn is_missing(&self) -> bool {
        matches!(self, Self::Missing(_))
    }

    fn is_refused(&self) -> bool {
        matches!(self, Self::Refused)
    }

    fn is_expired(&self, now: Instant) -> bool {
        match self {
            Self::Missing(at) => now.saturating_duration_since(*at) >= MISSING_KEY_RETRY,
            Self::Found(_) | Self::Refused => false,
        }
    }
}

/// Chromium AES-128-CBC cookie encryption prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CookieVersion {
    V10,
    V11,
}

/// Keys available to decrypt Chromium AES-128-CBC cookie values.
#[derive(Clone, Default)]
pub(super) struct Keys {
    pub(super) v10: Option<Zeroizing<[u8; 16]>>,
    pub(super) v11: Option<Zeroizing<[u8; 16]>>,
}

impl Keys {
    fn for_version(version: CookieVersion, key: Zeroizing<[u8; 16]>) -> Self {
        match version {
            CookieVersion::V10 => Self {
                v10: Some(key),
                v11: None,
            },
            CookieVersion::V11 => Self {
                v10: None,
                v11: Some(key),
            },
        }
    }
}

#[derive(Default)]
pub(super) struct CookieJar {
    /// Each browser's keyring-backed cookie key once queried (macOS `v10`,
    /// Linux `v11`).
    keys: HashMap<&'static str, KeyLookup>,
    /// Cached Linux `v10` fallback key (`"peanuts"`, 1 PBKDF2 round).
    #[cfg(not(target_os = "macos"))]
    linux_v10_key: Option<Zeroizing<[u8; 16]>>,
    /// Keychain items another app owns that could not be read on this
    /// machine, usually because the user denied the prompt.
    refused: HashSet<(Provider, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Cookie {
    pub domain: String,
    pub name: String,
    pub value: String,
}

impl CookieJar {
    pub(super) fn refused(&self, provider: Provider, item: &str) -> bool {
        self.refused.contains(&(provider, item.to_owned()))
    }

    pub(super) fn refuse(&mut self, provider: Provider, item: String) {
        self.refused.insert((provider, item));
    }

    /// Whether some browser's cookie key could not be read because the OS
    /// keyring denied access or was locked.
    pub(super) fn key_refused(&self) -> bool {
        self.keys.values().any(KeyLookup::is_refused)
    }

    /// Forgets what `provider` was refused, and which browser keys could not
    /// be read, so the next read asks the OS keyring again.
    pub(super) fn forgive(&mut self, provider: Provider) {
        self.refused.retain(|(refused, _)| *refused != provider);
        self.keys.retain(|_, key| key.is_found());
    }

    /// Forgets cached missing/timed-out browser key lookups on manual refresh
    /// while keeping found keys and remembered refusals intact.
    pub(super) fn forget_missing(&mut self) {
        self.keys.retain(|_, key| !key.is_missing());
    }

    #[cfg(test)]
    pub(super) fn record_key(&mut self, browser: &'static str, lookup: KeyLookup) {
        self.keys.insert(browser, lookup);
    }

    #[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
    pub(super) fn resolve_cached(
        &mut self,
        browser: &'static str,
        now: Instant,
        lookup: impl FnOnce() -> KeyLookup,
    ) -> Option<Zeroizing<[u8; 16]>> {
        if let Some(entry) = self.keys.get(browser)
            && !entry.is_expired(now)
        {
            return entry.key();
        }
        let outcome = lookup();
        let key = outcome.key();
        self.keys.insert(browser, outcome);
        key
    }

    /// `name=value; …` for cookies of `domains` (and their subdomains) from the
    /// first browser that has them all, or any of them when `names` is empty.
    pub fn header(&mut self, domains: &[&str], names: &[&str]) -> Option<SecretString> {
        let browsers = chromium_browsers();
        let mut found = None;
        for browser in &browsers {
            for store in browser.stores() {
                let Some(cookies) = self.chromium(browser, &store, domains) else {
                    continue;
                };
                if let Some(header) = complete(&cookies, names) {
                    found = Some(header);
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        found.or_else(|| complete(&safari(domains)?, names))
    }

    fn chromium(
        &mut self,
        browser: &Browser,
        store: &Path,
        domains: &[&str],
    ) -> Option<Vec<Cookie>> {
        chromium_cookies(store, domains, |version| self.key_for(browser, version))
    }

    fn key_for(
        &mut self,
        browser: &Browser,
        version: CookieVersion,
    ) -> Option<Zeroizing<[u8; 16]>> {
        #[cfg(target_os = "macos")]
        {
            match version {
                CookieVersion::V10 => {
                    self.resolve_cached(browser.spec.name, Instant::now(), || browser.macos_key())
                }
                CookieVersion::V11 => None,
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            match version {
                CookieVersion::V10 => Some(
                    self.linux_v10_key
                        .get_or_insert_with(|| derive(LINUX_V10_PASSWORD, LINUX_PBKDF2_ROUNDS))
                        .clone(),
                ),
                CookieVersion::V11 => {
                    #[cfg(target_os = "linux")]
                    {
                        self.resolve_cached(browser.spec.name, Instant::now(), || {
                            secret_service::lookup(&browser.spec)
                        })
                    }
                    #[cfg(not(target_os = "linux"))]
                    {
                        let _ = browser;
                        None
                    }
                }
            }
        }
    }
}

/// The header when every wanted name is present; any cookies when none are named.
fn complete(cookies: &[Cookie], names: &[&str]) -> Option<SecretString> {
    let chosen: Vec<&Cookie> = if names.is_empty() {
        cookies.iter().collect()
    } else {
        let chosen: Vec<_> = names
            .iter()
            .filter_map(|name| cookies.iter().find(|cookie| cookie.name == *name))
            .collect();
        if chosen.len() != names.len() {
            return None;
        }
        chosen
    };
    if chosen.is_empty() {
        return None;
    }
    let mut header = Zeroizing::new(String::new());
    for (index, cookie) in chosen.iter().enumerate() {
        if index > 0 {
            header.push_str("; ");
        }
        header.push_str(&cookie.name);
        header.push('=');
        header.push_str(&cookie.value);
    }
    Some(SecretString::from(std::mem::take(&mut *header)))
}

pub(super) fn matches_domain(host: &str, domain: &str) -> bool {
    let host = host.trim_start_matches('.');
    let domain = domain.trim_start_matches('.');
    host == domain || host.ends_with(&format!(".{domain}"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BrowserSpec {
    #[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
    pub name: &'static str,
    pub directory: &'static str,
    /// Keychain service name on macOS and Secret Service item label on Linux.
    #[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
    pub keychain: &'static str,
    /// Linux Secret Service `application` attribute used by Chromium `os_crypt`.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub application: &'static str,
}

#[cfg(target_os = "macos")]
pub(super) const CHROMIUM_BROWSERS: &[BrowserSpec] = &[
    BrowserSpec {
        name: "Chrome",
        directory: "Google/Chrome",
        keychain: "Chrome Safe Storage",
        application: "chrome",
    },
    BrowserSpec {
        name: "Brave",
        directory: "BraveSoftware/Brave-Browser",
        keychain: "Brave Safe Storage",
        application: "brave",
    },
    BrowserSpec {
        name: "Edge",
        directory: "Microsoft Edge",
        keychain: "Microsoft Edge Safe Storage",
        application: "microsoft-edge",
    },
    BrowserSpec {
        name: "Arc",
        directory: "Arc/User Data",
        keychain: "Arc Safe Storage",
        application: "arc",
    },
    BrowserSpec {
        name: "Chromium",
        directory: "Chromium",
        keychain: "Chromium Safe Storage",
        application: "chromium",
    },
];

#[cfg(not(target_os = "macos"))]
pub(super) const CHROMIUM_BROWSERS: &[BrowserSpec] = &[
    BrowserSpec {
        name: "Chrome",
        directory: "google-chrome",
        keychain: "Chrome Safe Storage",
        application: "chrome",
    },
    BrowserSpec {
        name: "Brave",
        directory: "BraveSoftware/Brave-Browser",
        keychain: "Brave Safe Storage",
        application: "brave",
    },
    BrowserSpec {
        name: "Edge",
        directory: "microsoft-edge",
        keychain: "Microsoft Edge Safe Storage",
        application: "microsoft-edge",
    },
    BrowserSpec {
        name: "Arc",
        directory: "arc",
        keychain: "Arc Safe Storage",
        application: "arc",
    },
    BrowserSpec {
        name: "Chromium",
        directory: "chromium",
        keychain: "Chromium Safe Storage",
        application: "chromium",
    },
];

/// Secret Service search attributes for a Chromium-based browser on Linux.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(super) fn secret_service_attributes(spec: &BrowserSpec) -> [(&'static str, &'static str); 1] {
    [("application", spec.application)]
}

/// Public metadata for a candidate Secret Service item, inspected before
/// reading its secret.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Clone, Copy, Debug)]
pub(super) struct SecretItemMeta<'a> {
    pub label: &'a str,
    pub schema: Option<&'a str>,
}

/// Orders candidate Secret Service items matching `application` from best to
/// fallback while excluding Chromium's dummy unlock-check entry.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(super) fn rank_secret_service_items(
    spec: &BrowserSpec,
    items: &[SecretItemMeta<'_>],
) -> Vec<usize> {
    let mut ranked: Vec<(u8, usize)> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| {
            item.schema != Some(CHROME_DUMMY_SCHEMA)
                && !item.label.ends_with(" Safe Storage Control")
        })
        .map(|(index, item)| {
            let schema_matches = item.schema == Some(CHROME_SECRET_SCHEMA);
            let label_matches = item.label == spec.keychain;
            let priority = match (schema_matches, label_matches) {
                (true, true) => 0,
                (true, false) => 1,
                (false, true) => 2,
                (false, false) => 3,
            };
            (priority, index)
        })
        .collect();
    ranked.sort_by_key(|(priority, _)| *priority);
    ranked.into_iter().map(|(_, index)| index).collect()
}

struct Browser {
    #[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
    spec: BrowserSpec,
    root: PathBuf,
}

fn chromium_browsers() -> Vec<Browser> {
    let Some(home) = sheprd_client::local_path::home_dir() else {
        return Vec::new();
    };
    #[cfg(target_os = "macos")]
    let base = home.join("Library/Application Support");
    #[cfg(not(target_os = "macos"))]
    let base = home.join(".config");
    CHROMIUM_BROWSERS
        .iter()
        .copied()
        .map(|spec| Browser {
            root: base.join(spec.directory),
            spec,
        })
        .filter(|browser| browser.root.is_dir())
        .collect()
}

impl Browser {
    /// Every profile's cookie database, the default profile first.
    fn stores(&self) -> Vec<PathBuf> {
        let mut profiles: Vec<PathBuf> = std::fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name == "Default" || name.starts_with("Profile "))
            })
            .collect();
        profiles.sort_by_key(|path| !path.ends_with("Default"));
        profiles
            .into_iter()
            .flat_map(|profile| [profile.join("Network/Cookies"), profile.join("Cookies")])
            .filter(|path| path.is_file())
            .collect()
    }

    #[cfg(target_os = "macos")]
    fn macos_key(&self) -> KeyLookup {
        let mut command = sheprd_client::new_command("/usr/bin/security");
        command.args(["find-generic-password", "-w", "-s", self.spec.keychain]);
        let Ok((success, password)) = super::probe::output(
            &mut command,
            Duration::from_secs(60),
            "read the browser's cookie key",
        ) else {
            return KeyLookup::Refused;
        };
        if !success {
            return KeyLookup::Refused;
        }
        let Ok(password) = std::str::from_utf8(&password) else {
            return KeyLookup::Refused;
        };
        let password = Zeroizing::new(password.trim_end().to_owned());
        KeyLookup::Found(derive(password.as_bytes(), MACOS_PBKDF2_ROUNDS))
    }
}

pub(super) fn derive(password: &[u8], rounds: u32) -> Zeroizing<[u8; 16]> {
    let mut key = Zeroizing::new([0u8; 16]);
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(password, b"saltysalt", rounds, key.as_mut());
    key
}

/// Chrome counts microseconds from 1601.
const CHROME_EPOCH_OFFSET: u64 = 11_644_473_600;

pub(super) fn chromium_cookies(
    store: &Path,
    domains: &[&str],
    mut key_for: impl FnMut(CookieVersion) -> Option<Zeroizing<[u8; 16]>>,
) -> Option<Vec<Cookie>> {
    // Immutable: the browser holds the database open and locked.
    let uri = format!("file:{}?immutable=1", store.display());
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI;
    let connection = rusqlite::Connection::open_with_flags(uri, flags).ok()?;
    let version: i64 = connection
        .query_row("SELECT value FROM meta WHERE key = 'version'", [], |row| {
            row.get::<_, String>(0)
        })
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut statement = connection
        .prepare("SELECT host_key, name, value, encrypted_value, expires_utc FROM cookies")
        .ok()?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Vec<u8>>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })
        .ok()?;
    let mut cookies = Vec::new();
    for (host, name, value, encrypted, expires) in rows.flatten() {
        if !domains.iter().any(|domain| matches_domain(&host, domain)) {
            continue;
        }
        // 0 is a session cookie; anything else is microseconds since 1601.
        let expires = u64::try_from(expires).unwrap_or(0) / 1_000_000;
        if expires != 0 && expires.saturating_sub(CHROME_EPOCH_OFFSET) < now {
            continue;
        }
        let value = if value.is_empty() {
            let Some(cookie_version) = encrypted_version(&encrypted) else {
                continue;
            };
            let Some(key) = key_for(cookie_version) else {
                continue;
            };
            let keys = Keys::for_version(cookie_version, key);
            match decrypt(&encrypted, &keys, version >= 24) {
                Some(value) => value,
                None => continue,
            }
        } else {
            value
        };
        cookies.push(Cookie {
            domain: host,
            name,
            value,
        });
    }
    Some(cookies)
}

fn encrypted_version(encrypted: &[u8]) -> Option<CookieVersion> {
    if encrypted.starts_with(b"v10") {
        Some(CookieVersion::V10)
    } else if encrypted.starts_with(b"v11") {
        Some(CookieVersion::V11)
    } else {
        None
    }
}

/// `v10` and `v11` values are AES-128-CBC with a blank (16-space) IV. Since
/// database version 24 the plaintext starts with a 32-byte SHA-256 of the
/// host, which is dropped.
pub(super) fn decrypt(encrypted: &[u8], keys: &Keys, hashed_host: bool) -> Option<String> {
    use aes::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
    let (prefix, body) = encrypted.split_at_checked(3)?;
    let key = match prefix {
        b"v10" => keys.v10.as_deref()?,
        b"v11" => keys.v11.as_deref()?,
        _ => return None,
    };
    let mut buffer = Zeroizing::new(body.to_vec());
    let plain = cbc::Decryptor::<aes::Aes128>::new(key.into(), &[b' '; 16].into())
        .decrypt_padded::<Pkcs7>(&mut buffer)
        .ok()?;
    let plain = if hashed_host && plain.len() >= 32 {
        &plain[32..]
    } else {
        plain
    };
    std::str::from_utf8(plain).ok().map(str::to_owned)
}

fn safari(domains: &[&str]) -> Option<Vec<Cookie>> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let home = sheprd_client::local_path::home_dir()?;
    [
        "Library/Containers/com.apple.Safari/Data/Library/Cookies/Cookies.binarycookies",
        "Library/Cookies/Cookies.binarycookies",
    ]
    .into_iter()
    .find_map(|path| {
        let bytes = std::fs::read(home.join(path)).ok()?;
        let now = SystemTime::now();
        Some(
            binary_cookies(&bytes)?
                .into_iter()
                .filter(|(cookie, expires)| {
                    expires.is_none_or(|at| at > now)
                        && domains
                            .iter()
                            .any(|domain| matches_domain(&cookie.domain, domain))
                })
                .map(|(cookie, _)| cookie)
                .collect(),
        )
    })
}

/// Seconds from 1970 to 2001, Safari's epoch.
const MAC_EPOCH_OFFSET: f64 = 978_307_200.;

/// Safari's `Cookies.binarycookies`: big-endian pages, little-endian records.
pub(super) fn binary_cookies(bytes: &[u8]) -> Option<Vec<(Cookie, Option<SystemTime>)>> {
    let be = |at: usize| -> Option<u32> {
        Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
    };
    if bytes.get(..4)? != b"cook" {
        return None;
    }
    let pages = be(4)? as usize;
    let mut offset = 8 + pages.checked_mul(4)?;
    let mut cookies = Vec::new();
    for index in 0..pages.min(4096) {
        let size = be(8 + index * 4)? as usize;
        let page = bytes.get(offset..offset.checked_add(size)?)?;
        offset += size;
        let le = |at: usize| -> Option<u32> {
            Some(u32::from_le_bytes(page.get(at..at + 4)?.try_into().ok()?))
        };
        let count = le(4)? as usize;
        for record in 0..count.min(65_536) {
            let start = le(8 + record * 4)? as usize;
            let cookie = page.get(start..)?;
            let field = |at: usize| -> Option<u32> {
                Some(u32::from_le_bytes(cookie.get(at..at + 4)?.try_into().ok()?))
            };
            let text = |at: usize| -> Option<String> {
                let from = field(at)? as usize;
                let rest = cookie.get(from..)?;
                let end = rest.iter().position(|b| *b == 0)?;
                String::from_utf8(rest[..end].to_vec()).ok()
            };
            let expires = cookie
                .get(40..48)
                .and_then(|raw| raw.try_into().ok())
                .map(f64::from_le_bytes)
                .filter(|seconds| seconds.is_finite() && *seconds > 0.)
                .and_then(|seconds| {
                    SystemTime::UNIX_EPOCH
                        .checked_add(Duration::from_secs_f64(seconds + MAC_EPOCH_OFFSET))
                });
            let (Some(domain), Some(name), Some(value)) = (text(16), text(20), text(28)) else {
                continue;
            };
            cookies.push((
                Cookie {
                    domain,
                    name,
                    value,
                },
                expires,
            ));
        }
    }
    Some(cookies)
}
