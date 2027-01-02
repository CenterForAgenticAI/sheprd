//! Pure cross-platform view model for the macOS VM menu bar app.
//!
//! Turns broker snapshots into a status bar title, says which actions there
//! are, and writes the MCP client configuration people copy.

pub mod install;

use crate::{
    activity::BUTTON_OWNER,
    prefs::{Pref, Prefs},
};
use serde_json::json;
use sheprd_machine_broker::{TokenSummary, setup_prompt};
use sheprd_machine_broker_client::protocol::{
    AuditEntry, BrokerSettings, CapacityInfo, ImageInfo, InstallInfo, MachineInfo, MachineState,
    OwnerKind, SettingsChange,
};
use std::{collections::BTreeSet, path::Path};

/// Whether a machine can be suspended here. QEMU's cannot yet.
pub const CAN_SUSPEND: bool = cfg!(target_os = "macos");

/// What quitting does with machines it does not leave running, which the
/// settings keep as [`OnQuit::Suspend`] on every system.
pub const PUT_AWAY: &str = if CAN_SUSPEND { "Suspend" } else { "Shut down" };

/// This computer, in the middle of a sentence.
pub const THIS_COMPUTER: &str = if cfg!(target_os = "macos") {
    "this Mac"
} else {
    "this computer"
};
/// The same, where a label starts with it.
pub const THIS_COMPUTER_LABEL: &str = if cfg!(target_os = "macos") {
    "This Mac"
} else {
    "This computer"
};

/// Snapshot of broker, MCP, and token state rendered by the menu bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrokerSnapshot {
    pub connected: bool,
    pub embedded_broker: bool,
    /// Whether the machines run inside this app, so quitting shuts them down.
    pub machines_end_with_app: bool,
    pub socket_display: String,
    pub broker_bin_path: String,
    pub machines: Vec<MachineInfo>,
    pub images: Vec<ImageInfo>,
    pub capacity: Option<CapacityInfo>,
    /// The machine the broker is making, or the last one that failed.
    pub install: Option<InstallInfo>,
    pub audit: Vec<AuditEntry>,
    pub mcp_http_url: Option<String>,
    pub mcp_http_sessions: usize,
    pub active_tokens: usize,
    /// The access keys, those taken back included.
    pub tokens: Vec<TokenSummary>,
    /// Machine names currently held by this menu bar's own Human Take Over lease.
    pub human_leases: BTreeSet<String>,
    /// What the person decided for every client. `None` from a broker too old
    /// to keep any.
    pub settings: Option<BrokerSettings>,
    /// Why the broker could not read them; agents get the strictest rules.
    pub settings_problem: Option<String>,
    pub recording_problem: Option<String>,
    /// Whether the running broker is a service this app can restart.
    pub broker_service: bool,
    pub prefs: Prefs,
    /// Whether the app opens at login; `None` where it cannot.
    pub opens_at_login: Option<bool>,
    /// Transient feedback banner from the most recent user action.
    pub notice: Option<String>,
    /// Error message when broker connectivity or an action failed.
    pub last_error: Option<String>,
}

/// What to do with a new copy of an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloneMode {
    Keep,
    Temporary,
    /// Ready for a command to boot it. Holding a lease would lock out the CLI.
    Sandbox,
}

