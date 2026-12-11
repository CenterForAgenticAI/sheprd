//! How the app reaches a device, as the host map groups it.

use sheprd_client::ConnectTarget;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Route {
    /// This computer's own daemon.
    This,
    /// Another session or socket on this computer.
    Local,
    /// SSH straight to the host.
    Ssh,
    /// SSH through Sheprd's relays.
    Relay,
    /// A WSL distribution on this computer.
    Wsl,
    /// A machine a cloud provider runs.
    #[cfg(feature = "cloud")]
    Cloud,
}

impl Route {
    /// The route of the device at `index` in the window's list, reached
    /// through `target`.
    pub(crate) fn of(index: usize, target: &ConnectTarget) -> Self {
        match target {
            // The window's own device stays this computer when the user
            // picks one of its named sessions.
            ConnectTarget::Local | ConnectTarget::Session { .. } if index == 0 => Self::This,
            ConnectTarget::Local | ConnectTarget::Session { .. } | ConnectTarget::Socket(_) => {
                Self::Local
            }
            ConnectTarget::Ssh { target, .. }
                if sheprd_client::relay_host::is_relay_target(target) =>
            {
                Self::Relay
            }
            // A demo host passes for another machine, as in the sidebar.
            ConnectTarget::Ssh { .. } | ConnectTarget::Demo { .. } => Self::Ssh,
            #[cfg(feature = "cloud")]
            ConnectTarget::Cloud { .. } => Self::Cloud,
            ConnectTarget::Wsl { .. } => Self::Wsl,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Route;
    use sheprd_client::ConnectTarget;

    #[test]
    fn this_computer_stays_itself_in_a_named_session() {
        let session = ConnectTarget::Session {
            name: "work".into(),
            development: false,
        };
        assert_eq!(Route::of(0, &ConnectTarget::Local), Route::This);
        assert_eq!(Route::of(0, &session), Route::This);
        assert_eq!(Route::of(1, &session), Route::Local);
        assert_eq!(
            Route::of(0, &ConnectTarget::Socket("/tmp/s".into())),
            Route::Local
        );
        let relay = ConnectTarget::Ssh {
            target: "me@r-0123456789abcdef.sheprd.invalid".into(),
            session: "default".into(),
        };
        assert_eq!(Route::of(2, &relay), Route::Relay);
    }
}
