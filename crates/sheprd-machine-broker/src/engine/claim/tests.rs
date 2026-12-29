use crate::{BrokerEngine, Error, HostBackend};
use sheprd_machine_broker_client::protocol::{
    ClaimTarget, LeasePolicy, NetworkPolicy, Owner, OwnerKind, Request,
};

#[test]
fn offline_refuses_named_machines_and_persistent_clones_before_lookup() -> crate::Result<()> {
    let engine = BrokerEngine::new(HostBackend::new());
    for (target, disposable) in [
        (
            ClaimTarget::Machine {
                name: "test".into(),
            },
            true,
        ),
        (
            ClaimTarget::Image {
                image: "test".into(),
                name_prefix: None,
            },
            false,
        ),
    ] {
        let result = engine.handle(Request::Claim {
            target,
            owner: Owner::new("test", "Test", OwnerKind::Agent)?,
            policy: LeasePolicy {
                network: NetworkPolicy::Offline,
                disposable,
                ..LeasePolicy::default()
            },
        });
        assert!(matches!(result, Err(Error::Unsupported(_))));
    }
    Ok(())
}
