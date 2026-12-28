//! Teleport's failures, each script or output failure by the step it
//! happened in.

use crate::i18n::{errors::Localize, fl};
use sheprd_remote::teleport::{Error, Step, unattended::Refusal};

/// The step as a selector key: `error-remote-teleport-script` and
/// `-decode` write each step's sentence in full.
fn step(step: Step) -> &'static str {
    match step {
        Step::Discover => "discover",
        Step::Review => "review",
        Step::Clone => "clone",
        Step::Open => "open",
        Step::Handoff => "handoff",
        Step::Capture => "capture",
        Step::Transfer => "transfer",
        Step::Fetch => "fetch",
        Step::CreateWorktree => "create-worktree",
        Step::Restore => "restore",
        Step::Tabs => "tabs",
        Step::Retire => "retire",
        Step::Credentials => "credentials",
        Step::Sessions => "sessions",
        Step::Launch => "launch",
    }
}

impl Localize for Error {
    fn localize(&self) -> String {
        match self {
            Self::Arrival(error) => {
                use sheprd_remote::teleport::arrival::Error;
                let reason = match error {
                    Error::Full => "full",
                    Error::Io(_) => "io",
                    Error::Json(_) => "json",
                    Error::TooLarge => "size",
                    Error::Unavailable => "unavailable",
                    Error::Version => "version",
                };
                fl!("error-teleport-session-arrival", reason = reason)
            }
            Self::Script { step: at, source } => fl!(
                "error-remote-teleport-script",
                step = step(*at),
                error = source.localize()
            ),
            Self::Tmux { step: at, source } => fl!(
                "error-remote-teleport-tmux",
                step = step(*at),
                error = source.to_string()
            ),
            Self::Decode { step: at, .. } => {
                fl!("error-remote-teleport-decode", step = step(*at))
            }
            Self::UnsupportedHost => fl!("error-remote-teleport-unsupported-host"),
            Self::DevelopmentSession => fl!("error-remote-teleport-development-session"),
            Self::WorkspaceGone => fl!("error-remote-teleport-workspace-gone"),
            Self::PaneGone => fl!("error-remote-teleport-pane-gone"),
            Self::RepositoryNotOpen { host } => {
                fl!(
                    "error-remote-teleport-repository-not-open",
                    host = host.as_str()
                )
            }
            Self::SourceMoved => fl!("error-remote-teleport-source-moved"),
            Self::OutsideCheckout { path } => {
                fl!(
                    "error-remote-teleport-outside-checkout",
                    path = path.as_str()
                )
            }
            Self::ArgumentsJoined { program, host } => fl!(
                "error-remote-teleport-arguments-joined",
                program = program.as_str(),
                host = host.as_str()
            ),
            Self::ChatProgramMissing { host } => {
                fl!(
                    "error-teleport-session-chat-program-missing",
                    host = host.as_str()
                )
            }
            Self::CoreMissing { host } => {
                fl!("error-remote-teleport-core-missing", host = host.as_str())
            }
            Self::DestinationDirectoryMissing { path } => fl!(
                "error-remote-teleport-destination-directory-missing",
                path = path.as_str()
            ),
            Self::OutsideHome { path } => {
                fl!("error-remote-teleport-outside-home", path = path.as_str())
            }
            Self::SessionAgentWorking => fl!("error-remote-teleport-session-agent-working"),
            Self::SessionConfiguration { agent } => {
                fl!("error-teleport-session-configuration", agent = *agent)
            }
            Self::SessionCwdUnavailable => fl!("error-remote-teleport-session-cwd-unavailable"),
            Self::SessionNotStarted { program, host } => fl!(
                "error-remote-teleport-session-not-started",
                program = *program,
                host = host.as_str()
            ),
            Self::SessionProgramMissing { program, host } => fl!(
                "error-remote-teleport-session-program-missing",
                program = *program,
                host = host.as_str()
            ),
            Self::SessionRequired => fl!("error-remote-teleport-session-required"),
            Self::SessionResumeUnconfirmed { program, host } => fl!(
                "error-teleport-session-resume-unconfirmed",
                program = *program,
                host = host.as_str()
            ),
            Self::SessionWorkspaceLeftBehind {
                workspace_id,
                cause,
            } => fl!(
                "error-remote-teleport-session-workspace-left-behind",
                error = cause.localize(),
                workspace = workspace_id.as_str()
            ),
            Self::SourceSessionChanged => fl!("error-remote-teleport-source-session-changed"),
            Self::TabTooLarge { panes, most } => fl!(
                "error-remote-teleport-tab-too-large",
                panes = *panes,
                most = *most
            ),
            Self::TmuxHandoffUnavailable { agent, host } => fl!(
                "error-remote-teleport-tmux-handoff-unavailable",
                agent = *agent,
                host = host.as_str()
            ),
            Self::TmuxMissing { host } => {
                fl!("error-remote-teleport-tmux-missing", host = host.as_str())
            }
            Self::WorkerStopped => fl!("error-remote-teleport-worker-stopped"),
            Self::SpaceGone { host } => {
                fl!("error-remote-teleport-space-gone", host = host.as_str())
            }
            Self::SpaceChanged { path } => {
                fl!("error-remote-teleport-space-changed", path = path.as_str())
            }
            Self::SpaceDiverged { branch } => {
                fl!(
                    "error-remote-teleport-space-diverged",
                    branch = branch.as_str()
                )
            }
            Self::LeftBehind { path, cause } => fl!(
                "error-remote-teleport-left-behind",
                error = cause.localize(),
                path = path.as_str()
            ),
            Self::NoCommit { reference } => fl!(
                "error-remote-teleport-no-commit",
                reference = reference.as_str()
            ),
            Self::DetachedHead => fl!("error-remote-teleport-detached-head"),
            Self::BranchDiverged { branch } => {
                fl!(
                    "error-remote-teleport-branch-diverged",
                    branch = branch.as_str()
                )
            }
            Self::BranchCheckedOut { branch, path } => fl!(
                "error-remote-teleport-branch-checked-out",
                branch = branch.as_str(),
                path = path.as_str()
            ),
            Self::SessionMissing { agent } => {
                fl!("error-remote-teleport-session-missing", agent = *agent)
            }
            Self::LocalFile(_) => fl!("error-remote-teleport-local-file"),
            Self::IgnoredFiles => fl!("error-remote-teleport-ignored-files"),
            Self::InvalidToken => fl!("error-remote-teleport-invalid-token"),
            Self::Unattended(refusal) => refusal.localize(),
            Self::Work(error) => error.localize(),
            Self::Cancelled => fl!("error-remote-teleport-cancelled"),
        }
    }
}

