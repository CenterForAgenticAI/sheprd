//! Moving a CLI agent in a tmux pane into a chat, against a fake pane: what
//! is refused before anything is touched, and the line typed once the
//! agent's own shell is back.

use super::*;
use sheprd_core_client::sessions::ClaudeSession;
use std::cell::{Cell, RefCell};

const SHELL: u32 = 100;
const AGENT: u32 = 200;
const SESSION: &str = "6852573a-d24d-438a-9e82-41af255f6600";

struct Fake {
    /// The group in front until the agent quits.
    front: u32,
    processes: Vec<Process>,
    /// The agent's record: `None` is a missing file.
    record: Option<ClaudeSession>,
    /// Interrupts after which the agent quits.
    quits_after: u32,
    interrupts: Cell<u32>,
    /// Reads of the agent's process; from `reborn_after` on, it is a new
    /// process with the same PID.
    reads: Cell<u32>,
    reborn_after: u32,
    typed: RefCell<Vec<String>>,
}

impl Fake {
    fn claude(argv: &[&str]) -> Self {
        Self {
            front: AGENT,
            processes: vec![
                process(SHELL, 1, "zsh", &["-zsh"]),
                process(AGENT, SHELL, "claude", argv),
            ],
            record: Some(ClaudeSession {
                session: SESSION.into(),
                idle: true,
            }),
            quits_after: 2,
            interrupts: Cell::new(0),
            reads: Cell::new(0),
            reborn_after: u32::MAX,
            typed: RefCell::default(),
        }
    }

    fn untouched(&self) -> bool {
        self.interrupts.get() == 0 && self.typed.borrow().is_empty()
    }
}

fn process(pid: u32, parent: u32, name: &str, argv: &[&str]) -> Process {
    Process {
        pid,
        parent,
        started: 7,
        name: name.into(),
        argv: argv.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: Some(std::env::temp_dir()),
    }
}

impl Pane for Fake {
    fn shell(&self) -> Result<u32> {
        Ok(SHELL)
    }

    fn front_group(&self, _shell: u32) -> Option<u32> {
        Some(if self.interrupts.get() >= self.quits_after {
            SHELL
        } else {
            self.front
        })
    }

    fn process(&self, pid: u32) -> Option<Process> {
        let mut found = self.processes.iter().find(|p| p.pid == pid)?.clone();
        if pid == AGENT {
            let reads = self.reads.get();
            self.reads.set(reads + 1);
            if reads >= self.reborn_after {
                found.started += 1;
            }
        }
        Some(found)
    }

    fn claude(&self, _pid: u32) -> Result<ClaudeSession> {
        self.record.clone().ok_or_else(|| {
            Error::Evidence(Box::new(sheprd_core_client::Error::Io(
                std::io::ErrorKind::NotFound.into(),
            )))
        })
    }

    fn interrupt(&self) -> Result<()> {
        self.interrupts.set(self.interrupts.get() + 1);
        Ok(())
    }

    fn type_line(&self, line: &str) -> Result<()> {
        self.typed.borrow_mut().push(line.to_owned());
        Ok(())
    }

    fn wait(&self) {}
}

fn convert(pane: &Fake, agent: Agent) -> Result<EndpointId> {
    run_with(
        pane,
        agent,
        Path::new("/opt/sheprd-acp"),
        &AtomicBool::new(false),
    )
}

