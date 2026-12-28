//! What the Teleport dialog and the pane menu's move to another device say
//! about a move, from `teleport.ftl`. `sheprd_remote::teleport` keeps its
//! English labels for logs.

use crate::i18n::{errors::Localize, fl};
use crate::teleport::{
    Error, Step, Warning,
    job::{Action, Candidate, Destination},
    launch::{Work, command_line},
    provision::Arrival,
    remote::MatchReason,
};

/// The review's first line: where the worktree goes, and how.
pub(crate) fn destination(candidate: &Candidate) -> String {
    let host = candidate.place.label.as_str();
    match &candidate.destination {
        Destination::Open { repository, reason } => {
            let repository = repository.label.as_str();
            match reason {
                MatchReason::Origin => {
                    fl!("teleport-to-origin", host = host, repository = repository)
                }
                MatchReason::Remote => {
                    fl!("teleport-to-remote", host = host, repository = repository)
                }
                MatchReason::Name => fl!("teleport-to-name", host = host, repository = repository),
            }
        }
        Destination::Reclaim { repository, .. } => fl!(
            "teleport-to-reclaim",
            host = host,
            repository = repository.label.as_str()
        ),
        Destination::Arrive(Arrival::Existing { path, .. }) => {
            fl!("teleport-to-existing", host = host, path = path.as_str())
        }
        Destination::Arrive(Arrival::Clone { path }) => match candidate.origin {
            Some(_) => fl!("teleport-to-clone", host = host, path = path.as_str()),
            None => fl!("teleport-to-copy", host = host, path = path.as_str()),
        },
    }
}

/// What a pane will run on the destination, as the review lists it.
pub(crate) fn pane(work: &Work, action: &Action) -> String {
    // i18n: data
    match action {
        Action::Shell => fl!("teleport-pane-shell"),
        // The resume and the handoff name the build that runs, which is the
        // work's own pi-family build or the agent's stock program.
        Action::Resume(_) => {
            let program = work.program().unwrap_or("shell");
            fl!("teleport-pane-resume", program = program)
        }
        Action::ResumeChat(agent) => with_arguments(
            work,
            fl!("teleport-pane-resume-chat", agent = agent.display_name()),
        ),
        Action::NewChat(agent) => with_arguments(
            work,
            fl!("teleport-pane-new-chat", agent = agent.display_name()),
        ),
        // The handoff continues the work's own program when the destination
        // runs it. A wrapper such as `npx` is not that program: the pane's
        // resolved build is what continues, so compare resolved programs.
        Action::Handoff { program, .. }
            if work.run_program().is_some_and(|ran| ran == *program) =>
        {
            fl!("teleport-pane-handoff-again", program = program.name())
        }
        Action::Handoff { to, .. } => {
            let program = work.program().unwrap_or("shell");
            fl!(
                "teleport-pane-handoff-to",
                program = program,
                agent = to.binary()
            )
        }
        Action::Start(argv) => fl!("teleport-pane-start", command = command_line(argv)),
        Action::Run(argv) => fl!("teleport-pane-run", command = command_line(argv)),
        Action::Missing(program) => fl!("teleport-pane-missing", program = program.as_str()),
    }
}

/// A chat's `line` with the arguments its agent starts with, and the tools
/// that stay behind, if any.
fn with_arguments(work: &Work, mut line: String) -> String {
    let Work::Chat(chat) = work else {
        return line;
    };
    if !chat.arguments().is_empty() {
        line = fl!(
            "teleport-pane-chat-arguments",
            chat = line,
            arguments = command_line(chat.arguments())
        );
    }
    if !chat.tools().is_empty() {
        line = fl!(
            "teleport-pane-chat-tools",
            chat = line,
            tools = chat.tools().join(", ")
        );
    }
    line
}