/// Something the person asks for, which the worker does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuAction {
    StartVm(String),
    StopVm {
        name: String,
        force: bool,
    },
    SuspendVm(String),
    TakeOverVm(String),
    ReleaseHumanLease(String),
    /// Ends the person's lease and returns the VM to the agent waiting for it.
    HandBackVm(String),
    /// Bind the reviewed text to the exact takeover that opened the sheet.
    ReturnReviewed {
        name: String,
        lease_id: sheprd_machine_broker_client::protocol::LeaseId,
        note: Option<sheprd_machine_broker_client::protocol::HandoffNote>,
    },
    /// Make a machine from an image and start a desktop if there is room.
    CreateVm {
        image: String,
        name: String,
        mode: CloneMode,
    },
    DeleteVm(String),
    RenameVm {
        name: String,
        new_name: String,
    },
    /// Make a temporary machine permanent.
    KeepVm(String),
    /// Copy a stopped machine.
    DuplicateVm {
        name: String,
        new_name: String,
    },
    /// Save a stopped machine as an image.
    SaveImage {
        machine: String,
        image: String,
    },
    DeleteImage(String),
    RenameImage {
        image: String,
        new_name: String,
    },
    /// Make a machine from a broker catalog image, including a sandbox.
    InstallMachine {
        image: String,
        name: String,
    },
    /// Stop the install under way, or dismiss a failed one.
    CancelInstall,
    CopyStdioMcpConfig,
    /// Copy what an agent on this Mac needs to set itself up, without a key.
    CopySetupPrompt,
    /// Copy what an agent on this Mac needs to write to the agent log.
    CopyLogPrompt,
    /// Let agents on another computer write to it, over SSH, and copy what they
    /// need. For one that may already, connect again and copy a new prompt.
    ConnectLogComputer(String),
    DisconnectLogComputer(String),
    /// Create a key named after an agent, and copy the prompt that connects it.
    ConnectAgent(String),
    /// The same, copying the settings alone, for an app that cannot set itself
    /// up.
    ConnectApp(String),
    /// Take one key's access away, by its ID.
    RevokeKey(String),
    EmergencyDisconnect,
    /// Change one of the broker's settings.
    ChangeSetting(SettingsChange),
    /// Change one of the app's own.
    SetPref(Pref),
    OpenAtLogin(bool),
    /// Restart the background broker, which an update left running.
    RestartBroker,
    /// Quit, doing with running machines what the settings say.
    Quit,
    /// Quit, suspending the machines nobody else uses, or not. Without
    /// [`CAN_SUSPEND`] they shut down.
    QuitWith {
        suspend: bool,
    },
}

impl MenuAction {
    /// Whether it still runs while quitting waits for a machine: what takes
    /// access away, or lets go. Nothing that starts work or lets anyone in.
    pub fn runs_while_quitting(&self) -> bool {
        matches!(
            self,
            Self::EmergencyDisconnect
                | Self::RevokeKey(_)
                | Self::DisconnectLogComputer(_)
                | Self::SetPref(Pref::Connections(false))
                | Self::ReleaseHumanLease(_)
                | Self::HandBackVm(_)
                | Self::ReturnReviewed { .. }
                | Self::CancelInstall
        )
    }

    /// Whether an update waits for it, rather than cut work on machines or
    /// images off half done.
    pub fn holds_update(&self) -> bool {
        match self {
            Self::StartVm(_)
            | Self::StopVm { .. }
            | Self::SuspendVm(_)
            | Self::CreateVm { .. }
            | Self::DeleteVm(_)
            | Self::RenameVm { .. }
            | Self::KeepVm(_)
            | Self::DuplicateVm { .. }
            | Self::SaveImage { .. }
            | Self::DeleteImage(_)
            | Self::RenameImage { .. }
            | Self::InstallMachine { .. }
            | Self::RestartBroker => true,
            Self::TakeOverVm(_)
            | Self::ReleaseHumanLease(_)
            | Self::HandBackVm(_)
            | Self::ReturnReviewed { .. }
            | Self::CancelInstall
            | Self::CopySetupPrompt
            | Self::CopyLogPrompt
            | Self::CopyStdioMcpConfig
            | Self::ConnectAgent(_)
            | Self::ConnectApp(_)
            | Self::ConnectLogComputer(_)
            | Self::DisconnectLogComputer(_)
            | Self::RevokeKey(_)
            | Self::EmergencyDisconnect
            | Self::ChangeSetting(_)
            | Self::SetPref(_)
            | Self::OpenAtLogin(_)
            | Self::Quit
            | Self::QuitWith { .. } => false,
        }
    }

    /// The existing machine it acts on.
    pub fn machine(&self) -> Option<&str> {
        match self {
            Self::StartVm(name)
            | Self::StopVm { name, .. }
            | Self::SuspendVm(name)
            | Self::TakeOverVm(name)
            | Self::ReleaseHumanLease(name)
            | Self::HandBackVm(name)
            | Self::ReturnReviewed { name, .. }
            | Self::DeleteVm(name)
            | Self::RenameVm { name, .. }
            | Self::KeepVm(name)
            | Self::DuplicateVm { name, .. }
            | Self::SaveImage { machine: name, .. } => Some(name),
            _ => None,
        }
    }