fn refused(result: Result<EndpointId>) -> convert::Error {
    match result {
        Err(Error::Convert(error)) => error,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn an_idle_claude_moves_into_a_chat_on_its_session_with_its_flags() {
    let pane = Fake::claude(&["claude", "--model", "opus"]);
    let endpoint = convert(&pane, Agent::Claude).unwrap();
    assert_eq!(pane.interrupts.get(), 2);
    let typed = pane.typed.borrow();
    assert_eq!(typed.len(), 1);
    let line = &typed[0];
    assert!(line.contains("/opt/sheprd-acp"), "{line}");
    assert!(line.contains(&format!("'--resume' '{SESSION}'")), "{line}");
    assert!(line.contains(&format!("={endpoint}'")), "{line}");
    assert!(line.ends_with("'claude' '--' '--model' 'opus'"), "{line}");
    // The chat must not report to a Herdr 1 pane the shell inherited.
    assert!(line.contains("'HERDR_PANE_ID='"), "{line}");
}

#[test]
fn a_busy_claude_is_left_running() {
    let mut pane = Fake::claude(&["claude"]);
    pane.record = Some(ClaudeSession {
        session: SESSION.into(),
        idle: false,
    });
    assert!(matches!(
        refused(convert(&pane, Agent::Claude)),
        convert::Error::Busy(Agent::Claude)
    ));
    assert!(pane.untouched());
}

#[test]
fn a_claude_without_its_own_record_is_left_running() {
    let mut pane = Fake::claude(&["claude"]);
    pane.record = None;
    assert!(matches!(
        refused(convert(&pane, Agent::Claude)),
        convert::Error::NoCoreSession(Agent::Claude)
    ));
    assert!(pane.untouched());
}

#[test]
fn a_session_no_line_can_carry_is_refused() {
    let mut pane = Fake::claude(&["claude"]);
    pane.record = Some(ClaudeSession {
        session: "../../etc".into(),
        idle: true,
    });
    assert!(matches!(
        refused(convert(&pane, Agent::Claude)),
        convert::Error::NoCoreSession(Agent::Claude)
    ));
    assert!(pane.untouched());
}

/// Codex, Copilot and OpenCode report no turn status in a tmux pane, so
/// nothing says stopping them would not cut a turn short.
#[test]
fn agents_without_a_turn_record_are_refused_before_anything_is_touched() {
    for agent in [Agent::Codex, Agent::Copilot, Agent::Opencode, Agent::Gemini] {
        let pane = Fake::claude(&["claude"]);
        assert!(matches!(
            refused(convert(&pane, agent)),
            convert::Error::Unsupported(refused) if refused == agent
        ));
        assert!(pane.untouched());
    }
}

#[test]
fn the_shell_in_front_has_no_agent_to_move() {
    let mut pane = Fake::claude(&["claude"]);
    pane.front = SHELL;
    assert!(matches!(
        refused(convert(&pane, Agent::Claude)),
        convert::Error::NotRunning(Agent::Claude)
    ));
    assert!(pane.untouched());
}

#[test]
fn an_agent_that_is_the_panes_own_program_leaves_no_shell() {
    let mut pane = Fake::claude(&["claude"]);
    pane.front = SHELL;
    pane.processes[0] = process(SHELL, 1, "claude", &["claude"]);
    assert!(matches!(
        refused(convert(&pane, Agent::Claude)),
        convert::Error::NoShell(Agent::Claude)
    ));
    assert!(pane.untouched());
}

#[test]
fn an_agent_another_program_started_is_not_moved() {
    let mut pane = Fake::claude(&["claude"]);
    pane.processes[1].parent = 150;
    assert!(matches!(
        refused(convert(&pane, Agent::Claude)),
        convert::Error::NotRunning(Agent::Claude)
    ));
    assert!(pane.untouched());
}

/// Another process given the agent's PID between the check and the first
/// key is never interrupted.
#[test]
fn a_reborn_process_is_not_interrupted() {
    let mut pane = Fake::claude(&["claude"]);
    pane.reborn_after = 1;
    assert!(matches!(
        refused(convert(&pane, Agent::Claude)),
        convert::Error::Moved
    ));
    assert!(pane.untouched());
}

#[test]
fn a_cancelled_move_types_nothing() {
    let pane = Fake::claude(&["claude"]);
    let result = run_with(
        &pane,
        Agent::Claude,
        Path::new("/opt/sheprd-acp"),
        &AtomicBool::new(true),
    );
    assert!(matches!(refused(result), convert::Error::Stopped));
    assert!(pane.typed.borrow().is_empty());
}
