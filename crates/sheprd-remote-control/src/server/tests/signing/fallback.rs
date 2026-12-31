//! Commits no device signs: the person's own signing program does, as it
//! would without Sheprd.

use super::{Computer, commit_text, finish, post};
use crate::control::signing::{Answer, Ask};
use axum::http::StatusCode;
use sheprd_client::new_command;
use std::os::unix::fs::PermissionsExt as _;

fn settings(computer: &Computer, text: &str) {
    std::fs::write(computer.dir.path().join(".gitconfig"), text).unwrap();
}

/// A signing program that writes its name and arguments as the signature.
fn program(computer: &Computer, name: &str) -> String {
    let file = computer.dir.path().join(name);
    let script = format!("#!/bin/sh\ncat >/dev/null\necho \"{name} $*\"\n");
    std::fs::write(&file, script).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    file.display().to_string()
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
    settings(
        &computer,
        &format!(
            "[gpg]\n\tformat = ssh\n[user]\n\tsigningKey = {}.pub\n",
            key.display()
        ),
    );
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

/// Each format runs the program Git itself would.
#[tokio::test(flavor = "multi_thread")]
async fn without_a_device_each_format_keeps_its_own_program() {
    let computer = Computer::new();
    let [gpg, openpgp, x509] =
        ["a-gpg", "a-openpgp", "a-x509"].map(|name| program(&computer, name));
    let both = format!("[gpg]\n\tprogram = {gpg}\n[gpg \"openpgp\"]\n\tprogram = {openpgp}\n");
    let either = format!("[gpg \"openpgp\"]\n\tprogram = {openpgp}\n[gpg]\n\tprogram = {gpg}\n");
    let certificates = format!(
        "[gpg]\n\tformat = x509\n\tprogram = {gpg}\n[gpg \"x509\"]\n\tprogram = ~/a-x509\n"
    );
    assert!(x509.ends_with("/a-x509"));
    for (text, name) in [
        (format!("[gpg]\n\tprogram = {gpg}\n"), "a-gpg"),
        (both, "a-openpgp"),
        (either, "a-gpg"),
        (certificates, "a-x509"),
    ] {
        settings(&computer, &format!("{text}[user]\n\tsigningKey = ABCD\n"));
        let output = computer
            .git(&["commit", "-q", "--allow-empty", "-m", "feat: one"])
            .env("GIT_CONFIG_PARAMETERS", computer.without_key())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let commit = computer.text(&["cat-file", "commit", "HEAD"]);
        let signed = format!("gpgsig {name} --status-fd=2 -bsau ABCD\n");
        assert!(commit.contains(&signed), "{commit}");
    }
}

/// The last device leaving ends the wait: a commit under way is signed by
/// the person's own program rather than held for ten minutes.
#[tokio::test(flavor = "multi_thread")]
async fn the_last_key_forgotten_releases_what_waits() {
    let computer = Computer::new();
    computer.enroll().await;
    let gpg = program(&computer, "a-gpg");
    settings(
        &computer,
        &format!("[gpg]\n\tprogram = {gpg}\n[user]\n\tsigningKey = ABCD\n"),
    );
    let commit = computer
        .git(&["commit", "-q", "-m", "feat: one"])
        .env("GIT_CONFIG_PARAMETERS", computer.without_key())
        .spawn()
        .unwrap();
    computer.waiting().await;
    crate::signing::forget(&computer.state, &computer.device).unwrap();
    let output = tokio::time::timeout(std::time::Duration::from_secs(20), finish(commit))
        .await
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let commit = computer.text(&["cat-file", "commit", "HEAD"]);
    assert!(commit.contains("gpgsig a-gpg "), "{commit}");
}

/// So does unpairing it, which tells signing nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_last_device_unpaired_releases_what_waits() {
    let computer = Computer::new();
    computer.enroll().await;
    let Answer::Pending { id } = computer.submit(&commit_text("one")) else {
        panic!("not asked");
    };
    computer.state.auth().revoke(&computer.device).unwrap();
    let wait = Ask::Wait { id };
    assert_eq!(crate::signing::answer(&computer.state, wait), Answer::Off);
}

/// Nor is a tag made when the person's own program fails, having begun a
/// signature, with a newer Git than the one asking first in `PATH`.
#[tokio::test(flavor = "multi_thread")]
async fn a_tag_the_persons_own_program_fails_to_sign_is_not_made() {
    let computer = Computer::new();
    let commit = computer
        .git(&["commit", "-q", "--no-gpg-sign", "-m", "feat: one"])
        .status()
        .unwrap();
    assert!(commit.success());
    let script = |name: &str, text: &str| {
        let file = computer.dir.path().join(name);
        std::fs::write(&file, format!("#!/bin/sh\n{text}\n")).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        file
    };
    let signer = script("fails", "for last; do :; done\n: > \"$last.sig\"\nexit 1");
    settings(
        &computer,
        &format!(
            "[gpg]\n\tformat = ssh\n[gpg \"ssh\"]\n\tprogram = {}\n[user]\n\tsigningKey = key::ssh-x AAAA\n",
            signer.display()
        ),
    );
    std::fs::create_dir(computer.dir.path().join("newer")).unwrap();
    script("newer/git", "echo git version 9.9.9");
    let path = std::env::var_os("PATH").unwrap();
    let asking = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    let first = std::iter::once(computer.dir.path().join("newer"));
    let newer = std::env::join_paths(first.chain(std::env::split_paths(&path))).unwrap();
    let output = computer
        .run(asking, &["tag", "-s", "v1", "-m", "One"])
        .env("PATH", newer)
        .env("GIT_CONFIG_PARAMETERS", computer.without_key())
        .output()
        .unwrap();
    assert!(!output.status.success(), "{output:?}");
    assert_eq!(computer.text(&["tag", "--list"]), "");
}

