#![allow(clippy::unwrap_used)]

use super::*;

mod routes;

#[core::prelude::v1::test]
fn the_answer_names_known_agents_in_table_order() {
    assert_eq!(
        parse(b"opencode\nteleporter\n codex \n\nopencode\n"),
        [Agent::Codex, Agent::Opencode]
    );
    assert!(parse(b"").is_empty());
}

#[core::prelude::v1::test]
fn a_host_is_asked_again_only_once_its_answer_is_old() {
    let mut harnesses = Harnesses::default();
    let now = Instant::now();
    assert!(harnesses.begin("e1", LOCAL_REFRESH, now));
    assert!(
        !harnesses.begin("e1", LOCAL_REFRESH, now),
        "one ask at a time"
    );
    harnesses.finish("e1", Some(HostAgents::from_agents([Agent::Gemini])));
    assert_eq!(harnesses.agents("e1"), Some(&[Agent::Gemini][..]));
    assert!(!harnesses.begin("e1", LOCAL_REFRESH, now + Duration::from_secs(1)));
    assert!(harnesses.begin("e1", LOCAL_REFRESH, now + LOCAL_REFRESH));
    // A failed ask keeps the last answer.
    harnesses.finish("e1", None);
    assert_eq!(harnesses.agents("e1"), Some(&[Agent::Gemini][..]));
    assert_eq!(harnesses.agents("e2"), None);
}

#[core::prelude::v1::test]
fn deferred_local_probe_tracks_probing_and_preserves_force() {
    let mut harnesses = Harnesses::default();
    let rev0 = harnesses.revision();
    harnesses.defer_local("local".into(), false);
    assert!(harnesses.is_probing("local"));
    assert!(!harnesses.is_probing("remote"));
    assert_ne!(harnesses.revision(), rev0);

    // A forced refresh while waiting upgrades force; a later non-forced request keeps it.
    harnesses.defer_local("local".into(), true);
    harnesses.defer_local("local".into(), false);
    assert_eq!(
        harnesses.take_deferred_local(),
        Some(("local".into(), true))
    );
    assert!(!harnesses.is_probing("local"));

    // Missing program clears any deferred local probe and bumps revision.
    harnesses.defer_local("local".into(), false);
    let rev1 = harnesses.revision();
    harnesses.clear_deferred_local();
    assert!(!harnesses.is_probing("local"));
    assert_ne!(harnesses.revision(), rev1);
}

#[core::prelude::v1::test]
fn a_save_during_agent_discovery_discards_the_old_inventory_and_refreshes_once() {
    let mut hosts = Harnesses::default();
    let now = Instant::now();
    assert!(hosts.begin("local", LOCAL_REFRESH, now));
    for _ in 0..2 {
        assert!(!hosts.begin("local", Duration::ZERO, now));
    }
    assert!(hosts.finish("local", Some(HostAgents::from_agents([Agent::Claude]))));
    assert!(hosts.agents("local").is_none());
    assert!(hosts.begin("local", Duration::ZERO, now));
    assert!(!hosts.finish("local", Some(HostAgents::from_agents([Agent::Moltis]))));
    assert_eq!(hosts.agents("local"), Some([Agent::Moltis].as_slice()));
}

#[cfg(unix)]
#[core::prelude::v1::test]
fn desktop_inventory_sets_its_profile_locally_and_inside_the_ssh_script() {
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join(".herdr/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let program = bin.join("sheprd-acp");
    crate::test_executable::write(
        &program,
        r#"#!/bin/sh
printf '%s %s' "$SHEPRD_PROVIDER_PROFILE" "$*"
"#,
        0o700,
    )
    .unwrap();
    let probe = Probing::Local(program);
    for args in ["agents --json", "agents"] {
        let expected = format!("sheprd {args}");
        assert_eq!(probe.run_args(args).unwrap(), expected.as_bytes());
        let result = sheprd_client::new_command("/bin/sh")
            .env_clear()
            .env("HOME", root.path())
            .env("PATH", "/usr/bin:/bin")
            .env(PROFILE_ENV, "simple")
            .arg("-c")
            .arg(inventory_script(args))
            .output()
            .unwrap();
        assert!(result.status.success());
        assert_eq!(result.stdout, expected.as_bytes());
    }
}
