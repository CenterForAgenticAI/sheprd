//! A real `git` whose commits wait for a paired phone: its
//! `gpg.ssh.program` is this test binary, running the helper against a
//! daemon's control socket, and `ssh-keygen` checks what came of it.

use crate::{
    control::{
        DeviceId,
        signing::{Answer, Ask, Decision, Enrollment, Requests, Submission, sshsig},
    },
    signing::helper,
    web::tests::{post, send, signed_in, state},
};
use axum::{
    body::Body,
    http::{HeaderValue, Request, StatusCode, header},
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use p256::ecdsa::{Signature, SigningKey, signature::Signer as _};
use sheprd_client::new_command;
use std::{
    ffi::OsString,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::Duration,
};

const ARGS: &str = "SHEPRD_TEST_SIGN_ARGS";

/// What the script below runs: the helper itself, in a process of its own.
#[test]
#[ignore = "run by the other tests as Git's signing program"]
fn as_git_runs_it() {
    let Some(args) = std::env::var_os(ARGS) else {
        return;
    };
    let args: Vec<OsString> = args
        .to_str()
        .unwrap()
        .split(' ')
        .map(OsString::from)
        .collect();
    let code = helper::run(&args);
    let ok = format!("{code:?}") == format!("{:?}", std::process::ExitCode::SUCCESS);
    std::process::exit(i32::from(!ok));
}

struct Computer {
    dir: tempfile::TempDir,
    state: crate::web::Shared,
    token: String,
    device: DeviceId,
    key: SigningKey,
    _stop: tokio::sync::watch::Sender<bool>,
}

impl Computer {
    /// A computer with one paired phone, which has enrolled no key yet.
    fn new() -> Self {
        // Short, as a socket's path must be.
        let dir = tempfile::Builder::new()
            .prefix("sg")
            .tempdir_in("/tmp")
            .unwrap();
        let state = state(dir.path());
        let (device, token) = signed_in(&state, 4);
        let (stop, _) = tokio::sync::watch::channel(false);
        crate::server::control::serve(dir.path(), state.clone(), stop.clone()).unwrap();
        let script = dir.path().join("signer");
        let test = std::env::current_exe().unwrap();
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\n{ARGS}=\"$*\" exec {} --ignored --nocapture --exact \
                 server::tests::signing::as_git_runs_it\n",
                test.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let computer = Self {
            dir,
            state,
            token,
            device,
            key: SigningKey::from_slice(&[9; 32]).unwrap(),
            _stop: stop,
        };
        std::fs::create_dir_all(computer.repo().join("src/deep")).unwrap();
        assert!(
            computer
                .git(&["init", "-q", "-b", "main"])
                .status()
                .unwrap()
                .success()
        );
        std::fs::write(computer.repo().join("src/deep/a.txt"), "a").unwrap();
        std::fs::write(computer.repo().join("src/b.txt"), "b").unwrap();
        assert!(computer.git(&["add", "."]).status().unwrap().success());
        computer
    }

    fn repo(&self) -> PathBuf {
        self.dir.path().join("repo")
    }

    fn git(&self, args: &[&str]) -> Command {
        let mut command = new_command("git");
        command
            .args(args)
            .current_dir(self.repo())
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", self.dir.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(helper::STATE_ENV, self.dir.path())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for who in ["AUTHOR", "COMMITTER"] {
            command
                .env(format!("GIT_{who}_NAME"), "A Person")
                .env(format!("GIT_{who}_EMAIL"), "a@example.com");
        }
        let ours = format!(
            "'gpg.format=ssh' 'gpg.ssh.program={}'",
            self.dir.path().join("signer").display()
        );
        command
            .env(
                "GIT_CONFIG_PARAMETERS",
                format!("'commit.gpgSign=true' {ours} 'user.signingKey=key::ssh-none AAAA'"),
            )
            .env(helper::CONFIG_ENV, ours);
        command
    }

    fn without_key(&self) -> String {
        format!(
            "'commit.gpgSign=true' 'gpg.format=ssh' 'gpg.ssh.program={}'",
            self.dir.path().join("signer").display()
        )
    }

    fn text(&self, args: &[&str]) -> String {
        let output = self.git(args).output().unwrap();
        String::from_utf8(output.stdout).unwrap()
    }

    async fn call(&self, mut request: Request<Body>) -> (StatusCode, String) {
        request.headers_mut().insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {}", self.token)).unwrap(),
        );
        let (status, _, body) = send(&self.state, request).await;
        (status, body)
    }

    async fn enroll(&self) {
        let point = self.key.verifying_key().to_sec1_point(false);
        let key = URL_SAFE_NO_PAD.encode(point.as_bytes());
        let mut request = post(
            "/api/v2/signing/key",
            serde_json::to_value(Enrollment { key }).unwrap(),
        );
        *request.method_mut() = axum::http::Method::PUT;
        assert_eq!(
            self.call(request).await,
            (StatusCode::OK, r#"{"enrolled":true}"#.to_owned())
        );
    }

    async fn requests(&self) -> Requests {
        let request = Request::get("/api/v2/signing/requests")
            .body(Body::empty())
            .unwrap();
        let (status, body) = self.call(request).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        serde_json::from_str(&body).unwrap()
    }

    async fn waiting(&self) -> crate::control::signing::Request {
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                if let Some(request) = self.requests().await.requests.pop() {
                    return request;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap()
    }

    async fn decide(&self, id: &str, decision: Decision) -> String {
        let (status, body) = self
            .call(post(
                &format!("/api/v2/signing/requests/{id}"),
                serde_json::to_value(decision).unwrap(),
            ))
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        body["outcome"].as_str().unwrap().to_owned()
    }

    fn signature(&self, key: &SigningKey, object: &str) -> Decision {
        let object = STANDARD.decode(object).unwrap();
        let signature: Signature = key.sign(&sshsig::signed_data(&object));
        Decision::Sign {
            signature: URL_SAFE_NO_PAD.encode(signature.to_bytes()),
        }
    }

    fn submit(&self, text: &str) -> Answer {
        crate::signing::answer(
            &self.state,
            Ask::Submit(Box::new(Submission {
                object: STANDARD.encode(text),
                ..Submission::default()
            })),
        )
    }
}

async fn finish(child: std::process::Child) -> Output {
    tokio::task::spawn_blocking(move || child.wait_with_output().unwrap())
        .await
        .unwrap()
}

fn commit_text(subject: &str) -> String {
    let person = "A <a@example.com> 1765200000 +0000";
    format!(
        "tree 4b825dc642cb6eb9a060e54bf8d69288fbee4904\nauthor {person}\ncommitter {person}\n\n{subject}\n"
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_commit_gets_the_phones_signature() {
    let computer = Computer::new();
    computer.enroll().await;
    let commit = computer
        .git(&["commit", "-q", "-m", "feat: one"])
        .spawn()
        .unwrap();
    let request = computer.waiting().await;
    assert_eq!(request.branch.as_deref(), Some("main"));
    assert_eq!(request.repository.as_deref(), Some("repo"));
    // The root, `src`, and `src/deep`: enough to list both files.
    assert_eq!(request.proof.len(), 3);
    assert!(request.proof.iter().all(|one| one.kind == "tree"));
    assert!(request.remaining_ms > 9 * 60 * 1000);
    // Neither another key nor another object passes.
    let stranger = SigningKey::from_slice(&[7; 32]).unwrap();
    for bad in [
        computer.signature(&stranger, &request.object),
        computer.signature(&computer.key, &STANDARD.encode(commit_text("x"))),
        Decision::Sign {
            signature: "AAAA".into(),
        },
    ] {
        assert_eq!(computer.decide(&request.id, bad).await, "unverified");
    }
    let good = computer.signature(&computer.key, &request.object);
    assert_eq!(computer.decide(&request.id, good.clone()).await, "signed");
    assert_eq!(computer.decide(&request.id, good).await, "gone");
    let output = finish(commit).await;
    assert!(output.status.success(), "{output:?}");

    // OpenSSH itself agrees.
    let allowed = computer.dir.path().join("allowed");
    let key = sshsig::public_key(computer.key.verifying_key());
    std::fs::write(&allowed, format!("a@example.com {key}\n")).unwrap();
    let verified = computer
        .git(&[
            "-c",
            "gpg.ssh.program=ssh-keygen",
            "-c",
            &format!("gpg.ssh.allowedSignersFile={}", allowed.display()),
            "verify-commit",
            "HEAD",
        ])
        .output()
        .unwrap();
    assert!(verified.status.success(), "{verified:?}");

    // A second commit sends its parent and only the trees that changed.
    std::fs::write(computer.repo().join("src/b.txt"), "c").unwrap();
    let commit = computer
        .git(&["commit", "-qam", "feat: two"])
        .spawn()
        .unwrap();
    let request = computer.waiting().await;
    let kinds: Vec<&str> = request.proof.iter().map(|one| one.kind.as_str()).collect();
    assert_eq!(kinds, ["commit", "tree", "tree", "tree", "tree"]);
    assert_eq!(computer.decide(&request.id, Decision::Deny).await, "denied");
    let output = finish(commit).await;
    assert!(!output.status.success());
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(said.contains("denied on a paired device"), "{said}");
    assert_eq!(computer.text(&["log", "--format=%s"]).trim(), "feat: one");
}

/// What iOS reads and signs, checked there too: set `UPDATE_FIXTURES` to
/// write it anew.
#[tokio::test(flavor = "multi_thread")]
async fn phones_read_the_same_example() {
    let computer = Computer::new();
    computer.enroll().await;
    let repo = computer.repo();
    let run = |args: &[&str]| {
        let status = computer
            .git(args)
            .env("GIT_AUTHOR_DATE", "1765200000 +0100")
            .env("GIT_COMMITTER_DATE", "1765200000 +0100")
            .status()
            .unwrap();
        assert!(status.success());
    };
    run(&["commit", "-q", "--no-gpg-sign", "-m", "one"]);
    std::fs::write(repo.join("src/b.txt"), "changed").unwrap();
    std::fs::remove_file(repo.join("src/deep/a.txt")).unwrap();
    std::fs::create_dir(repo.join("new")).unwrap();
    std::fs::write(repo.join("new/c.txt"), "c").unwrap();
    run(&["add", "-A"]);
    let commit = computer
        .git(&["commit", "-q", "-m", "fix: two\n\nWhy it changed."])
        .env("GIT_AUTHOR_DATE", "1765200060 +0100")
        .env("GIT_COMMITTER_DATE", "1765200060 +0100")
        .spawn()
        .unwrap();
    let mut request = computer.waiting().await;
    let Decision::Sign { signature } = computer.signature(&computer.key, &request.object) else {
        unreachable!();
    };
    computer.decide(&request.id, Decision::Deny).await;
    finish(commit).await;
    request.id = "8f14e45fceea467a9b1c2d3e4f506172".into();
    request.folder = "/home/user/code/app".into();
    request.repository = Some("org/app".into());
    request.computer = "Studio".into();
    request.remaining_ms = 522_000;
    let object = STANDARD.decode(&request.object).unwrap();
    let point = computer.key.verifying_key().to_sec1_point(false);
    let example = serde_json::json!({
        "comment": "A commit as a computer asks a phone to sign it (docs/remote-signing-plan.md). \
                    Test values only. Written by the daemon's tests.",
        "response": Requests {
            key: Some(URL_SAFE_NO_PAD.encode(point.as_bytes())),
            requests: vec![request],
        },
        "files": ["A new/c.txt", "M src/b.txt", "D src/deep/a.txt"],
        "signed_data": STANDARD.encode(sshsig::signed_data(&object)),
        "public_key": sshsig::public_key(computer.key.verifying_key()),
        "decisions": [Decision::Deny, Decision::Sign { signature }],
    });
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/signing/v1.json");
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let text = serde_json::to_string_pretty(&example).unwrap();
        std::fs::write(&file, text + "\n").unwrap();
    }
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved, example);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_killed_git_takes_its_request_with_it() {
    let computer = Computer::new();
    computer.enroll().await;
    let mut commit = computer
        .git(&["commit", "-q", "-m", "feat: one"])
        .spawn()
        .unwrap();
    computer.waiting().await;
    commit.kill().unwrap();
    commit.wait().unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        while !computer.requests().await.requests.is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn silence_leaves_a_commit_unsigned_and_the_next_ones_at_once() {
    let computer = Computer::new();
    computer.enroll().await;
    let Answer::Pending { id } = computer.submit(&commit_text("one")) else {
        panic!("not asked");
    };
    computer
        .state
        .signing
        .age(&id, crate::control::signing::PATIENCE);
    let wait = Ask::Wait { id: id.clone() };
    assert_eq!(
        crate::signing::answer(&computer.state, wait),
        Answer::Expired
    );
    // Late: the commit is made already.
    let late = computer.signature(&computer.key, &STANDARD.encode(commit_text("one")));
    // A phone that answers is there again, so the next commit asks.
    assert_eq!(computer.submit(&commit_text("two")), Answer::Expired);
    assert_eq!(computer.decide(&id, late).await, "gone");
    let Answer::Pending { id } = computer.submit(&commit_text("three")) else {
        panic!("not asked");
    };
    crate::signing::answer(&computer.state, Ask::Withdraw { id });

    // And the real Git writes one with no signature, and says so.
    computer.state.signing.set_away();
    let output = finish(
        computer
            .git(&["commit", "-m", "feat: one"])
            .spawn()
            .unwrap(),
    )
    .await;
    assert!(output.status.success(), "{output:?}");
    assert!(
        !computer
            .text(&["cat-file", "commit", "HEAD"])
            .contains("gpgsig")
    );
    // Nothing signs a tag for want of an answer.
    computer.state.signing.set_away();
    let tag = computer
        .git(&["tag", "-s", "v1", "-m", "One"])
        .spawn()
        .unwrap();
    let request = computer.waiting().await;
    assert_eq!(computer.decide(&request.id, Decision::Deny).await, "denied");
    assert!(!finish(tag).await.status.success());
}

#[tokio::test(flavor = "multi_thread")]
async fn only_enrolled_paired_phones_are_asked_and_only_commits() {
    let computer = Computer::new();
    assert_eq!(computer.submit(&commit_text("one")), Answer::Off);
    assert_eq!(computer.requests().await, Requests::default());
    computer.enroll().await;
    assert!(computer.dir.path().join("signing/keys.json").exists());
    assert_eq!(computer.submit("not a commit"), Answer::Refused);
    for _ in 0..8 {
        assert!(matches!(
            computer.submit(&commit_text("one")),
            Answer::Pending { .. }
        ));
    }
    assert_eq!(computer.submit(&commit_text("one")), Answer::Busy);
    // Read back after a restart; gone with the pairing.
    let again = crate::signing::Signing::new(computer.dir.path());
    assert!(again.knows(&computer.device));
    computer.state.auth().revoke(&computer.device).unwrap();
    assert_eq!(computer.submit(&commit_text("one")), Answer::Off);
    assert!(!computer.dir.path().join("signing/keys.json").exists());
}

/// With no device, the person's own settings sign.
#[tokio::test(flavor = "multi_thread")]
async fn without_a_device_git_signs_as_it_would() {
    let computer = Computer::new();
    let key = computer.dir.path().join("own");
    let made = new_command("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(&key)
        .status()
        .unwrap();
    assert!(made.success());
    config(computer.dir.path(), &key);
    let output = computer
        .git(&["commit", "-q", "-m", "feat: one"])
        // A key given here would win over the one in the settings file.
        .env("GIT_CONFIG_PARAMETERS", computer.without_key())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let commit = computer.text(&["cat-file", "commit", "HEAD"]);
    assert!(commit.contains("gpgsig -----BEGIN SSH SIGNATURE-----"));
}

fn config(home: &Path, key: &Path) {
    std::fs::write(
        home.join(".gitconfig"),
        format!(
            "[gpg]\n\tformat = ssh\n[user]\n\tsigningKey = {}.pub\n",
            key.display()
        ),
    )
    .unwrap();
}