impl Localize for Refusal {
    fn localize(&self) -> String {
        match self {
            Self::Arguments { program, host } => fl!(
                "error-remote-teleport-unattended-arguments",
                program = program.as_str(),
                host = host.as_str()
            ),
            Self::TerminalAgent { program, host } => fl!(
                "error-remote-teleport-unattended-terminal-agent",
                program = program.as_str(),
                host = host.as_str()
            ),
            Self::AskerStays => fl!("error-remote-teleport-unattended-asker"),
            Self::CommandAgain { program, host } => fl!(
                "error-remote-teleport-unattended-command",
                program = program.as_str(),
                host = host.as_str()
            ),
            Self::GitHubToken { host } => {
                fl!(
                    "error-remote-teleport-unattended-token",
                    host = host.as_str()
                )
            }
            Self::GitHubUnavailable { host } => {
                fl!(
                    "error-remote-teleport-unattended-github",
                    host = host.as_str()
                )
            }
            Self::HistoryLost { program, host } => fl!(
                "error-remote-teleport-unattended-history",
                program = program.as_str(),
                host = host.as_str()
            ),
            Self::NameMatch { host } => {
                fl!(
                    "error-remote-teleport-unattended-name",
                    host = host.as_str()
                )
            }
            Self::ProgramMissing { program, host } => fl!(
                "error-remote-teleport-unattended-missing",
                program = program.as_str(),
                host = host.as_str()
            ),
            Self::Reclaim { host } => {
                fl!(
                    "error-remote-teleport-unattended-reclaim",
                    host = host.as_str()
                )
            }
            Self::SeveralRepositories { host } => {
                fl!(
                    "error-remote-teleport-unattended-several",
                    host = host.as_str()
                )
            }
        }
    }
}
