use super::*;
use crate::cookies::{
    self, CHROME_SECRET_SCHEMA, CHROMIUM_BROWSERS, Cookie, CookieVersion, KeyLookup, Keys,
    LINUX_PBKDF2_ROUNDS, MISSING_KEY_RETRY, SecretItemMeta,
};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use zeroize::Zeroizing;

fn seal_aes_cbc(prefix: &[u8], key: &[u8; 16], plain: &[u8]) -> Vec<u8> {
    use aes::cipher::{BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};
    let mut sealed = prefix.to_vec();
    let mut buffer = plain.to_vec();
    buffer.resize(plain.len() + 16, 0);
    let length = cbc::Encryptor::<aes::Aes128>::new(key.into(), &[b' '; 16].into())
        .encrypt_padded::<Pkcs7>(&mut buffer, plain.len())
        .unwrap()
        .len();
    sealed.extend_from_slice(&buffer[..length]);
    sealed
}

fn with_host_hash(host: &str, value: &[u8]) -> Vec<u8> {
    let mut out = Sha256::digest(host.as_bytes()).to_vec();
    out.extend_from_slice(value);
    out
}

fn create_cookie_db(
    path: &std::path::Path,
    db_version: i64,
    rows: &[(&str, &str, &str, &[u8], i64)],
) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(
        "CREATE TABLE meta (key LONGVARCHAR NOT NULL UNIQUE PRIMARY KEY, value LONGVARCHAR);
         CREATE TABLE cookies (
             host_key TEXT NOT NULL,
             name TEXT NOT NULL,
             value TEXT NOT NULL,
             encrypted_value BLOB NOT NULL,
             expires_utc INTEGER NOT NULL
         );",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('version', ?1)",
        [db_version.to_string()],
    )
    .unwrap();
    for (host, name, value, encrypted, expires) in rows {
        conn.execute(
            "INSERT INTO cookies (host_key, name, value, encrypted_value, expires_utc)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![host, name, value, encrypted, expires],
        )
        .unwrap();
    }
}

#[test]
fn v10_and_v11_decrypt_with_and_without_db_v24_host_hash() {
    let v10_key = cookies::derive(b"peanuts", LINUX_PBKDF2_ROUNDS);
    let v11_key = cookies::derive(b"keyring-safe-storage-secret", LINUX_PBKDF2_ROUNDS);
    let both = Keys {
        v10: Some(v10_key.clone()),
        v11: Some(v11_key.clone()),
    };

    let v10_plain = seal_aes_cbc(b"v10", &v10_key, b"v10-session");
    let v10_v24 = seal_aes_cbc(b"v10", &v10_key, &with_host_hash(".claude.ai", b"v10-v24"));
    let v11_plain = seal_aes_cbc(b"v11", &v11_key, b"v11-session");
    let v11_v24 = seal_aes_cbc(b"v11", &v11_key, &with_host_hash(".claude.ai", b"v11-v24"));

    assert_eq!(
        cookies::decrypt(&v10_plain, &both, false).as_deref(),
        Some("v10-session")
    );
    assert_eq!(
        cookies::decrypt(&v10_v24, &both, true).as_deref(),
        Some("v10-v24")
    );
    assert_eq!(
        cookies::decrypt(&v11_plain, &both, false).as_deref(),
        Some("v11-session")
    );
    assert_eq!(
        cookies::decrypt(&v11_v24, &both, true).as_deref(),
        Some("v11-v24")
    );

    // Keys stay isolated by prefix: v10 cannot decrypt v11 and vice versa.
    let v10_only = Keys {
        v10: Some(v10_key.clone()),
        v11: None,
    };
    let v11_only = Keys {
        v10: None,
        v11: Some(v11_key.clone()),
    };
    assert_eq!(
        cookies::decrypt(&v10_plain, &v10_only, false).as_deref(),
        Some("v10-session")
    );
    assert_eq!(cookies::decrypt(&v11_plain, &v10_only, false), None);
    assert_eq!(
        cookies::decrypt(&v11_plain, &v11_only, false).as_deref(),
        Some("v11-session")
    );
    assert_eq!(cookies::decrypt(&v10_plain, &v11_only, false), None);

    // Wrong key, unknown version, truncated ciphertext, and non-UTF-8 fail cleanly.
    let wrong_v11 = Keys {
        v10: None,
        v11: Some(cookies::derive(b"wrong-password", LINUX_PBKDF2_ROUNDS)),
    };
    assert_eq!(cookies::decrypt(&v11_plain, &wrong_v11, false), None);
    assert_eq!(
        cookies::decrypt(&seal_aes_cbc(b"v12", &v11_key, b"x"), &both, false),
        None
    );
    assert_eq!(cookies::decrypt(&v11_plain[..10], &both, false), None);
    assert_eq!(cookies::decrypt(b"", &both, false), None);
    let invalid_utf8 = seal_aes_cbc(b"v11", &v11_key, &[0xff, 0xfe, 0xfd]);
    assert_eq!(cookies::decrypt(&invalid_utf8, &both, false), None);
}

