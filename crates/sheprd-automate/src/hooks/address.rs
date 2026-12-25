//! Where this computer's webhooks are reached: remote control's hooks
//! address (`https://HOOKS.HOST.ZONE/h/`), which a token completes.

use sheprd_remote_control::control::{self, Request, Response, WebShareState};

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
    match control::request(&address, &Request::Status) {
        Ok(Response::Status(status)) => ready(status.hooks.as_deref()),
        _ => Err(Unready::NotRunning),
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

/// Whether `url` is one of this computer's hooks, given its address.
pub fn ours(url: &str, base: &str) -> bool {
    url.strip_prefix(base)
        .is_some_and(sheprd_remote_control::hooks::valid_token)
}

/// Whether `url` looks like a Sheprd hook of any computer: `https`, with a
/// `/h/TOKEN` path. Another fleet computer's, or one reinstalled since.
pub fn sheprd_shaped(url: &str) -> bool {
    url.strip_prefix("https://")
        .and_then(|rest| rest.split_once("/h/"))
        .is_some_and(|(host, token)| {
            !host.is_empty()
                && !host.contains('/')
                && sheprd_remote_control::hooks::valid_token(token)
        })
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

    #[test]
    fn urls_are_ours_or_sheprd_shaped_or_neither() {
        let base = "https://abc.host.zone.test/h/";
        let token = "t".repeat(43);
        assert!(ours(&format!("{base}{token}"), base));
        assert!(!ours(&format!("{base}short"), base));
        assert!(!ours(&format!("https://other.zone.test/h/{token}"), base));
        assert!(sheprd_shaped(&format!("https://other.zone.test/h/{token}")));
        assert!(!sheprd_shaped(&format!("http://other.zone.test/h/{token}")));
        assert!(!sheprd_shaped("https://ci.example.com/hook"));
    }
}