    /// What shows as busy while it runs: a machine, or the image or key it is
    /// about, marked so that they cannot meet a machine's name.
    pub fn subject(&self) -> String {
        match self {
            Self::CreateVm { name, .. } => name.clone(),
            Self::InstallMachine { .. } | Self::CancelInstall => "install/".to_owned(),
            Self::DeleteImage(image) | Self::RenameImage { image, .. } => format!("image/{image}"),
            Self::RevokeKey(id) => format!("key/{id}"),
            Self::ConnectAgent(_) | Self::ConnectApp(_) => "connect/".to_owned(),
            Self::CopySetupPrompt => "setup/".to_owned(),
            Self::CopyLogPrompt => "log/".to_owned(),
            Self::ConnectLogComputer(host) | Self::DisconnectLogComputer(host) => {
                format!("log/{host}")
            }
            Self::RestartBroker => "broker/".to_owned(),
            _ if self.is_setting() => "settings/".to_owned(),
            other => other.machine().unwrap_or_default().to_owned(),
        }
    }

    /// Whether it changes a setting, so that another one may follow before it
    /// is done.
    pub fn is_setting(&self) -> bool {
        matches!(
            self,
            Self::ChangeSetting(_) | Self::SetPref(_) | Self::OpenAtLogin(_)
        )
    }

    pub fn is_quit(&self) -> bool {
        matches!(self, Self::Quit | Self::QuitWith { .. })
    }

    /// The machine it makes or renames to, to open once it is done.
    pub fn makes(&self) -> Option<&str> {
        match self {
            Self::CreateVm { name, .. }
            | Self::InstallMachine { name, .. }
            | Self::RenameVm { new_name: name, .. }
            | Self::DuplicateVm { new_name: name, .. } => Some(name),
            _ => None,
        }
    }
}

impl BrokerSnapshot {
    /// What to paste into an agent on this Mac so that it can use the machines.
    pub fn setup_prompt(&self) -> String {
        setup_prompt::machines(&setup_prompt::Server::Program {
            program: &self.broker_bin_path,
            socket: Path::new(&self.socket_display),
        })
    }

    /// Shows a changed setting before the broker or the disk has it.
    pub fn show(&mut self, action: &MenuAction) {
        match action {
            MenuAction::ChangeSetting(change) => {
                self.settings = self.settings.take().map(|now| now.changed(change.clone()));
            }
            MenuAction::SetPref(pref) => self.prefs = self.prefs.with(*pref),
            MenuAction::OpenAtLogin(on) => {
                self.opens_at_login = self.opens_at_login.map(|_| *on);
            }
            _ => {}
        }
    }

    /// Whether the broker is older than this app and lacks what it needs.
    pub fn outdated_broker(&self) -> bool {
        self.connected && self.settings.is_none()
    }

    /// Sandboxes have no desktop session to suspend, including on a Mac.
    pub fn suspends_on_quit(&self, name: &str) -> bool {
        CAN_SUSPEND
            && !self.machines_end_with_app
            && self.machines.iter().any(|m| m.name == name && !m.sandbox)
    }

    /// The machines quitting would suspend: those that run and that nobody
    /// else uses. The agents of an embedded broker lose theirs with it. Where
    /// the machines end with the app, every one that runs, to shut down.
    pub fn ended_by_quitting(&self) -> Vec<String> {
        self.machines
            .iter()
            .filter(|machine| {
                matches!(
                    machine.state,
                    MachineState::Starting | MachineState::Running
                )
            })
            .filter(|machine| match &machine.driver {
                _ if self.machines_end_with_app => true,
                None => true,
                // One of this app's buttons is at work on it.
                Some(lease) if lease.owner.id == BUTTON_OWNER => true,
                Some(_) if self.human_leases.contains(&machine.name) => true,
                Some(lease) => self.embedded_broker && lease.owner.kind != OwnerKind::Human,
            })
            .map(|machine| machine.name.clone())
            .collect()
    }
}