#[test]
fn chromium_sqlite_store_decrypts_v10_and_v11_on_db_v24_and_legacy() {
    let dir = tempfile::tempdir().unwrap();
    let v10_key = cookies::derive(b"peanuts", LINUX_PBKDF2_ROUNDS);
    let v11_key = cookies::derive(b"gnome-keyring-chrome-secret", LINUX_PBKDF2_ROUNDS);
    // Far-future Chrome timestamp (microseconds since 1601) and a past one.
    let future: i64 = 19_000_000_000_000_000;
    let expired: i64 = 12_000_000_000_000_000;

    for (db_version, hashed) in [(24, true), (20, false)] {
        let path = dir.path().join(format!("Cookies-v{db_version}"));
        let encode = |prefix: &[u8], key: &[u8; 16], host: &str, value: &[u8]| {
            if hashed {
                seal_aes_cbc(prefix, key, &with_host_hash(host, value))
            } else {
                seal_aes_cbc(prefix, key, value)
            }
        };
        let v10_blob = encode(b"v10", &v10_key, ".example.com", b"from-v10");
        let v11_blob = encode(b"v11", &v11_key, "app.example.com", b"from-v11");
        let expired_blob = encode(b"v11", &v11_key, ".example.com", b"stale");
        let other_blob = encode(b"v11", &v11_key, ".other.org", b"unrelated");

        create_cookie_db(
            &path,
            db_version,
            &[
                (".example.com", "plain", "visible", &[], 0),
                (".example.com", "c_v10", "", &v10_blob, future),
                ("app.example.com", "c_v11", "", &v11_blob, 0),
                (".example.com", "expired", "", &expired_blob, expired),
                (".other.org", "other", "", &other_blob, future),
            ],
        );

        let cookies = cookies::chromium_cookies(&path, &["example.com"], |ver| match ver {
            CookieVersion::V10 => Some(v10_key.clone()),
            CookieVersion::V11 => Some(v11_key.clone()),
        })
        .unwrap();

        assert_eq!(
            cookies,
            vec![
                Cookie {
                    domain: ".example.com".into(),
                    name: "plain".into(),
                    value: "visible".into(),
                },
                Cookie {
                    domain: ".example.com".into(),
                    name: "c_v10".into(),
                    value: "from-v10".into(),
                },
                Cookie {
                    domain: "app.example.com".into(),
                    name: "c_v11".into(),
                    value: "from-v11".into(),
                },
            ],
            "db_version={db_version}"
        );
    }
}

#[test]
fn v10_cookies_still_work_without_v11_key_and_skip_keyring_when_unused() {
    let dir = tempfile::tempdir().unwrap();
    let v10_key = cookies::derive(b"peanuts", LINUX_PBKDF2_ROUNDS);
    let v11_key = cookies::derive(b"secret", LINUX_PBKDF2_ROUNDS);

    // Store with v10 on target domain and v11 only on an unrelated domain.
    let v10_only_path = dir.path().join("Cookies-v10-only");
    let v10_blob = seal_aes_cbc(b"v10", &v10_key, &with_host_hash(".target.dev", b"ok-v10"));
    let other_v11 = seal_aes_cbc(b"v11", &v11_key, &with_host_hash(".other.dev", b"skip"));
    create_cookie_db(
        &v10_only_path,
        24,
        &[
            (".target.dev", "sid", "", &v10_blob, 0),
            (".other.dev", "other", "", &other_v11, 0),
        ],
    );

    let mut v11_queries = 0usize;
    let cookies = cookies::chromium_cookies(&v10_only_path, &["target.dev"], |ver| match ver {
        CookieVersion::V10 => Some(v10_key.clone()),
        CookieVersion::V11 => {
            v11_queries += 1;
            None
        }
    })
    .unwrap();
    assert_eq!(v11_queries, 0, "unrelated v11 rows must not query keyring");
    assert_eq!(cookies.len(), 1);
    assert_eq!(cookies[0].value, "ok-v10");

    // Store with both v10 and v11 on the target domain when no v11 key exists.
    let mixed_path = dir.path().join("Cookies-mixed");
    let target_v11 = seal_aes_cbc(b"v11", &v11_key, &with_host_hash(".target.dev", b"locked"));
    create_cookie_db(
        &mixed_path,
        24,
        &[
            (".target.dev", "sid_v10", "", &v10_blob, 0),
            (".target.dev", "sid_v11", "", &target_v11, 0),
        ],
    );

    let cookies = cookies::chromium_cookies(&mixed_path, &["target.dev"], |ver| match ver {
        CookieVersion::V10 => Some(v10_key.clone()),
        CookieVersion::V11 => None,
    })
    .unwrap();
    assert_eq!(cookies.len(), 1);
    assert_eq!(cookies[0].name, "sid_v10");
    assert_eq!(cookies[0].value, "ok-v10");
}

