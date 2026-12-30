//! The local stdio launcher selects the only checkout the session can export.
use crate::{
    Error, Result,
    backend::validate_share,
    mcp::{BrokerMcpHandler, BrokerTransport, picture, tools},
};
use serde_json::{Map, Value, json};
use sheprd_machine_broker_client::protocol::{
    ClaimTarget, ErrorCode, LeaseInfo, LeasePolicy, MAX_LEASE_TTL_SECONDS, NetworkPolicy,
    ProjectShare, Reply, Request,
};
use sheprd_machine_protocol::{Exec, Request as AgentRequest};
use sheprd_mcp::ToolResult;
use std::time::{Duration, Instant};

const MOUNT_TIMEOUT_SECONDS: u64 = 15;
pub(super) const MIN_SANDBOX_TTL: u64 = MOUNT_TIMEOUT_SECONDS + 1;
const MOUNT: &str = "/mnt/project";

pub(super) struct Grant {
    // Keep the original inode allocated for the entire stdio session.
    _directory: std::fs::File,
    share: ProjectShare,
}

#[cfg(unix)]
impl Grant {
    fn new(directory: std::fs::File, root: std::path::PathBuf, writable: bool) -> Result<Self> {
        use std::os::unix::fs::MetadataExt;
        let metadata = directory.metadata()?;
        let share = ProjectShare {
            root,
            device: metadata.dev(),
            inode: metadata.ino(),
            writable,
        };
        validate_share(&share)?;
        Ok(Self {
            _directory: directory,
            share,
        })
    }
}

