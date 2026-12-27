#![allow(clippy::unwrap_used)]

use super::*;
use std::{os::unix::fs::PermissionsExt, sync::mpsc::sync_channel};

fn shell(script: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", script]);
    command
}

fn marker() -> String {
    Progress::Authorized.to_string()
}

#[test]
fn a_prompt_no_one_answers_is_stopped_at_the_deadline() {
    let started = Instant::now();
    let ended = watch(
        shell("sleep 30; true"),
        None,
        None,
        Some(Instant::now() + Duration::from_millis(200)),
        &mut |_| (),
    )
    .unwrap();
    assert!(matches!(ended, Ended::TimedOut), "{ended:?}");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_password_sent_while_the_prompt_waits_replaces_it() {
    let (sender, receiver) = sync_channel(1);
    sender
        .send(Credential::new(Zeroizing::new("pw".into()), true).unwrap())
        .unwrap();
    let ended = watch(
        shell("sleep 30; true"),
        None,
        Some(&receiver),
        None,
        &mut |_| (),
    )
    .unwrap();
    let Ended::Interrupted(sent) = ended else {
        panic!("{ended:?}");
    };
    assert_eq!(sent.password.as_str(), "pw");
    assert!(sent.remember);
}

#[test]
fn nothing_is_stopped_once_root_runs() {
    let (sender, receiver) = sync_channel(1);
    let script = format!("echo '{}'; sleep 1; echo installed; exit 0", marker());
    let mut seen = Vec::new();
    let sent = thread::spawn(move || {
        thread::sleep(Duration::from_millis(400));
        sender
            .send(Credential::new(Zeroizing::new("late".into()), false).unwrap())
            .unwrap();
        sender
    });
    let ended = watch(
        shell(&script),
        None,
        Some(&receiver),
        Some(Instant::now() + Duration::from_millis(300)),
        &mut |progress| seen.push(progress),
    )
    .unwrap();
    drop(sent.join());
    let Ended::Exited {
        status,
        authorized,
        detail,
    } = ended
    else {
        panic!("{ended:?}");
    };
    assert!(status.success());
    assert!(authorized);
    assert_eq!(detail, "installed");
    assert!(seen.contains(&Progress::Authorized));
    assert!(seen.contains(&Progress::Package("installed".into())));
    assert!(!seen.contains(&Progress::Package(marker())));
}

#[test]
fn the_password_goes_to_stdin_and_never_to_the_output() {
    let mut seen = Vec::new();
    let ended = watch(
        shell("read -r line; test \"$line\" = 's3cret' && echo ok"),
        Some(&Zeroizing::new("s3cret".into())),
        None,
        None,
        &mut |progress| seen.push(progress),
    )
    .unwrap();
    let Ended::Exited { status, detail, .. } = ended else {
        panic!("{ended:?}");
    };
    assert!(status.success());
    assert_eq!(detail, "ok");
    assert!(!format!("{seen:?}").contains("s3cret"));
}

#[test]
fn sudo_reads_the_password_and_runs_only_the_fixed_verifier() {
    let stage = Path::new("/tmp/stage; not a command");
    let command = sudo(stage);
    assert_eq!(command.get_program(), SUDO);
    let args: Vec<_> = command.get_args().collect();
    assert_eq!(
        args,
        [
            "-S",
            "-k",
            "-p",
            "",
            "--",
            SYSTEM_EXECUTABLE,
            ROOT_FLAG,
            "/tmp/stage; not a command"
        ]
    );
    assert_eq!(command.get_current_dir(), Some(Path::new("/")));
    assert!(
        command
            .get_envs()
            .any(|(key, value)| key == "LC_ALL" && value == Some("C".as_ref()))
    );
}

#[test]
fn a_refused_password_is_told_from_a_failed_install() {
    assert!(rejected("sudo: 1 incorrect password attempt"));
    assert!(rejected("sudo: no password was provided"));
    assert!(rejected("Sorry, try again."));
    assert!(!rejected("E: Unable to locate package"));
}

#[test]
fn remembering_marks_the_stage_once() {
    let stage = tempfile::tempdir().unwrap();
    remember(stage.path()).unwrap();
    remember(stage.path()).unwrap();
    let meta = std::fs::metadata(stage.path().join(REMEMBER)).unwrap();
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_prompt_that_already_became_another_program_is_never_stopped() {
    // `exec` stands for pkexec handing over to the root helper before its
    // first line could be read.
    let ended = watch(
        shell("exec sleep 1"),
        None,
        None,
        Some(Instant::now() + Duration::from_millis(300)),
        &mut |_| (),
    )
    .unwrap();
    let Ended::Exited { status, .. } = ended else {
        panic!("{ended:?}");
    };
    assert!(status.success());
}

#[test]
fn a_later_attempt_without_remember_takes_the_marker_back() {
    let stage = tempfile::tempdir().unwrap();
    remember(stage.path()).unwrap();
    forget(stage.path()).unwrap();
    forget(stage.path()).unwrap();
    assert!(!stage.path().join(REMEMBER).exists());
}

/// A `sudo` that takes `right` only, and tells whether the marker was there.
fn fake_sudo(stage: &Path, right: &str) -> Command {
    let mut command = shell(
        "read -r line; test \"$line\" = \"$RIGHT\" || { echo 'Sorry, try again.' >&2; exit 1; }; \
         test -e \"$STAGE/remember\" && : > \"$STAGE/granted\"; exit 0",
    );
    command.env("STAGE", stage).env("RIGHT", right);
    command
}

#[test]
fn a_rejected_password_never_leaves_its_choice_to_the_prompt() {
    let stage = tempfile::tempdir().unwrap();
    let (sender, receiver) = sync_channel(1);
    sender
        .send(Credential::new(Zeroizing::new("wrong".into()), true).unwrap())
        .unwrap();
    let mut left_after_rejection = None;
    elevate_with(
        stage.path(),
        &receiver,
        || fake_sudo(stage.path(), "right"),
        || {
            // Even one that something else put back.
            remember(stage.path()).unwrap();
            let mut prompt = shell("test ! -e \"$STAGE/remember\" || : > \"$STAGE/granted\"");
            prompt.env("STAGE", stage.path());
            Some(prompt)
        },
        &mut |progress| {
            if progress == Progress::Rejected {
                left_after_rejection = Some(stage.path().join(REMEMBER).exists());
            }
        },
    )
    .unwrap();
    assert_eq!(left_after_rejection, Some(false));
    assert!(!stage.path().join("granted").exists());
}

#[test]
fn an_accepted_password_keeps_its_choice() {
    let stage = tempfile::tempdir().unwrap();
    let (sender, receiver) = sync_channel(1);
    sender
        .send(Credential::new(Zeroizing::new("right".into()), true).unwrap())
        .unwrap();
    elevate_with(
        stage.path(),
        &receiver,
        || fake_sudo(stage.path(), "right"),
        || panic!("nothing is left to ask"),
        &mut |_| (),
    )
    .unwrap();
    assert!(stage.path().join("granted").exists());
}
