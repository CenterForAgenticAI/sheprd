use super::*;
use crate::testing::Fixture;
use sheprd_chat_protocol::PiProgram;

#[test]
fn a_known_harness_starts_its_own_program_and_another_runs_as_named() {
    assert_eq!(argv("claude", None), ["claude"]);
    assert_eq!(argv("opencode", None), ["opencode"]);
    assert_eq!(argv("my-agent", None), ["my-agent"]);
}

#[test]
fn a_pi_harness_runs_the_hosts_chosen_build_and_no_other_agent_does() {
    assert_eq!(argv("pi", Some(PiProgram::PiBolt)), ["pi-bolt"]);
    assert_eq!(argv("pi", Some(PiProgram::Pig)), ["pig"]);
    // Unset, and every other agent: the stock program whatever the choice.
    assert_eq!(argv("pi", None), ["pi"]);
    assert_eq!(argv("claude", Some(PiProgram::PiBolt)), ["claude"]);
    assert_eq!(argv("my-agent", Some(PiProgram::PiBolt)), ["my-agent"]);
}

#[test]
fn a_worktree_lands_where_herdr_would_put_it_from_the_base() {
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let root = fixture.root().join("worktrees");
    let checkout = worktree::add(&repo, "automate/nightly-1-2", "main", &root, || false).unwrap();
    assert_eq!(checkout, root.join("repo").join("automate-nightly-1-2"));
    assert!(checkout.join("README.md").is_file());
}
