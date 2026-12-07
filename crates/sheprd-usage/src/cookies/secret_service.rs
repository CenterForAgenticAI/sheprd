//! Linux freedesktop Secret Service (`org.freedesktop.secrets`) lookup for
//! Chromium's `v11` cookie encryption passwords ("Chrome Safe Storage" and the
//! like). Uses `oo7::dbus::Service` directly with read-only collection lookups
//! and explicit `is_locked` checks so it never creates a collection or pops an
//! unexpected unlock dialog, and bounds the D-Bus round trips with a timeout.

use super::{
    BrowserSpec, KeyLookup, LINUX_PBKDF2_ROUNDS, SecretItemMeta, derive, rank_secret_service_items,
    secret_service_attributes,
};
use futures_lite::future::block_on;
use oo7::{
    dbus::{Collection, Error as DBusError, Service, ServiceError},
    zbus,
};
use std::{collections::HashSet, sync::mpsc, thread, time::Duration};

/// Upper bound on querying Secret Service for one browser's cookie password,
/// so a wedged D-Bus daemon cannot stall the usage worker.
const SECRET_SERVICE_TIMEOUT: Duration = Duration::from_secs(5);

/// Looks up `spec`'s cookie encryption password in the desktop Secret Service
/// and derives its 16-byte `v11` AES key.
pub(super) fn lookup(spec: &BrowserSpec) -> KeyLookup {
    let spec = *spec;
    let (sender, receiver) = mpsc::sync_channel(1);
    let spawned = thread::Builder::new()
        .name("herdr-usage-keyring".into())
        .spawn(move || {
            let outcome = block_on(query(&spec));
            let _ = sender.send(outcome);
        });
    if let Err(error) = spawned {
        tracing::debug!(
            category = "usage",
            browser = spec.name,
            %error,
            "Could not start Secret Service lookup thread"
        );
        return KeyLookup::Missing;
    }
    match receiver.recv_timeout(SECRET_SERVICE_TIMEOUT) {
        Ok(outcome) => outcome,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            tracing::warn!(
                category = "usage",
                browser = spec.name,
                "Timed out reading Linux Secret Service cookie key"
            );
            KeyLookup::Missing
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => KeyLookup::Missing,
    }
}

/// Whether `error` means no Secret Service or default bus is running.
pub(crate) fn unavailable(error: &DBusError) -> bool {
    // D-Bus error names are protocol identifiers, not display text.
    const MISSING: [&str; 2] = [
        "org.freedesktop.DBus.Error.ServiceUnknown",
        "org.freedesktop.DBus.Error.NameHasNoOwner",
    ];
    let error = match error {
        DBusError::NotFound(_) => return true,
        DBusError::ZBus(error) | DBusError::Service(ServiceError::ZBus(error)) => error,
        _ => return false,
    };
    match error {
        zbus::Error::Address(_) | zbus::Error::Connection(..) | zbus::Error::InputOutput(_) => true,
        zbus::Error::FDO(error) => matches!(
            **error,
            zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_)
        ),
        zbus::Error::MethodError(name, ..) => MISSING.contains(&name.as_str()),
        _ => false,
    }
}

/// Whether `error` means the keyring or item is locked or access was denied.
pub(crate) fn locked_or_denied(error: &DBusError) -> bool {
    match error {
        DBusError::Dismissed | DBusError::Service(ServiceError::IsLocked(_)) => true,
        DBusError::ZBus(zbus::Error::FDO(error))
        | DBusError::Service(ServiceError::ZBus(zbus::Error::FDO(error))) => {
            matches!(**error, zbus::fdo::Error::AccessDenied(_))
        }
        DBusError::ZBus(zbus::Error::MethodError(name, ..))
        | DBusError::Service(ServiceError::ZBus(zbus::Error::MethodError(name, ..))) => {
            name.as_str() == "org.freedesktop.DBus.Error.AccessDenied"
        }
        _ => false,
    }
}

async fn query(spec: &BrowserSpec) -> KeyLookup {
    let service = match Service::new().await {
        Ok(service) => service,
        Err(error) if locked_or_denied(&error) => return KeyLookup::Refused,
        Err(error) if unavailable(&error) => {
            tracing::debug!(
                category = "usage",
                browser = spec.name,
                ?error,
                "No Secret Service is available for browser cookies"
            );
            return KeyLookup::Missing;
        }
        Err(error) => {
            tracing::debug!(
                category = "usage",
                browser = spec.name,
                ?error,
                "Could not open Secret Service for browser cookies"
            );
            return KeyLookup::Missing;
        }
    };

    let collections = collect_collections(&service).await;
    let attributes = secret_service_attributes(spec);
    let mut saw_locked = false;

    for collection in collections {
        match collection.is_locked().await {
            Ok(true) => {
                saw_locked = true;
                continue;
            }
            Ok(false) => {}
            Err(error) => {
                saw_locked |= locked_or_denied(&error);
                continue;
            }
        }

        let items = match collection.search_items(&attributes).await {
            Ok(items) => items,
            Err(error) => {
                saw_locked |= locked_or_denied(&error);
                continue;
            }
        };
        if items.is_empty() {
            continue;
        }

        let mut metadata = Vec::with_capacity(items.len());
        for item in &items {
            let label = item.label().await.unwrap_or_default();
            let schema = item
                .attributes()
                .await
                .ok()
                .and_then(|attrs| attrs.get("xdg:schema").cloned());
            metadata.push((label, schema));
        }
        let borrowed: Vec<SecretItemMeta<'_>> = metadata
            .iter()
            .map(|(label, schema)| SecretItemMeta {
                label: label.as_str(),
                schema: schema.as_deref(),
            })
            .collect();

        for index in rank_secret_service_items(spec, &borrowed) {
            let Some(item) = items.get(index) else {
                continue;
            };
            match item.is_locked().await {
                Ok(true) => {
                    saw_locked = true;
                    continue;
                }
                Ok(false) => {}
                Err(error) => {
                    saw_locked |= locked_or_denied(&error);
                    continue;
                }
            }
            match item.secret().await {
                Ok(secret) => {
                    // `oo7::Secret` wipes itself on drop; derive directly from
                    // its bytes into `Zeroizing<[u8; 16]>` without copying.
                    let bytes = secret.as_bytes();
                    if !bytes.is_empty() {
                        return KeyLookup::Found(derive(bytes, LINUX_PBKDF2_ROUNDS));
                    }
                }
                Err(error) => {
                    saw_locked |= locked_or_denied(&error);
                }
            }
        }
    }

    if saw_locked {
        KeyLookup::Refused
    } else {
        KeyLookup::Missing
    }
}

/// Lists existing collections with the `default` alias first, without ever
/// creating a new collection.
async fn collect_collections(service: &Service) -> Vec<Collection> {
    let mut collections = Vec::new();
    let mut seen = HashSet::new();
    if let Ok(Some(default)) = service.with_alias(Service::DEFAULT_COLLECTION).await {
        seen.insert(default.path().to_string());
        collections.push(default);
    }
    if let Ok(all) = service.collections().await {
        for collection in all {
            if seen.insert(collection.path().to_string()) {
                collections.push(collection);
            }
        }
    }
    collections
}
