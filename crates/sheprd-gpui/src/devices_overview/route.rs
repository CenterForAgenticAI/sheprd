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
            ConnectTarget::Local if index == 0 => Self::This,
            ConnectTarget::Local | ConnectTarget::Session { .. } | ConnectTarget::Socket(_) => {
                Self::Local
            }
            ConnectTarget::Ssh { target, .. }
                if sheprd_client::relay_host::is_relay_target(target) =>
            {
                Self::Relay
            }
            ConnectTarget::Ssh { .. } => Self::Ssh,
            #[cfg(feature = "cloud")]
            ConnectTarget::Cloud { .. } => Self::Cloud,
            ConnectTarget::Wsl { .. } => Self::Wsl,
        }
    }
}