/// The step a move is on, or that it is starting.
pub(crate) fn step(step: Option<Step>) -> String {
    let Some(step) = step else {
        return fl!("teleport-step-starting");
    };
    match step {
        Step::Discover => fl!("teleport-step-discover"),
        Step::Review => fl!("teleport-step-review"),
        Step::Clone => fl!("teleport-step-clone"),
        Step::Open => fl!("teleport-step-open"),
        Step::Handoff => fl!("teleport-step-handoff"),
        Step::Capture => fl!("teleport-step-capture"),
        Step::Transfer => fl!("teleport-step-transfer"),
        Step::Fetch => fl!("teleport-step-fetch"),
        Step::CreateWorktree => fl!("teleport-step-create-worktree"),
        Step::Restore => fl!("teleport-step-restore"),
        Step::Tabs => fl!("teleport-step-tabs"),
        Step::Retire => fl!("teleport-step-retire"),
        Step::Credentials => fl!("teleport-step-credentials"),
        Step::Sessions => fl!("teleport-step-sessions"),
        Step::Launch => fl!("teleport-step-launch"),
    }
}

/// What did not carry over in a move that otherwise finished.
pub(crate) fn warning(warning: &Warning) -> String {
    warning_with(warning, Localize::localize)
}

/// [`warning`], with the failure it wraps in the words of `error`.
pub(crate) fn warning_with(warning: &Warning, error: impl Fn(&Error) -> String) -> String {
    match warning {
        Warning::AgentStartedAfresh { program, source } => fl!(
            "teleport-warning-started-afresh",
            program = program.name(),
            error = error(source)
        ),
        Warning::EnvrcTracked => fl!("teleport-warning-envrc"),
        Warning::DestinationTabsOpen { source } => fl!(
            "error-teleport-session-destination-tabs-open",
            error = error(source)
        ),
        Warning::GitHubAccess { source } => {
            fl!("teleport-warning-github", error = error(source))
        }
        Warning::IgnoredFilesStayed { source } => {
            fl!("teleport-warning-ignored-files", error = error(source))
        }
        Warning::NoHandoffNote {
            pane: Some(pane),
            source,
        } => fl!(
            "teleport-warning-no-note-from",
            pane = pane.as_str(),
            error = error(source)
        ),
        Warning::NoHandoffNote { pane: None, source } => {
            fl!("teleport-warning-no-note", error = error(source))
        }
        Warning::ProgramMissing { program, host } => fl!(
            "teleport-warning-missing",
            program = program.as_str(),
            host = host.as_str()
        ),
        Warning::SourcePaneOpen { source } => {
            fl!("teleport-warning-pane-open", error = error(source))
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::teleport::launch::{AgentKind, Program, Work};
    use sheprd_chat_protocol::PiProgram;

    fn agent(name: &str, argv: &[&str]) -> Work {
        Work::Agent {
            name: name.into(),
            argv: argv.iter().map(|arg| (*arg).to_owned()).collect(),
        }
    }

    #[test]
    fn a_wrapped_pi_build_hands_off_as_itself() {
        // The pane runs Pi-Bolt behind `npx`; the handoff runs that same
        // build, so the row says start again. Comparing the wrapper's name
        // would mislabel it as a handoff to another agent.
        let work = agent("pi", &["npx", "pi-bolt"]);
        let action = Action::Handoff {
            note: "note".into(),
            to: AgentKind::Pi,
            program: Program::Pi(PiProgram::PiBolt),
        };
        assert_eq!(
            pane(&work, &action),
            "\u{2068}pi-bolt\u{2069}: handoff note, then start again"
        );
    }

    #[test]
    fn a_handoff_to_another_program_names_the_source() {
        // The destination lacks the build, so the stock program takes over:
        // the row names the source program and the agent that continues.
        let work = agent("pi", &["npx", "pi-bolt"]);
        let action = Action::Handoff {
            note: "note".into(),
            to: AgentKind::Codex,
            program: Program::Other("codex"),
        };
        assert_eq!(
            pane(&work, &action),
            "\u{2068}npx\u{2069}: handoff note, continued by \u{2068}codex\u{2069}"
        );
    }
}
