//! The VM endpoint uses one store. Only a foreground Mac helper may also
//! select saved keys, by ID and scope, for this particular sharing window.
#[cfg(any(target_os = "macos", test))]
use crate::Error;
use crate::{KeyScope, Result, TokenStore, TokenSummary};
use std::{collections::HashMap, sync::Arc, time::Instant};

pub(super) struct Credentials {
    primary: Arc<TokenStore>,
    /// The only keys this endpoint takes.
    scope: KeyScope,
    saved: Option<Saved>,
}

/// What a key to a shared Mac is for. Only control includes another: the
/// display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Access {
    /// The main display, as pictures.
    View,
    /// The windows of apps, one at a time, while the person works on.
    Apps,
    /// The main display, with pointer and keyboard.
    Control,
}

impl Access {
    #[cfg(any(target_os = "macos", test))]
    fn parse(scope: &str) -> Option<Self> {
        match scope {
            "view" => Some(Self::View),
            "apps" => Some(Self::Apps),
            "control" => Some(Self::Control),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Store {
    Temporary,
    Saved(Access),
}

struct Saved {
    view: TokenStore,
    apps: TokenStore,
    control: TokenStore,
    // No new credentials can silently join a running sharing window.
    approved: HashMap<String, Store>,
    temporary_until: Instant,
}

impl Saved {
    fn store(&self, access: Access) -> &TokenStore {
        match access {
            Access::View => &self.view,
            Access::Apps => &self.apps,
            Access::Control => &self.control,
        }
    }
}

impl Credentials {
    pub(super) fn single(primary: Arc<TokenStore>) -> Self {
        Self {
            primary,
            scope: KeyScope::Machines,
            saved: None,
        }
    }

    /// For the endpoint that only writes to the agent log.
    pub(super) fn log(primary: Arc<TokenStore>) -> Self {
        Self {
            scope: KeyScope::Log,
            ..Self::single(primary)
        }
    }

    pub(super) fn is_log(&self) -> bool {
        self.scope == KeyScope::Log
    }

    #[cfg(any(target_os = "macos", test))]
    pub(super) fn host(
        temp: &std::path::Path,
        args: &[String],
    ) -> Result<(Self, HashMap<String, Access>)> {
        let mut credentials = Self::single(Arc::new(TokenStore::new(temp)));
        let [flag, dir, grants @ ..] = args else {
            return Err(Error::InvalidRequest("missing host grants".into()));
        };
        if flag != "--saved" || !(1..=8).contains(&grants.len()) {
            return Err(Error::InvalidRequest("invalid host grants".into()));
        }
        let dir = std::path::Path::new(dir);
        let mut granted = HashMap::new();
        let mut approved = HashMap::new();
        for grant in grants {
            let Some((scope, id)) = grant.split_once(':') else {
                return Err(Error::InvalidRequest("missing host grant scope".into()));
            };
            if id.len() != 12 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(Error::InvalidRequest("invalid host grant ID".into()));
            }
            let temporary = scope.strip_prefix("temporary-");
            let Some(access) = Access::parse(temporary.unwrap_or(scope)) else {
                return Err(Error::InvalidRequest("unknown host grant scope".into()));
            };
            let store = if temporary.is_some() {
                Store::Temporary
            } else {
                Store::Saved(access)
            };
            if approved.insert(id.to_owned(), store).is_some() {
                return Err(Error::InvalidRequest("duplicate host grant".into()));
            }
            granted.insert(id.to_owned(), access);
        }
        credentials.saved = Some(Saved {
            view: TokenStore::new(dir.join("view.json")),
            apps: TokenStore::new(dir.join("apps.json")),
            control: TokenStore::new(dir.join("control.json")),
            approved,
            temporary_until: Instant::now() + std::time::Duration::from_secs(3600),
        });
        Ok((credentials, granted))
    }

    pub(super) fn verify(&self, raw: &str) -> Result<Option<TokenSummary>> {
        let Some(saved) = &self.saved else {
            let token = self.primary.verify(raw)?;
            return Ok(token.filter(|token| token.scope == self.scope));
        };
        if Instant::now() < saved.temporary_until
            && let Some(token) = self.primary.verify(raw)?
            && saved.approved.get(&token.id) == Some(&Store::Temporary)
        {
            return Ok(Some(token));
        }
        for access in [Access::View, Access::Apps, Access::Control] {
            if let Some(token) = saved.store(access).verify(raw)?
                && saved.approved.get(&token.id) == Some(&Store::Saved(access))
            {
                return Ok(Some(token));
            }
        }
        Ok(None)
    }

    pub(super) fn is_active(&self, id: &str) -> Result<bool> {
        if let Some(saved) = &self.saved {
            match saved.approved.get(id) {
                Some(Store::Saved(access)) => return saved.store(*access).is_active(id),
                Some(Store::Temporary) if Instant::now() < saved.temporary_until => {}
                _ => return Ok(false),
            }
        }
        self.primary.is_active(id)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use sheprd_machine_broker_client::protocol::OwnerKind;

    #[test]
    fn only_selected_saved_keys_survive_expiry_and_restart() {
        let dir = crate::test_dir::private_dir();
        let temp = dir.path().join("temporary.json");
        let control = TokenStore::new(dir.path().join("control.json"));
        let view = TokenStore::new(dir.path().join("view.json"));
        let (agent, key) = control.create("Moltis", OwnerKind::Agent).unwrap();
        let (viewer, view_key) = view.create("Observer", OwnerKind::Agent).unwrap();
        let (short, short_key) = TokenStore::new(&temp)
            .create("One hour", OwnerKind::Agent)
            .unwrap();
        let args = [
            "--saved".into(),
            dir.path().display().to_string(),
            format!("control:{}", agent.id),
            format!("view:{}", viewer.id),
            format!("temporary-view:{}", short.id),
        ];
        let mut duplicate = args.clone();
        duplicate[4] = format!("temporary-control:{}", viewer.id);
        assert!(Credentials::host(&temp, &duplicate).is_err());
        let (mut window, ids) = Credentials::host(&temp, &args).unwrap();
        assert_eq!(ids[&agent.id], Access::Control);
        assert_eq!(ids[&viewer.id], Access::View);
        assert_eq!(ids[&short.id], Access::View);
        assert!(window.verify(&short_key).unwrap().is_some());
        let (_, late) = control.create("Late", OwnerKind::Agent).unwrap();
        assert!(window.verify(&late).unwrap().is_none());
        window.saved.as_mut().unwrap().temporary_until = Instant::now();
        assert!(!window.is_active(&short.id).unwrap());
        assert!(window.verify(&short_key).unwrap().is_none());
        assert!(window.verify(&view_key).unwrap().is_some());
        assert!(window.verify(&key).unwrap().is_some());
        let (next, _) = Credentials::host(&dir.path().join("fresh.json"), &args).unwrap();
        assert!(next.verify(&key).unwrap().is_some());
        assert!(next.verify(&short_key).unwrap().is_none());
        let mut wrong = args.clone();
        wrong[3] = format!("control:{}", viewer.id);
        assert!(
            Credentials::host(&temp, &wrong)
                .unwrap()
                .0
                .verify(&view_key)
                .unwrap()
                .is_none()
        );
        control.revoke(&agent.id).unwrap();
        assert!(!next.is_active(&agent.id).unwrap());
        assert!(window.verify(&key).unwrap().is_none());
        assert!(next.verify(&key).unwrap().is_none());
    }

    #[test]
    fn a_saved_app_windows_key_opens_no_other_scope() {
        let dir = crate::test_dir::private_dir();
        let temp = dir.path().join("temporary.json");
        let apps = TokenStore::new(dir.path().join("apps.json"));
        let (reader, key) = apps.create("Reader", OwnerKind::Agent).unwrap();
        let window = |scope: &str| {
            let grant = format!("{scope}:{}", reader.id);
            let args = ["--saved".into(), dir.path().display().to_string(), grant];
            Credentials::host(&temp, &args)
        };
        let (own, ids) = window("apps").unwrap();
        assert_eq!(ids[&reader.id], Access::Apps);
        assert!(own.verify(&key).unwrap().is_some());
        for scope in ["view", "control", "temporary-apps"] {
            let (other, _) = window(scope).unwrap();
            assert!(other.verify(&key).unwrap().is_none(), "{scope}");
        }
        assert!(window("exec").is_err());
        apps.revoke(&reader.id).unwrap();
        assert!(!own.is_active(&reader.id).unwrap());
    }
}