impl<T: BrokerTransport> BrokerMcpHandler<T> {
    /// Called only at local stdio startup, never for HTTP sessions.
    pub fn share_current_project(&mut self, writable: bool) -> Result<()> {
        if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            return Err(Error::Unsupported(
                "project sharing requires Apple silicon".into(),
            ));
        }
        #[cfg(unix)]
        {
            self.project = Some(Grant::new(
                std::fs::File::open(".")?,
                std::env::current_dir()?.canonicalize()?,
                writable,
            )?);
        }
        #[cfg(not(unix))]
        let _ = writable;
        Ok(())
    }

    pub(super) fn tool_sandbox(
        &mut self,
        args: &Map<String, Value>,
        client: Option<&str>,
    ) -> Result<ToolResult, String> {
        let (request, share) = self.sandbox_request(args, client)?;
        let Reply::Claimed { lease } = self.call_broker(request)? else {
            return Err("expected sandbox lease".into());
        };
        self.accept_sandbox(&lease)?;
        let name = &lease.machine;
        let writable = share.writable;
        let start = Request::StartProject {
            lease_id: lease.lease_id.clone(),
            project: share,
        };
        if let Err(error) = self.prepare_project(name, start, writable) {
            let reason = setup_failure(&error);
            self.release_offline_claim(name)
                .map_err(|cleanup| format!("{reason}. Release of {name} failed: {cleanup}"))?;
            return Err(format!("Sandbox {name}: {reason}"));
        }
        Ok(sandbox_ready(&lease, writable))
    }

    fn sandbox_request(
        &self,
        args: &Map<String, Value>,
        client: Option<&str>,
    ) -> Result<(Request, ProjectShare), String> {
        let grant = self.project.as_ref().ok_or("no local project authorized")?;
        if args
            .keys()
            .any(|key| !matches!(key.as_str(), "image" | "writable" | "ttl_seconds"))
        {
            return Err("vm_sandbox accepts only image, writable and ttl_seconds".into());
        }
        let image = tools::req_str(args, "image", tools::MAX_NAME_LEN)?.to_owned();
        let ttl_seconds =
            tools::opt_u64(args, "ttl_seconds", MIN_SANDBOX_TTL, MAX_LEASE_TTL_SECONDS)?
                .unwrap_or(self.default_ttl_seconds);
        if ttl_seconds < MIN_SANDBOX_TTL {
            return Err(format!(
                "Project setup requires a lease of at least {MIN_SANDBOX_TTL} seconds"
            ));
        }
        let writable = tools::opt_bool(args, "writable")?.unwrap_or(false);
        if writable && !grant.share.writable {
            return Err("host writes require --allow-project-writes at stdio startup".into());
        }
        let share = ProjectShare {
            writable,
            ..grant.share.clone()
        };
        validate_share(&share).map_err(|e| e.to_string())?;
        self.check_cancelled().map_err(|e| e.to_string())?;
        let request = Request::Claim {
            owner: self.effective_owner(client),
            target: ClaimTarget::Image {
                image,
                name_prefix: Some("sandbox".into()),
            },
            policy: LeasePolicy {
                network: NetworkPolicy::Offline,
                ..LeasePolicy::disposable(ttl_seconds)
            },
        };
        Ok((request, share))
    }

    fn accept_sandbox(&mut self, lease: &LeaseInfo) -> Result<(), String> {
        self.record_claim(lease, &NetworkPolicy::Offline)?;
        let ttl_seconds = lease.expires_in_seconds;
        if ttl_seconds < MIN_SANDBOX_TTL {
            self.release_offline_claim(&lease.machine)
                .map_err(|e| e.to_string())?;
            return Err(format!(
                "Broker limited the lease to {ttl_seconds}s. Project setup needs at least {MIN_SANDBOX_TTL}s."
            ));
        }
        Ok(())
    }

    pub(super) fn cancelled(&self) -> bool {
        self.cancellation
            .as_ref()
            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed))
    }

    fn check_cancelled(&self) -> Result<()> {
        if self.cancelled() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "sandbox setup cancelled",
            )
            .into());
        }
        Ok(())
    }

    pub(super) fn release_offline_claim(&mut self, name: &str) -> Result<()> {
        // A takeover may have parked or replaced our lease.
        let Some(lease_id) = self.leases.get(name).cloned() else {
            return Ok(());
        };
        match self.machine_request(name, Request::Release { lease_id }) {
            Ok(Reply::Released { .. }) => {
                self.leases.remove(name);
                self.scales.remove(name);
                Ok(())
            }
            Err(error) if error.is_lease_lost() => Ok(()),
            Err(error) => Err(error.into()),
            Ok(_) => Err(Error::Internal("expected sandbox release".into())),
        }
    }

    fn wait_for_agent(&mut self, name: &str) -> Result<()> {
        // Probe with a harmless command. Never replay a mount after a lost response.
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            self.check_cancelled()?;
            match self.guest_request(
                name,
                AgentRequest::Exec {
                    argv: vec!["/bin/true".into()],
                    cwd: None,
                    timeout_ms: 5000,
                },
            ) {
                Ok(payload) => {
                    return check_exec(payload, "guest readiness");
                }
                Err(Error::Client(e))
                    if matches!(
                        e.broker_code(),
                        Some(ErrorCode::AgentUnreachable | ErrorCode::AgentRefused)
                    ) && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(750));
                }
                Err(e) if e.to_wire().0 == ErrorCode::Paused => return Err(e),
                Err(e) if Instant::now() >= deadline => {
                    return Err(Error::AgentUnreachable {
                        machine: name.to_owned(),
                        reason: format!(
                            "timed out waiting for Sheprd Agent during offline boot ({e})"
                        ),
                    });
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn prepare_project(&mut self, name: &str, start: Request, writable: bool) -> Result<()> {
        self.check_cancelled()?;
        let Reply::Machine { machine } = self.machine_request(name, start)? else {
            return Err(Error::Internal("expected started machine".into()));
        };
        if machine.name != name || machine.network != NetworkPolicy::Offline || !machine.disposable
        {
            return Err(Error::Unauthorized(
                "expected an offline disposable machine".into(),
            ));
        }
        self.wait_for_agent(name)?;
        self.check_cancelled()?;
        let mode = if writable { "rw" } else { "ro" };
        let script = format!(
            "set -eu
sudo -n mkdir -p {MOUNT}
sudo -n mount -t virtiofs -o {mode},nosuid,nodev sheprd-project {MOUNT}
cd {MOUNT}
test -r .
test -x .
test -e .git"
        );
        let payload = self.guest_request(
            name,
            AgentRequest::Exec {
                argv: vec!["/bin/sh".into(), "-c".into(), script],
                cwd: None,
                timeout_ms: MOUNT_TIMEOUT_SECONDS * 1000,
            },
        )?;
        check_exec(
            payload,
            "project mount (needs virtiofs and passwordless sudo)",
        )
    }
}

fn sandbox_ready(lease: &LeaseInfo, writable: bool) -> ToolResult {
    let name = &lease.machine;
    let ttl_seconds = lease.expires_in_seconds;
    let access = if writable {
        "host writes enabled"
    } else {
        "read-only"
    };
    ToolResult::structured(
        format!(
            "Offline sandbox '{name}' ready at {MOUNT} ({access}, {ttl_seconds}s lease). Use vm_exec with this cwd, then vm_release."
        ),
        picture::json_object(
            json!({"machine":name, "cwd":MOUNT, "writable":writable, "network":"offline", "disposable":true,"ttl_seconds":ttl_seconds}),
        ),
    )
}

fn setup_failure(error: &Error) -> String {
    if error.to_wire().0 == ErrorCode::Paused {
        return "A person took over during setup. Call vm_sandbox again for a fresh clone.".into();
    }
    error.to_string()
}

fn check_exec(payload: Value, step: &str) -> Result<()> {
    let exec: Exec = sheprd_machine_protocol::parse_value(payload)?;
    if exec.timed_out || exec.status != Some(0) {
        return Err(Error::AgentRefused {
            message: format!("{step} failed, exit {:?}", exec.status),
        });
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests;
