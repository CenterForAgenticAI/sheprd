//! Offline claims have their own tool name so a pre-offline MCP server
//! cannot silently ignore an argument and grant an ordinary NAT lease.
use crate::mcp::{BrokerMcpHandler, BrokerTransport, picture, tools};
use serde_json::{Map, Value, json};
use sheprd_machine_broker_client::protocol::{
    ClaimTarget, LeaseInfo, LeasePolicy, MAX_LEASE_TTL_SECONDS, MAX_WAIT_SECONDS,
    MIN_LEASE_TTL_SECONDS, NetworkPolicy, Reply, Request,
};
use sheprd_mcp::ToolResult;

impl<T: BrokerTransport> BrokerMcpHandler<T> {
    pub(super) fn record_claim(
        &mut self,
        lease: &LeaseInfo,
        network: &NetworkPolicy,
    ) -> Result<(), String> {
        if &lease.network == network && (*network != NetworkPolicy::Offline || lease.disposable) {
            self.leases
                .insert(lease.machine.clone(), lease.lease_id.clone());
            self.scales.remove(&lease.machine);
            if *network == NetworkPolicy::Offline && self.cancellation.is_some() {
                self.pending_offline_claim = Some(lease.machine.clone());
            }
            return Ok(());
        }
        self.call_broker(Request::Release {
            lease_id: lease.lease_id.clone(),
        })
        .map_err(|error| format!("unexpected network policy and release failed: {error}"))?;
        Err("broker did not confirm the requested network policy, lease released".into())
    }

    pub(super) fn tool_claim(
        &mut self,
        args: &Map<String, Value>,
        client_name: Option<&str>,
        network: NetworkPolicy,
    ) -> Result<ToolResult, String> {
        if args.contains_key("network") {
            return Err(
                "use vm_claim_offline for offline desktops, or vm_claim for standard leases".into(),
            );
        }
        if network == NetworkPolicy::Offline
            && args.keys().any(|key| {
                !matches!(
                    key.as_str(),
                    "image"
                        | "name_prefix"
                        | "project"
                        | "worktree"
                        | "ttl_seconds"
                        | "wait_seconds"
                )
            })
        {
            return Err("offline requires a disposable image clone".into());
        }
        let name = tools::opt_str(args, "name", tools::MAX_NAME_LEN)?
            .map(str::trim)
            .filter(|text| !text.is_empty());
        let image = tools::opt_str(args, "image", tools::MAX_NAME_LEN)?
            .map(str::trim)
            .filter(|text| !text.is_empty());
        let name_prefix = tools::opt_str(args, "name_prefix", tools::MAX_NAME_LEN)?
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);

        let target = match (name, image) {
            (Some(name), None) => ClaimTarget::Machine {
                name: name.to_owned(),
            },
            (None, Some(image)) => ClaimTarget::Image {
                image: image.to_owned(),
                name_prefix,
            },
            _ => return Err("specify exactly one of 'name' or 'image'".into()),
        };

        let ttl_seconds = tools::opt_u64(
            args,
            "ttl_seconds",
            MIN_LEASE_TTL_SECONDS,
            MAX_LEASE_TTL_SECONDS,
        )?
        .unwrap_or(self.default_ttl_seconds);
        let wait_seconds = tools::opt_u64(args, "wait_seconds", 0, MAX_WAIT_SECONDS)?.unwrap_or(0);
        let disposable = match &target {
            ClaimTarget::Machine { .. } => false,
            ClaimTarget::Image { .. } => tools::opt_bool(args, "disposable")?.unwrap_or(true),
        };
        let policy = LeasePolicy {
            handoff_notes: true,
            ttl_seconds,
            wait_seconds,
            disposable,
            network: network.clone(),
        };
        // The checkout or headers the session began with win; the agent's own
        // word fills in for clients that have neither, and its later forks.
        if let Some(context) = tools::opt_context(args)? {
            self.reported = Some(context);
        }
        let owner = self.effective_owner(client_name);

        let Reply::Claimed { lease } = self.call_broker(Request::Claim {
            target,
            owner,
            policy,
        })?
        else {
            return Err("unexpected broker reply".into());
        };
        self.record_claim(&lease, &network)?;
        let machine = lease.machine.clone();
        Ok(ToolResult::structured(
            format!(
                "Claimed VM '{machine}' (network={:?}, disposable={}, ttl={}s)",
                lease.network, lease.disposable, lease.expires_in_seconds
            ),
            picture::json_object(json!({
                "machine": machine,
                "network": lease.network,
                "disposable": lease.disposable,
                "source_image": lease.source_image,
                "expires_in_seconds": lease.expires_in_seconds,
            })),
        ))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        BrokerEngine, HostBackend,
        mcp::{BrokerMcpHandler, InProcessTransport},
    };
    use serde_json::json;
    use sheprd_machine_broker_client::protocol::{Owner, OwnerKind};
    use sheprd_mcp::{Call, Handler};
    use std::sync::Arc;

    #[test]
    fn offline_claim_is_a_distinct_tool_and_rejects_overrides() -> crate::Result<()> {
        let owner = Owner::new("test", "test", OwnerKind::Agent)?;
        let engine = Arc::new(BrokerEngine::new(HostBackend::new()));
        let mut handler =
            BrokerMcpHandler::new(InProcessTransport::new(engine), owner, false, None);
        let catalog = handler.tools();
        assert!(catalog.iter().any(|tool| tool.name == "vm_claim_offline"));
        for (name, args) in [
            ("vm_claim", json!({"image":"linux","network":"offline"})),
            ("vm_claim_offline", json!({"name":"dev"})),
            (
                "vm_claim_offline",
                json!({"image":"linux","disposable":false}),
            ),
            (
                "vm_claim_offline",
                json!({"image":"linux","network":"host_nat"}),
            ),
        ] {
            let call = Call {
                name: name.into(),
                arguments: args.as_object().cloned().unwrap_or_default(),
                client: None,
            };
            assert!(handler.call(call).is_ok_and(|result| result.is_error));
        }
        assert!(handler.leases.is_empty());
        Ok(())
    }
}
