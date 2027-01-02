use crate::cli::AgentChoice;

/// The arguments given after a built-in agent's name, which it keeps when
/// it starts again after exiting. An agent the chat switches to never gets
/// them: they were written for the first.
pub(super) struct Relaunch {
    /// The agent running now, and the arguments it was started with.
    running: Option<crate::agents::Agent>,
    args: Vec<std::ffi::OsString>,
}

impl Relaunch {
    pub(super) fn new(choice: &AgentChoice) -> Self {
        match choice {
            AgentChoice::Builtin { agent, args } => Self {
                running: Some(*agent),
                args: args.clone(),
            },
            AgentChoice::Command { .. } => Self {
                running: None,
                args: Vec::new(),
            },
        }
    }

    /// The extra arguments for `agent`, starting next: those it ran with
    /// when it starts again, none after a switch.
    pub(super) fn args(&mut self, agent: crate::agents::Agent) -> Vec<std::ffi::OsString> {
        if self.running != Some(agent) {
            self.running = Some(agent);
            self.args.clear();
        }
        self.args.clone()
    }
}
