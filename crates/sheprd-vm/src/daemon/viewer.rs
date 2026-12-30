//! Only the boot owner can mint a ticket. Redeeming it moves the VM
//! service's end of a socket into one XPC connection's screen subscription.
//! The broker holds its peer in the human lease. Neither end sends data.
use std::{
    io::{self, Read},
    os::unix::net::UnixStream,
};

pub(super) struct Grant {
    ticket: String,
    permit: Permit,
}

pub(super) struct Permit(UnixStream);

impl Grant {
    pub(super) fn new(ticket: String) -> io::Result<(Self, UnixStream)> {
        let (service, broker) = UnixStream::pair()?;
        service.set_nonblocking(true)?;
        Ok((
            Self {
                ticket,
                permit: Permit(service),
            },
            broker,
        ))
    }

    pub(super) fn redeem(slot: &mut Option<Self>, ticket: &str) -> Option<Permit> {
        let grant = slot.as_ref()?;
        if grant.ticket != ticket || !grant.permit.live() {
            return None;
        }
        slot.take().map(|grant| grant.permit)
    }
}

impl Permit {
    /// EOF, errors and unexpected data all revoke the screen. Never block
    /// the VM's main queue on the broker.
    pub(super) fn live(&self) -> bool {
        matches!((&self.0).read(&mut [0]), Err(e) if e.kind() == io::ErrorKind::WouldBlock)
    }
}

#[cfg(test)]
mod tests {
    use crate::daemon::viewer::Grant;

    #[test]
    fn offline_viewer_is_single_use_and_revoked_by_the_broker() -> std::io::Result<()> {
        let (grant, broker) = Grant::new("ticket".into())?;
        let mut slot = Some(grant);
        assert!(Grant::redeem(&mut slot, "unrelated").is_none());
        let viewer =
            Grant::redeem(&mut slot, "ticket").ok_or(std::io::ErrorKind::PermissionDenied)?;
        assert!(Grant::redeem(&mut slot, "ticket").is_none());
        assert!(viewer.live());
        drop(broker);
        assert!(!viewer.live());

        let (grant, broker) = Grant::new("unused".into())?;
        drop(broker);
        assert!(Grant::redeem(&mut Some(grant), "unused").is_none());
        Ok(())
    }
}
