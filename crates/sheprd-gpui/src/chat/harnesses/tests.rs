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