#[test]
fn browser_application_attributes_and_labels_match_chromium_secret_service() {
    let expected = [
        ("Chrome", "chrome", "Chrome Safe Storage"),
        ("Brave", "brave", "Brave Safe Storage"),
        ("Edge", "microsoft-edge", "Microsoft Edge Safe Storage"),
        ("Arc", "arc", "Arc Safe Storage"),
        ("Chromium", "chromium", "Chromium Safe Storage"),
    ];

    let mut seen_names = HashSet::new();
    let mut seen_apps = HashSet::new();
    for spec in CHROMIUM_BROWSERS {
        assert!(
            seen_names.insert(spec.name),
            "duplicate browser {}",
            spec.name
        );
        assert!(
            seen_apps.insert(spec.application),
            "duplicate application {}",
            spec.application
        );
    }

    for (name, application, label) in expected {
        let spec = CHROMIUM_BROWSERS
            .iter()
            .find(|spec| spec.name == name)
            .unwrap_or_else(|| panic!("missing browser spec for {name}"));
        assert_eq!(spec.application, application);
        assert_eq!(spec.keychain, label);
        assert_eq!(
            cookies::secret_service_attributes(spec),
            [("application", application)]
        );
    }
}

#[test]
fn secret_service_item_ranking_prefers_os_crypt_schema_and_skips_dummy() {
    let chrome = CHROMIUM_BROWSERS
        .iter()
        .find(|spec| spec.name == "Chrome")
        .unwrap();

    let items = [
        SecretItemMeta {
            label: "Chrome Safe Storage Control",
            schema: Some("_chrome_dummy_schema_for_unlocking"),
        },
        SecretItemMeta {
            label: "Other Chrome Entry",
            schema: None,
        },
        SecretItemMeta {
            label: "Chrome Safe Storage",
            schema: None,
        },
        SecretItemMeta {
            label: "Renamed Storage",
            schema: Some(CHROME_SECRET_SCHEMA),
        },
        SecretItemMeta {
            label: "Chrome Safe Storage",
            schema: Some(CHROME_SECRET_SCHEMA),
        },
        SecretItemMeta {
            label: "Chrome Safe Storage Control",
            schema: None,
        },
    ];

    let ranked = cookies::rank_secret_service_items(chrome, &items);
    assert_eq!(ranked, vec![4, 3, 2, 1]);
}

#[test]
fn cookie_jar_refusal_distinguishes_missing_from_locked_and_respects_consent() {
    let mut jar = CookieJar::default();
    jar.record_key("Chrome", KeyLookup::Missing(Instant::now()));
    assert!(
        !jar.key_refused(),
        "an absent Secret Service or missing entry is not a refusal"
    );

    jar.record_key("Brave", KeyLookup::Found(Zeroizing::new([7u8; 16])));
    assert!(!jar.key_refused());

    jar.record_key("Chromium", KeyLookup::Refused);
    assert!(jar.key_refused());

    let claude = provider("claude");
    jar.forgive(claude);
    assert!(
        !jar.key_refused(),
        "forgive clears refused browser keys so a retry can query again"
    );

    // Quiet and Ask probes must never read browser cookies or touch the keyring.
    let mut exec = Exec::Local;
    let mut probe = Probe::new(&mut exec, claude, None, &mut jar, Consent::Quiet);
    assert!(probe.cookies(&["claude.ai"], &["sessionKey"]).is_none());
    assert!(matches!(probe.missing(), Error::NotSignedIn));

    let mut probe = Probe::new(
        &mut exec,
        claude,
        None,
        &mut jar,
        Consent::Ask { browsers: true },
    );
    assert!(probe.cookies(&["claude.ai"], &["sessionKey"]).is_none());
    assert!(matches!(probe.missing(), Error::KeychainAccess));
}

