use super::{automation_terminal, run_line};
use crate::automations::Machine;
use sheprd_automation::report::Terminals;

#[test]
fn opens_a_local_terminal_only_on_the_backend_the_step_recorded() {
    let tmux = "tmux-7d3c1d8e-6b0a-4c55-9c9b-2f1e0f4b8a11";
    let core = "t1";
    let local = Machine::Local;
    assert_eq!(
        automation_terminal(&local, Terminals::Tmux, tmux).map(|id| id.to_string()),
        cfg!(feature = "tmux").then(|| tmux.to_owned())
    );
    assert_eq!(
        automation_terminal(&local, Terminals::HerdrCore, core).map(|id| id.to_string()),
        Some(core.to_owned())
    );
    assert!(automation_terminal(&local, Terminals::Tmux, core).is_none());
    assert!(automation_terminal(&local, Terminals::HerdrCore, tmux).is_none());
    assert!(automation_terminal(&local, Terminals::Herdr, core).is_none());
    let ssh = Machine::Ssh("box".into());
    assert!(automation_terminal(&ssh, Terminals::Tmux, tmux).is_none());
}

#[test]
fn a_run_says_what_started_it() {
    use sheprd_automation::report::{Reason, RunState};
    for (reason, why) in [
        (Reason::Commit, "on a new commit"),
        (Reason::Manual, "by hand"),
        (Reason::PullRequest, "when a pull request changed state"),
        (Reason::Schedule, "on schedule"),
        (Reason::Webhook, "by a webhook"),
    ] {
        let mut run = crate::automations::tests::run(1, "ci", RunState::Completed, 1_792_411_200);
        run.reason = reason;
        let line = run_line(&run, 1_792_411_200 + 3_600);
        assert!(line.contains(why), "{line}");
    }
}