/// Where the agents' key exists but this computer cannot protect it, a
/// commit goes unsigned rather than to the person's own program, which may
/// wait for a hardware key; a tag is refused. Once the key is removed, so
/// does a commit only Sheprd wanted signed.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_kept_elsewhere_leaves_commits_unsigned() {
    use sheprd_client::{
        commit_key,
        link::ops::{CommitKeyHeld, HeldKey},
        private_file,
    };
    let computer = Computer::new();
    settings(
        &computer,
        "[gpg]\n\tprogram = false\n[user]\n\tsigningKey = ABCD\n",
    );
    let record = computer.dir.path().join("signing").join(commit_key::RECORD);
    private_file::prepare(&record).unwrap();
    let ours = format!("{} 'commit.gpgSign=true'", computer.without_key());
    let git = |args: &[&str]| {
        computer
            .git(args)
            .env("SHEPRD_SIGNING_CONFIG", &ours)
            .env("GIT_CONFIG_PARAMETERS", &ours)
            .output()
            .unwrap()
    };
    for public in [Some("ssh-ed25519 AAAA agents".to_owned()), None] {
        let known = public.is_some();
        let held = CommitKeyHeld {
            updated_ms: 1,
            key: public.map_or(HeldKey::NONE, |public| HeldKey::Known { public }),
            mode: Default::default(),
        };
        std::fs::write(&record, serde_json::to_vec(&held).unwrap()).unwrap();
        let output = git(&["commit", "-q", "--allow-empty", "-m", "feat: one"]);
        assert!(output.status.success(), "{output:?}");
        let commit = computer.text(&["cat-file", "commit", "HEAD"]);
        assert!(!commit.contains("gpgsig"), "{commit}");
        if known {
            let output = git(&["tag", "-s", "v1", "-m", "One"]);
            assert!(!output.status.success(), "{output:?}");
            assert_eq!(computer.text(&["tag", "--list"]), "");
        }
    }
}

/// Sheprd's wish to have every commit signed gives way to a repository that
/// says not to, which no device is asked about either.
#[tokio::test(flavor = "multi_thread")]
async fn a_repository_that_declines_signatures_gets_none() {
    let computer = Computer::new();
    computer.enroll().await;
    computer.text(&["config", "commit.gpgSign", "no"]);
    computer.text(&["config", "user.signingKey", "key::ssh-x AAAA"]);
    let ours = format!("{} 'commit.gpgSign=true'", computer.without_key());
    let commit = computer
        .git(&["commit", "-q", "-m", "feat: one"])
        .env("SHEPRD_SIGNING_CONFIG", &ours)
        .env("GIT_CONFIG_PARAMETERS", &ours)
        .spawn()
        .unwrap();
    let output = tokio::time::timeout(std::time::Duration::from_secs(20), finish(commit))
        .await
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let commit = computer.text(&["cat-file", "commit", "HEAD"]);
    assert!(!commit.contains("gpgsig"), "{commit}");
}

/// A phone reads the shared key and changes the choice, never the key. Only
/// the record is touched: removing one would reach this computer's keychain.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_reads_the_shared_key_and_chooses() {
    use crate::control::signing::Shared;
    use sheprd_client::link::ops::Approval;
    let computer = Computer::new();
    let shared = |method, body: Option<serde_json::Value>| {
        let mut request = post("/api/v2/signing/shared", body.unwrap_or_default());
        *request.method_mut() = method;
        computer.call(request)
    };
    let read = |(status, body): (StatusCode, String)| {
        assert_eq!(status, StatusCode::OK, "{body}");
        serde_json::from_str::<Shared>(&body).unwrap()
    };
    let none = read(shared(axum::http::Method::GET, None).await);
    assert_eq!(none, Shared::default());
    let choice = |approval, at| Some(serde_json::json!({ "approval": approval, "updated_ms": at }));
    let put = axum::http::Method::PUT;
    let chosen = read(shared(put.clone(), choice("ask", 9)).await);
    assert_eq!(chosen.mode.approval, Approval::Ask);
    let stale = read(shared(put, choice("at_once", 8)).await);
    assert_eq!(
        stale.mode.approval,
        Approval::Ask,
        "an earlier choice loses"
    );
    assert!(!stale.holds);

    let phone = read(shared(axum::http::Method::PUT, choice("phone", 10)).await);
    assert_eq!(
        (phone.mode.approval, phone.signers),
        (Approval::Phone, vec![])
    );
    computer.enroll().await;
    let signs = read(shared(axum::http::Method::GET, None).await);
    assert_eq!(signs.signers.len(), 1);

    // A removal says which key it means.
    let delete = axum::http::Method::DELETE;
    let (status, _) = shared(delete.clone(), None).await;
    assert!(status.is_client_error(), "{status}");
    let named = serde_json::json!({ "key": "not a key" });
    let (status, _) = shared(delete, Some(named)).await;
    assert!(status.is_client_error() || status.is_server_error());
}
