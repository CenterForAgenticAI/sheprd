//! Where this computer's webhooks are reached: remote control's hooks
//! address (`https://HOOKS.HOST.ZONE/h/`), which a token completes.

use sheprd_remote_control::{
    control::{
        self, Request, Response, WebShareState,
        fleet::{
            hook_labels::{Computer, Computers},
            sync::{Answer, Ask},
        },
    },
    hooks::{PATH_PREFIX, url_host},
};

/// Why there is no address to give GitHub.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unready {
    #[error("remote control is not running; start Sheprd or `sheprd remote start`")]
    NotRunning,
    #[error("webhooks are off; set `webhooks = true` under [remote] in Sheprd's config")]
    Off,
    #[error("webhooks are not ready yet: {0}")]
    Waiting(String),
}

/// The address once remote control has its certificate.
pub fn base() -> Result<String, Unready> {
    let dir = sheprd_client::local_path::state_dir().ok_or(Unready::NotRunning)?;
    let address = control::address(&dir.join("remote"));
    match control::request(&address, &Request::HooksAddress) {
        Ok(Response::HooksAddress { state }) => ready(state.as_ref()),
        Err(control::Error::Connect(_)) => Err(Unready::NotRunning),
        // One from before that request, still running after an update.
        _ => match control::request(&address, &Request::Status) {
            Ok(Response::Status(status)) => ready(status.hooks.as_deref()),
            _ => Err(Unready::NotRunning),
        },
    }
}

/// The address in `state`, when deliveries can reach it.
pub fn ready(state: Option<&WebShareState>) -> Result<String, Unready> {
    match state {
        None => Err(Unready::Off),
        Some(WebShareState::Ready { url, .. }) => Ok(url.clone()),
        Some(WebShareState::Waiting) => Err(Unready::Waiting("waiting for a relay".into())),
        Some(WebShareState::NoZone { relay }) => Err(Unready::Waiting(format!(
            "relay {relay} offers no web shares"
        ))),
        Some(WebShareState::Issuing { .. }) => {
            Err(Unready::Waiting("getting its certificate".into()))
        }
        Some(WebShareState::Failed { error, .. }) => Err(Unready::Waiting(error.clone())),
    }
}

/// Which computers take webhooks where, as remote control knows it.
#[derive(Debug, Default)]
pub struct Known {
    /// This computer's address, while deliveries can reach it.
    pub base: Option<String>,
    /// This computer's names and the fleet's; `None` when remote control
    /// did not say, as one that is off or from before it could.
    pub computers: Option<Computers>,
}

/// Asks remote control for this computer's address and the fleet's.
pub fn known() -> Known {
    let computers = sheprd_client::local_path::state_dir().and_then(|dir| {
        let address = control::address(&dir.join("remote"));
        match control::request(&address, &Request::Fleet(Box::new(Ask::Hooks))) {
            Ok(Response::Fleet(answer)) => match *answer {
                Answer::Hooks(computers) => Some(computers),
                _ => None,
            },
            _ => None,
        }
    });
    Known {
        base: base().ok(),
        computers,
    }
}

/// Whose a webhook's URL is.
#[derive(Debug, PartialEq, Eq)]
pub enum Owner<'a> {
    ThisComputer,
    Fleet(&'a Computer),
    /// A Sheprd computer's, but none this fleet knows, or several that say
    /// it is theirs.
    Unknown(Vec<&'a Computer>),
    /// Not Sheprd's.
    Other,
}

impl Known {
    pub fn owner(&self, url: &str) -> Owner<'_> {
        let Some(host) = url_host(url) else {
            return Owner::Other;
        };
        let here = self.base.as_deref().is_some_and(|base| {
            base.strip_prefix("https://")
                .and_then(|rest| rest.strip_suffix(PATH_PREFIX))
                .is_some_and(|mine| mine.eq_ignore_ascii_case(&host))
        });
        let Some(computers) = &self.computers else {
            return if here {
                Owner::ThisComputer
            } else {
                Owner::Unknown(Vec::new())
            };
        };
        // Its own first: no other computer's word counts against that.
        if here || computers.own.contains(&host) {
            return Owner::ThisComputer;
        }
        let claims = computers
            .others
            .iter()
            .filter(|computer| {
                computer
                    .hosts
                    .as_ref()
                    .is_some_and(|hosts| hosts.contains(&host))
            })
            .collect::<Vec<_>>();
        match claims.as_slice() {
            [one] => Owner::Fleet(one),
            _ => Owner::Unknown(claims),
        }
    }

    /// The fleet's computers that have not said where they take webhooks:
    /// an unknown webhook may be theirs.
    pub fn silent(&self) -> Vec<&str> {
        self.computers
            .iter()
            .flat_map(|computers| &computers.others)
            .filter(|computer| computer.hosts.is_none())
            .map(|computer| computer.name.as_str())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_ready_certificate_gives_an_address() {
        let url = "https://abc.host.zone.test/h/".to_owned();
        let ready_state = WebShareState::Ready {
            url: url.clone(),
            expires: 0,
            warning: None,
        };
        assert_eq!(ready(Some(&ready_state)), Ok(url));
        assert_eq!(ready(None), Err(Unready::Off));
        assert!(matches!(
            ready(Some(&WebShareState::Issuing { url: "u".into() })),
            Err(Unready::Waiting(_))
        ));
    }

    fn computer(name: &str, hosts: Option<&[&str]>) -> Computer {
        Computer {
            id: name.into(),
            name: name.into(),
            hosts: hosts.map(|hosts| hosts.iter().map(ToString::to_string).collect()),
            connected: false,
            offline_since_ms: None,
        }
    }

    #[test]
    fn a_url_is_this_computers_a_members_unknown_or_not_sheprds() {
        let host = |label: &str| format!("{label}.aaaabbbbccccdddd.zone.test");
        let url = |label: &str| format!("https://{}/h/{}", host(label), "t".repeat(43));
        let (mine, before, studio, both, gone) = (
            "aaaaaaaaaa",
            "bbbbbbbbbb",
            "cccccccccc",
            "dddddddddd",
            "eeeeeeeeee",
        );
        let known = Known {
            base: Some(format!("https://{}/h/", host(mine))),
            computers: Some(Computers {
                own: vec![host(before)],
                others: vec![
                    // Claiming this computer's changes nothing.
                    computer("studio", Some(&[&host(studio), &host(both), &host(mine)])),
                    computer("laptop", Some(&[&host(both)])),
                    computer("older", None),
                ],
            }),
        };
        assert_eq!(known.owner(&url(mine)), Owner::ThisComputer);
        assert_eq!(known.owner(&url(before)), Owner::ThisComputer);
        assert!(matches!(known.owner(&url(studio)), Owner::Fleet(one) if one.name == "studio"));
        assert!(matches!(known.owner(&url(both)), Owner::Unknown(claims) if claims.len() == 2));
        assert_eq!(known.owner(&url(gone)), Owner::Unknown(Vec::new()));
        assert_eq!(known.owner("https://ci.example.com/hook"), Owner::Other);
        assert_eq!(known.silent(), ["older"]);
        // With remote control off, its own shape still tells Sheprd's.
        assert_eq!(
            Known::default().owner(&url(mine)),
            Owner::Unknown(Vec::new())
        );
    }
}
