//! The desktop keyring for callers that run with nobody there: it never
//! makes or unlocks a collection, and never runs the prompt a call answers
//! with, whenever the keyring locks. `oo7` runs that prompt itself when it
//! saves or removes, so those two ask the service directly.

use super::{attributes, credential_bytes, read_error, unavailable, write_error};
use crate::Error as Keyring;
use futures_lite::future::block_on;
use oo7::{
    dbus::{Collection, Error as DBus, Service, ServiceError},
    zbus::{
        self, Proxy,
        zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
    },
};
use secrecy::{ExposeSecret, SecretString};
use std::{collections::HashMap, time::Duration};

const BUS: &str = "org.freedesktop.secrets";
const LOCKED: &str = "org.freedesktop.Secret.Error.IsLocked";
/// The path that stands for no object: here, no prompt to run.
const NONE: &str = "/";

/// Why the keyring did not do as asked, without asking anyone.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Keyring(#[from] Keyring),
    #[error("The desktop keyring is locked or not running.")]
    Locked,
}

type Result<T> = std::result::Result<T, Error>;

/// The default collection when it is unlocked.
async fn open() -> std::result::Result<Option<Collection>, DBus> {
    let service = Service::new().await?;
    let Some(collection) = service.with_alias(Service::DEFAULT_COLLECTION).await? else {
        return Ok(None);
    };
    Ok((!collection.is_locked().await?).then_some(collection))
}

/// `Locked` for a keyring that is locked or not there, and `other`
/// for the rest.
fn error(error: DBus, other: fn(oo7::Error) -> Keyring) -> Error {
    let locked = match &error {
        DBus::Service(ServiceError::IsLocked(_)) => true,
        DBus::ZBus(zbus::Error::MethodError(name, ..)) => name.as_str() == LOCKED,
        _ => false,
    };
    let error = oo7::Error::DBus(error);
    if locked || unavailable(&error) {
        return Error::Locked;
    }
    Error::Keyring(other(error))
}

pub(crate) fn unlocked() -> bool {
    matches!(block_on(open()), Ok(Some(_)))
}

pub(crate) fn read(service: &str, account: &str) -> Result<Option<SecretString>> {
    let found = block_on(async {
        let Some(collection) = open().await? else {
            return Ok(None);
        };
        let items = collection
            .search_items(&attributes(service, account))
            .await?;
        match items.first() {
            // Refused, not prompted for, once locked.
            Some(item) => Ok(Some(Some(item.secret().await?))),
            None => Ok(Some(None)),
        }
    });
    match found.map_err(|found| error(found, read_error))? {
        None => Err(Error::Locked),
        Some(None) => Ok(None),
        // `Secret` wipes itself on drop; the copy is wiped too.
        Some(Some(secret)) => Ok(Some(credential_bytes(secret.to_vec())?)),
    }
}

/// Saves `token`, or removes the entry when it is `None`.
pub(crate) fn save(
    service: &str,
    label: &str,
    token: Option<&SecretString>,
    account: &str,
) -> Result<()> {
    let attributes = HashMap::from(attributes(service, account));
    match block_on(change(label, token, &attributes)) {
        Ok(true) => Ok(()),
        Ok(false) => Err(Error::Locked),
        Err(found) => Err(error(DBus::ZBus(found), write_error)),
    }
}

/// Whether it was done, rather than left waiting for a prompt.
async fn change(
    label: &str,
    token: Option<&SecretString>,
    attributes: &HashMap<&str, &str>,
) -> zbus::Result<bool> {
    let bus = zbus::connection::Builder::session()?
        .method_timeout(Duration::from_secs(30))
        .build()
        .await?;
    let service = Proxy::new(
        &bus,
        BUS,
        "/org/freedesktop/secrets",
        "org.freedesktop.Secret.Service",
    )
    .await?;
    let path: OwnedObjectPath = service
        .call("ReadAlias", &(Service::DEFAULT_COLLECTION,))
        .await?;
    if path.as_str() == NONE {
        return Ok(false);
    }
    let interface = "org.freedesktop.Secret.Collection";
    let collection = Proxy::new(&bus, BUS, path, interface).await?;
    if collection.get_property::<bool>("Locked").await? {
        return Ok(false);
    }
    let Some(token) = token else {
        let items: Vec<OwnedObjectPath> = collection.call("SearchItems", &(attributes,)).await?;
        for path in items {
            let item = Proxy::new(&bus, BUS, path, "org.freedesktop.Secret.Item").await?;
            let prompt: OwnedObjectPath = item.call("Delete", &()).await?;
            if prompt.as_str() != NONE {
                return Ok(false);
            }
        }
        return Ok(true);
    };
    // Unencrypted within this user's own bus: whoever can watch that can ask
    // the unlocked keyring for the secret itself.
    let (_, session): (OwnedValue, OwnedObjectPath) = service
        .call("OpenSession", &("plain", Value::from("")))
        .await?;
    let properties = HashMap::from([
        ("org.freedesktop.Secret.Item.Label", Value::from(label)),
        (
            "org.freedesktop.Secret.Item.Attributes",
            Value::from(attributes.clone()),
        ),
    ]);
    let secret: (&ObjectPath<'_>, &[u8], &[u8], &str) = (
        &session,
        &[],
        token.expose_secret().as_bytes(),
        "text/plain",
    );
    let (_, prompt): (OwnedObjectPath, OwnedObjectPath) = collection
        .call("CreateItem", &(properties, secret, true))
        .await?;
    Ok(prompt.as_str() == NONE)
}