/// Computes the compact menu bar status title shown next to the status icon.
pub fn format_status_title(snapshot: &BrokerSnapshot) -> String {
    if !snapshot.connected {
        return "VM offline".to_owned();
    }
    let needs_human = snapshot.machines.iter().any(|machine| {
        machine
            .driver
            .as_ref()
            .and_then(|lease| lease.paused_for_human.as_ref())
            .is_some()
    });
    let Some(cap) = &snapshot.capacity else {
        return if needs_human {
            "VM !".to_owned()
        } else {
            "VM".to_owned()
        };
    };
    let used = cap.in_use.saturating_add(cap.other_vms);
    let mut title = format!("VM {used}/{}", cap.limit);
    if !needs_human && cap.other_vms > 0 {
        title.push_str(&format!(" (+{} ext)", cap.other_vms));
    }
    let running = snapshot
        .machines
        .iter()
        .filter(|m| m.sandbox && m.state.is_live())
        .count();
    if running == 1 {
        title.push_str(" · 1 sandbox");
    } else if running > 1 {
        title.push_str(&format!(" · {running} sandboxes"));
    }
    if needs_human {
        title.push_str(" !");
    }
    title
}

/// Formats a compact one-line VM summary for `--status-once`.
pub fn format_vm_label(machine: &MachineInfo) -> String {
    let glyph = match machine.state {
        MachineState::Running => "●",
        MachineState::Starting | MachineState::Saving => "◐",
        MachineState::Stopped => "○",
        MachineState::Failed { .. } => "✕",
    };
    let state = match &machine.state {
        MachineState::Running => "Running",
        MachineState::Starting => "Starting",
        MachineState::Saving => "Saving",
        MachineState::Stopped if machine.saved => "Saved",
        MachineState::Stopped => "Stopped",
        MachineState::Failed { .. } => "Failed",
    };
    let driver = match &machine.driver {
        Some(lease) if lease.paused_for_human.is_some() => {
            format!(" · Needs Human ({})", lease.owner.display_name())
        }
        Some(lease) => format!(" · {}", lease.owner.display_name()),
        None => String::new(),
    };
    let kind = if machine.sandbox { " · Sandbox" } else { "" };
    format!("{glyph} {} [{state}{kind}{driver}]", machine.name)
}

/// Formats disk size cleanly without floating-point edge cases.
pub fn format_bytes(bytes: u64) -> String {
    const GIB: u64 = 1024 * 1024 * 1024;
    const MIB: u64 = 1024 * 1024;
    if bytes >= GIB {
        format!("{:.1} GiB", bytes as f64 / GIB as f64)
    } else if bytes >= MIB {
        format!("{:.0} MiB", bytes as f64 / MIB as f64)
    } else {
        format!("{bytes} B")
    }
}

/// Generates a copy-pasteable stdio MCP client config snippet (Claude Desktop /
/// Cursor / Moltis).
pub fn stdio_mcp_config(broker_bin: &str, socket_path: Option<&str>) -> String {
    let mut args = vec!["mcp".to_owned()];
    if let Some(socket) = socket_path {
        args.push("--socket".to_owned());
        args.push(socket.to_owned());
    }
    let value = json!({
        "mcpServers": {
            "sheprd-vm": {
                "command": broker_bin,
                "args": args
            }
        }
    });
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned())
}

/// Generates a copy-pasteable Streamable HTTP MCP client config snippet.
pub fn http_mcp_config(url: &str, bearer_token: &str) -> String {
    let value = json!({
        "mcpServers": {
            "sheprd-vm": {
                "type": "http",
                "url": url,
                "headers": {
                    "Authorization": format!("Bearer {bearer_token}")
                }
            }
        }
    });
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned())
}

/// Formats a concise one-line CLI summary for `--status-once` / non-macOS usage.
pub fn format_cli_summary(snapshot: &BrokerSnapshot) -> String {
    let title = format_status_title(snapshot);
    let mut out = format!("{title}\nHost control: impossible (VM-only)\n");
    if let Some(url) = &snapshot.mcp_http_url {
        out.push_str(&format!(
            "MCP HTTP: {url} ({} session(s), {} token(s))\n",
            snapshot.mcp_http_sessions, snapshot.active_tokens
        ));
    }
    for machine in &snapshot.machines {
        out.push_str(&format!("  {}\n", format_vm_label(machine)));
    }
    out
}

#[cfg(test)]
mod tests;