#[test]
fn missing_keys_retry_after_delay_and_on_manual_refresh() {
    let start = Instant::now();
    let mut jar = CookieJar::default();
    let mut lookups = 0usize;

    // First lookup misses; within MISSING_KEY_RETRY the miss stays cached.
    assert!(
        jar.resolve_cached("Chrome", start, || {
            lookups += 1;
            KeyLookup::Missing(start)
        })
        .is_none()
    );
    assert_eq!(lookups, 1);

    assert!(
        jar.resolve_cached("Chrome", start + Duration::from_secs(10), || {
            lookups += 1;
            KeyLookup::Found(Zeroizing::new([1u8; 16]))
        })
        .is_none()
    );
    assert_eq!(
        lookups, 1,
        "recent miss should stay cached within one round"
    );

    // Manual refresh forgets missing keys immediately while keeping Found/Refused.
    jar.record_key("Brave", KeyLookup::Found(Zeroizing::new([2u8; 16])));
    jar.record_key("Chromium", KeyLookup::Refused);
    jar.forget_missing();
    assert!(jar.key_refused(), "manual refresh must not drop refusals");
    assert_eq!(
        jar.resolve_cached("Brave", start + Duration::from_secs(15), || {
            panic!("found key must remain cached")
        })
        .as_deref(),
        Some(&[2u8; 16])
    );

    let after_manual = start + Duration::from_secs(15);
    assert!(
        jar.resolve_cached("Chrome", after_manual, || {
            lookups += 1;
            KeyLookup::Missing(after_manual)
        })
        .is_none()
    );
    assert_eq!(lookups, 2, "manual refresh must retry missing keys");

    // Once MISSING_KEY_RETRY elapses, automatic refresh retries and caches Found.
    let after_delay = after_manual + MISSING_KEY_RETRY;
    assert_eq!(
        jar.resolve_cached("Chrome", after_delay, || {
            lookups += 1;
            KeyLookup::Found(Zeroizing::new([9u8; 16]))
        })
        .as_deref(),
        Some(&[9u8; 16])
    );
    assert_eq!(lookups, 3);

    // Successful key stays cached indefinitely even well past MISSING_KEY_RETRY.
    assert_eq!(
        jar.resolve_cached("Chrome", after_delay + MISSING_KEY_RETRY * 10, || {
            panic!("found key must stay cached")
        })
        .as_deref(),
        Some(&[9u8; 16])
    );
}

#[cfg(target_os = "linux")]
#[test]
fn secret_service_timeout_drops_stalled_future() {
    use crate::cookies::secret_service::run_with_timeout;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    // Fast completion returns immediately without waiting for the deadline.
    let started = Instant::now();
    let fast = run_with_timeout(Duration::from_secs(5), async { 42u32 });
    assert_eq!(fast, Some(42));
    assert!(started.elapsed() < Duration::from_secs(1));

    // A stalled future is dropped when the deadline expires.
    struct DropFlag(Arc<AtomicBool>);
    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    let dropped = Arc::new(AtomicBool::new(false));
    let flag = DropFlag(Arc::clone(&dropped));
    let stalled = run_with_timeout(Duration::from_millis(50), async move {
        let _guard = flag;
        futures_lite::future::pending::<()>().await;
    });
    assert!(stalled.is_none());
    assert!(
        dropped.load(Ordering::Acquire),
        "timed-out Secret Service query future must be dropped immediately"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn linux_secret_service_error_classification() {
    use crate::cookies::secret_service::{locked_or_denied, unavailable};
    use oo7::{
        dbus::{Error as DBus, ServiceError},
        zbus,
    };

    let fdo = |error: zbus::fdo::Error| DBus::ZBus(zbus::Error::FDO(Box::new(error)));

    for error in [
        DBus::ZBus(zbus::Error::Address("unset".into())),
        DBus::ZBus(zbus::Error::Connection(
            std::sync::Arc::new(std::io::Error::from(std::io::ErrorKind::NotFound)),
            "unix:path=/nonexistent/bus".parse().unwrap(),
        )),
        DBus::ZBus(zbus::Error::InputOutput(std::sync::Arc::new(
            std::io::Error::from(std::io::ErrorKind::NotFound),
        ))),
        fdo(zbus::fdo::Error::ServiceUnknown("secrets".into())),
        fdo(zbus::fdo::Error::NameHasNoOwner("secrets".into())),
        DBus::Service(ServiceError::ZBus(zbus::Error::FDO(Box::new(
            zbus::fdo::Error::ServiceUnknown("secrets".into()),
        )))),
        DBus::NotFound("default".into()),
    ] {
        assert!(unavailable(&error), "expected unavailable: {error:?}");
        assert!(
            !locked_or_denied(&error),
            "unavailable error must not count as locked/denied: {error:?}"
        );
    }

    for error in [
        DBus::Dismissed,
        DBus::Service(ServiceError::IsLocked("login".into())),
        fdo(zbus::fdo::Error::AccessDenied("locked".into())),
        DBus::Service(ServiceError::ZBus(zbus::Error::FDO(Box::new(
            zbus::fdo::Error::AccessDenied("locked".into()),
        )))),
    ] {
        assert!(
            locked_or_denied(&error),
            "expected locked_or_denied: {error:?}"
        );
        assert!(
            !unavailable(&error),
            "locked/denied error must not count as unavailable: {error:?}"
        );
    }
}
