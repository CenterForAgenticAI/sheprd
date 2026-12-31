//! The person chose to sign on their phone: no commit is made without it.

use super::{Computer, commit_text, finish};
use crate::control::signing::{Answer, Ask, Decision, PATIENCE, Submission};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sheprd_client::link::ops::Approval;
use std::process::Output;

impl Computer {
    fn signs_on_the_phone(&self) {
        let store = crate::signing::store(&self.state);
        store.choose(Approval::Phone, 1).unwrap();
    }

    fn commits(&self) -> String {
        self.text(&["log", "--format=%s"])
    }
}

fn stopped(output: &Output, why: &str) {
    assert!(!output.status.success(), "{output:?}");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains(why), "{said}");
}

#[tokio::test(flavor = "multi_thread")]
async fn silence_stops_the_commit_and_the_next_one_asks_again() {
    let computer = Computer::new();
    computer.enroll().await;
    computer.signs_on_the_phone();
    for _ in 0..2 {
        let commit = computer.git(&["commit", "-q", "-m", "feat: one"]);
        let commit = { commit }.spawn().unwrap();
        let request = computer.waiting().await;
        assert!(request.required, "the phone says that silence stops it");
        computer.state.signing.age(&request.id, PATIENCE);
        stopped(&finish(commit).await, "nobody signed this on their phone");
        assert_eq!(computer.commits(), "");
    }
    // What was staged still is, and the phone's signature makes the commit.
    let commit = computer
        .git(&["commit", "-q", "-m", "feat: one"])
        .spawn()
        .unwrap();
    let request = computer.waiting().await;
    let signature = computer.signature(&computer.key, &request.object);
    assert_eq!(computer.decide(&request.id, signature).await, "signed");
    assert!(finish(commit).await.status.success());
    assert!(
        computer
            .text(&["cat-file", "commit", "HEAD"])
            .contains("gpgsig")
    );
    assert_eq!(
        computer
            .text(&["show", "--stat", "--format="])
            .lines()
            .count(),
        3
    );
}

/// Neither the person's own program nor an unsigned commit stands in.
#[tokio::test(flavor = "multi_thread")]
async fn without_a_phone_there_is_no_commit() {
    let computer = Computer::new();
    computer.signs_on_the_phone();
    let commit = || {
        let mut git = computer.git(&["commit", "-q", "-m", "feat: one"]);
        let ours = format!(
            "{} 'commit.gpgSign=true' 'user.signingKey=key::ssh-x AAAA'",
            computer.without_key()
        );
        git.env("SHEPRD_SIGNING_CONFIG", &ours)
            .env("GIT_CONFIG_PARAMETERS", &ours);
        git
    };
    stopped(
        &finish(commit().spawn().unwrap()).await,
        "none that signs is paired",
    );

    // Nor when the last one is unpaired while the commit waits.
    computer.enroll().await;
    let waiting = commit().spawn().unwrap();
    computer.waiting().await;
    crate::signing::forget(&computer.state, &computer.device).unwrap();
    stopped(&finish(waiting).await, "none that signs is paired");
    assert_eq!(computer.commits(), "");
}

/// A record nobody can read may say that only the phone signs.
#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_choice_makes_no_commit() {
    let computer = Computer::new();
    computer.signs_on_the_phone();
    let record = computer.dir.path().join("signing").join("agent.json");
    std::fs::write(record, "not a record").unwrap();
    let commit = computer.git(&["commit", "-q", "-m", "feat: one"]);
    let commit = { commit }.spawn().unwrap();
    stopped(&finish(commit).await, "could not read how the person wants");
    assert_eq!(computer.commits(), "");
}

/// A phone that was away for another chat's commit is asked all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_that_was_away_is_asked_for_each() {
    let computer = Computer::new();
    computer.enroll().await;
    computer.state.signing.set_away();
    let ask = Ask::Submit(Box::new(Submission {
        object: STANDARD.encode(commit_text("one")),
        required: true,
        ..Submission::default()
    }));
    let Answer::Pending { id } = crate::signing::answer(&computer.state, ask) else {
        panic!("not asked");
    };
    assert_eq!(computer.decide(&id, Decision::Deny).await, "denied");
}
