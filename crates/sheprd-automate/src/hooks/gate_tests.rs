#![allow(clippy::unwrap_used)]

use super::*;
use sheprd_automation::webhook::{Filter, FilterOp};

const TOKEN: &str = "ttttttttttttttttttttttttttttttttttttttttttt";
const SECRET: &str = "s3cret";

fn gate(verify: Verify) -> Gate {
    let registry = Arc::new(Registry::default());
    registry.replace(HashMap::from([(
        TOKEN.to_owned(),
        Arc::new(Entry {
            path: "/s/ci.luau".into(),
            approved: "hash".into(),
            trigger: 0,
            name: "main-ci".into(),
            secret: SECRET.into(),
            webhook: Webhook {
                verify,
                repo: Some("org/app".into()),
                events: vec!["workflow_run".into()],
                from_github: false,
                filters: vec![Filter {
                    path: "body.action".into(),
                    op: FilterOp::Equals,
                    values: vec!["completed".into()],
                }],
                max_age: None,
                coalesce: None,
            },
        }),
    )]));
    Gate::new(registry)
}

fn sign(body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(SECRET.as_bytes()).unwrap();
    mac.update(body);
    let bytes = mac.finalize().into_bytes();
    format!(
        "sha256={}",
        bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()
    )
}

fn delivery(event: &str, id: &str, signature: Option<String>) -> Delivery {
    let mut headers = vec![
        ("Content-Type".to_owned(), "application/json".to_owned()),
        ("X-GitHub-Event".to_owned(), event.to_owned()),
        ("X-GitHub-Delivery".to_owned(), id.to_owned()),
    ];
    if let Some(signature) = signature {
        headers.push(("X-Hub-Signature-256".to_owned(), signature));
    }
    Delivery {
        token: TOKEN.to_owned(),
        headers,
        query: None,
        sender: None,
        received_at: 1_000,
    }
}

const COMPLETED: &[u8] = br#"{"action":"completed","workflow_run":{"head_sha":"abc"}}"#;

#[test]
fn a_signed_delivery_the_trigger_takes_fires_once() {
    let mut gate = gate(Verify::Github);
    let signed = delivery("workflow_run", "d1", Some(sign(COMPLETED)));
    let Outcome::Fire(fired) = gate.decide(&signed, COMPLETED) else {
        panic!("not fired");
    };
    assert_eq!(fired.path, "/s/ci.luau");
    assert_eq!(fired.hook.name, "main-ci");
    assert_eq!(fired.hook.event, "workflow_run");
    assert_eq!(fired.hook.delivery, "d1");
    assert!(
        fired
            .hook
            .get("{hook.body.workflow_run.head_sha}")
            .unwrap()
            .contains(">abc<")
    );
    // GitHub redelivers with the same id: taken, not run again.
    assert_eq!(gate.decide(&signed, COMPLETED), Outcome::Answer(200));
    // Unless the daemon could not take it the first time.
    gate.forget("/s/ci.luau", "main-ci", "d1");
    assert!(matches!(gate.decide(&signed, COMPLETED), Outcome::Fire(_)));
}

#[test]
fn unknown_unsigned_and_forged_deliveries_are_refused() {
    let mut gate = gate(Verify::Github);
    let mut unknown = delivery("workflow_run", "d", Some(sign(COMPLETED)));
    unknown.token = "u".repeat(43);
    assert_eq!(gate.decide(&unknown, COMPLETED), Outcome::Answer(404));
    let unsigned = delivery("workflow_run", "d", None);
    assert_eq!(gate.decide(&unsigned, COMPLETED), Outcome::Answer(401));
    let forged = delivery("workflow_run", "d", Some(sign(b"{}")));
    assert_eq!(gate.decide(&forged, COMPLETED), Outcome::Answer(401));
    let short = delivery("workflow_run", "d", Some("sha256=00".into()));
    assert_eq!(gate.decide(&short, COMPLETED), Outcome::Answer(401));
    // Without a signature asked for, an unsigned one goes through.
    let mut open = self::gate(Verify::None);
    assert!(matches!(
        open.decide(&unsigned, COMPLETED),
        Outcome::Fire(_)
    ));
}

#[test]
fn pings_other_events_filters_and_forks_are_taken_but_run_nothing() {
    let mut gate = gate(Verify::Github);
    for (event, body) in [
        ("ping", &br#"{"zen":"hi"}"#[..]),
        ("push", COMPLETED),
        ("workflow_run", br#"{"action":"requested"}"#),
        (
            "workflow_run",
            br#"{"action":"completed","pull_request":{"base":{"repo":{"full_name":"org/app"}},"head":{"repo":{"full_name":"evil/app"}}}}"#,
        ),
    ] {
        let one = delivery(event, &format!("{event}{}", body.len()), Some(sign(body)));
        assert_eq!(gate.decide(&one, body), Outcome::Answer(200), "{event}");
    }
}

#[test]
fn one_hook_takes_60_deliveries_a_minute() {
    let mut gate = gate(Verify::Github);
    let body = br#"{"action":"requested"}"#;
    for n in 0..60 {
        let one = delivery("workflow_run", &n.to_string(), Some(sign(body)));
        assert_eq!(gate.decide(&one, body), Outcome::Answer(200));
    }
    let over = delivery("workflow_run", "61", Some(sign(body)));
    assert_eq!(gate.decide(&over, body), Outcome::Answer(429));
    let mut later = over.clone();
    later.received_at += 60;
    assert_eq!(gate.decide(&later, body), Outcome::Answer(200));
}

#[test]
fn a_form_encoded_github_payload_is_read() {
    let mut gate = gate(Verify::Github);
    let body = b"payload=%7B%22action%22%3A%22completed%22%7D";
    let mut one = delivery("workflow_run", "f", Some(sign(body)));
    for (id, kind) in [
        ("f", "application/x-www-form-urlencoded"),
        ("g", "Application/X-WWW-Form-Urlencoded; charset=utf-8"),
    ] {
        one.headers[0].1 = kind.into();
        one.headers[2].1 = id.into();
        assert!(
            matches!(gate.decide(&one, body), Outcome::Fire(_)),
            "{kind}"
        );
    }
}

fn gate_with(change: impl FnOnce(&mut Webhook)) -> Gate {
    let mut entry = Entry {
        path: "/s/ci.luau".into(),
        approved: "hash".into(),
        trigger: 0,
        name: "main-ci".into(),
        secret: SECRET.into(),
        webhook: Webhook {
            verify: Verify::Github,
            repo: None,
            events: Vec::new(),
            from_github: false,
            filters: Vec::new(),
            max_age: None,
            coalesce: None,
        },
    };
    change(&mut entry.webhook);
    let registry = Arc::new(Registry::default());
    registry.replace(HashMap::from([(TOKEN.to_owned(), Arc::new(entry))]));
    Gate::new(registry)
}

#[test]
fn an_event_older_than_max_age_runs_nothing() {
    let mut gate = gate_with(|hook| hook.max_age = Some(3_600));
    // received_at 1_000 is 1970-01-01T00:16:40Z.
    let old = br#"{"workflow_run":{"updated_at":"1969-12-31T23:00:00Z"}}"#;
    let fresh = br#"{"workflow_run":{"updated_at":"1970-01-01T00:10:00Z"}}"#;
    let one = delivery("workflow_run", "old", Some(sign(old)));
    assert_eq!(gate.decide(&one, old), Outcome::Answer(200));
    let one = delivery("workflow_run", "fresh", Some(sign(fresh)));
    assert!(matches!(gate.decide(&one, fresh), Outcome::Fire(_)));
    // Without a time in the body, arrival counts, which is now.
    let one = delivery("push", "none", Some(sign(b"{}")));
    assert!(matches!(gate.decide(&one, b"{}"), Outcome::Fire(_)));
}

#[test]
fn deliveries_are_logged_and_one_that_ran_does_not_run_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("state.db");
    let open = || gate_with(|_| {}).with_store(Store::open(&database).unwrap());
    let mut gate = open();
    let row = Store::open(&database)
        .unwrap()
        .hook("/s/ci.luau", "main-ci", 1)
        .unwrap();
    let delivery = |event, id, signed: bool| Delivery {
        token: row.token.clone(),
        ..delivery(event, id, signed.then(|| sign_with(&row.secret, b"{}")))
    };
    let one = delivery("push", "d1", true);
    let Outcome::Fire(fired) = gate.decide(&one, b"{}") else {
        panic!("not fired");
    };
    gate.fired(Sent::of(&fired, 2), 202);
    let unsigned = delivery("push", "d2", false);
    assert_eq!(gate.decide(&unsigned, b"{}"), Outcome::Answer(401));

    // A new daemon: its memory is empty, the log is not.
    let mut gate = open();
    assert_eq!(gate.decide(&one, b"{}"), Outcome::Answer(200));
    let store = Store::open(&database).unwrap();
    let log = store.deliveries("/s/ci.luau", "main-ci", 10).unwrap();
    let seen = log
        .iter()
        .map(|row| (row.delivery.as_str(), row.status, row.outcome.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        seen,
        [
            ("d1", 200, "duplicate"),
            ("d2", 401, "unsigned"),
            ("d1", 202, "fired")
        ]
    );
    // One the daemon could not take may come again.
    let two = delivery("push", "d3", true);
    let Outcome::Fire(fired) = gate.decide(&two, b"{}") else {
        panic!("not fired");
    };
    gate.fired(Sent::of(&fired, 2), 429);
    assert!(matches!(gate.decide(&two, b"{}"), Outcome::Fire(_)));
}

#[test]
fn the_log_keeps_the_last_hundred_deliveries_of_a_hook() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("state.db")).unwrap();
    for n in 0..120 {
        let row = DeliveryRow {
            about: Default::default(),
            delivery: n.to_string(),
            event: "push".into(),
            size: 2,
            received_at: 1_000 + n,
            status: 200,
            outcome: "filtered".into(),
        };
        store.record_delivery("/s", "h", &row).unwrap();
    }
    let rows = store.deliveries("/s", "h", 1_000).unwrap();
    assert_eq!(rows.len(), 100);
    assert_eq!(rows[0].delivery, "119");
    // A week later, older ones go too.
    let late = DeliveryRow {
        about: Default::default(),
        received_at: 1_000 + 7 * 86_400 + 110,
        ..rows[0].clone()
    };
    store.record_delivery("/s", "h", &late).unwrap();
    // 110..119 are within the week, beside the new one.
    assert_eq!(store.deliveries("/s", "h", 1_000).unwrap().len(), 11);
}

#[test]
fn a_from_github_trigger_takes_only_githubs_addresses() {
    let ranges = Arc::new(super::super::ranges::Ranges::default());
    let mut gate = gate_with(|hook| hook.from_github = true).with_ranges(ranges.clone());
    let mut one = delivery("push", "a", Some(sign(b"{}")));
    one.sender = Some("192.30.252.9:4242".into());
    // Ranges not fetched yet: a signed one is lost for now, to be asked for
    // again, and an unsigned one learns nothing.
    assert_eq!(gate.decide(&one, b"{}"), Outcome::Answer(503));
    let unsigned = delivery("push", "a", None);
    assert_eq!(gate.decide(&unsigned, b"{}"), Outcome::Answer(404));
    ranges.replace(vec![
        super::super::ranges::Cidr::parse("192.30.252.0/22").unwrap(),
    ]);
    assert!(matches!(gate.decide(&one, b"{}"), Outcome::Fire(_)));
    let mut stranger = delivery("push", "b", Some(sign(b"{}")));
    stranger.sender = Some("203.0.113.5:4242".into());
    assert_eq!(gate.decide(&stranger, b"{}"), Outcome::Answer(404));
}

#[test]
fn a_delivery_before_githubs_addresses_are_known_is_caught_up() {
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("state.db");
    let store = Store::open(&database).unwrap();
    let ranges = Arc::new(super::super::ranges::Ranges::default());
    let mut gate = gate_with(|hook| hook.from_github = true)
        .with_ranges(ranges.clone())
        .with_store(Store::open(&database).unwrap());
    let row = store.hook("/s/ci.luau", "main-ci", 1).unwrap();
    let mut early = Delivery {
        token: row.token.clone(),
        ..delivery("push", "early", Some(sign_with(&row.secret, b"{}")))
    };
    early.sender = Some("192.30.252.9:4242".into());
    assert_eq!(gate.decide(&early, b"{}"), Outcome::Answer(503));
    let sent = crate::github::webhooks::Sent {
        id: 7,
        guid: "early".into(),
        delivered_at: 1_000,
        status_code: 503,
        event: "push".into(),
    };
    let asked = crate::github::webhooks::to_redeliver(&[sent], 1_100, |guid| {
        store
            .delivery_known("/s/ci.luau", "main-ci", guid, 1_100)
            .unwrap()
    });
    assert_eq!(asked, [(7, "early".to_owned())]);
    ranges.replace(vec![
        super::super::ranges::Cidr::parse("192.30.252.0/22").unwrap(),
    ]);
    assert!(matches!(gate.decide(&early, b"{}"), Outcome::Fire(_)));
}

#[test]
fn a_delivery_catching_up_asked_for_comes_late() {
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("state.db");
    let store = Store::open(&database).unwrap();
    let requested = DeliveryRow {
        about: Default::default(),
        delivery: "lost".into(),
        event: String::new(),
        size: 0,
        received_at: 900,
        status: 0,
        outcome: "requested".into(),
    };
    store
        .record_delivery("/s/ci.luau", "main-ci", &requested)
        .unwrap();
    let mut gate = gate_with(|_| {}).with_store(Store::open(&database).unwrap());
    let row = store.hook("/s/ci.luau", "main-ci", 1).unwrap();
    let delivery = |id| Delivery {
        token: row.token.clone(),
        ..delivery("push", id, Some(sign_with(&row.secret, b"{}")))
    };
    let one = delivery("lost");
    let Outcome::Fire(fired) = gate.decide(&one, b"{}") else {
        panic!("not fired");
    };
    assert!(fired.hook.late);
    let fresh = delivery("new");
    let Outcome::Fire(fired) = gate.decide(&fresh, b"{}") else {
        panic!("not fired");
    };
    assert!(!fired.hook.late);
}

/// A gate over a store that holds a repository's own hook, and the queue
/// its nudges go to.
fn repository_gate(dir: &std::path::Path) -> (Gate, HookRow, Arc<nudges::Queue>) {
    let path = dir.join("state.sqlite");
    let row = Store::open(&path)
        .unwrap()
        .repository_hook("Org/App", 1)
        .unwrap();
    let queue = Arc::new(nudges::Queue::default());
    let gate = Gate::new(Arc::default())
        .with_store(Store::open(&path).unwrap())
        .with_nudges(queue.clone());
    (gate, row, queue)
}

fn sign_with(secret: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body);
    let hex = |b: &u8| format!("{b:02x}");
    let bytes = mac.finalize().into_bytes();
    format!("sha256={}", bytes.iter().map(hex).collect::<String>())
}

const REVIEWED: &[u8] = br#"{"action":"submitted","repository":{"full_name":"org/app"},
    "pull_request":{"number":7},"review":{"user":{"login":"sam","type":"User"}}}"#;

#[test]
fn a_repositorys_hook_takes_signed_deliveries_as_nudges_only() {
    let dir = tempfile::tempdir().unwrap();
    let (mut gate, row, queue) = repository_gate(dir.path());
    let store = Store::open(&dir.path().join("state.sqlite")).unwrap();
    assert_eq!(row.repository(), Some("org/app"));
    let send = |event: &str, body: &[u8], secret: &str| Delivery {
        token: row.token.clone(),
        ..delivery(event, "d1", Some(sign_with(secret, body)))
    };
    let forged = send("pull_request_review", REVIEWED, "other");
    assert_eq!(gate.decide(&forged, REVIEWED), Outcome::Answer(401));
    assert_eq!(store.last_accepted(&row.path, &row.name).unwrap(), None);
    assert!(queue.take_due(0).is_empty());

    let ping = send("ping", b"{}", &row.secret);
    assert_eq!(gate.decide(&ping, b"{}"), Outcome::Answer(200));
    assert_eq!(
        store.last_accepted(&row.path, &row.name).unwrap(),
        Some((1_000, "ping".into()))
    );
    assert!(queue.take_due(0).is_empty());

    let review = send("pull_request_review", REVIEWED, &row.secret);
    assert_eq!(gate.decide(&review, REVIEWED), Outcome::Answer(202));
    assert_eq!(queue.take_due(0).len(), 1);

    // Once GitHub's addresses are known, only they may send.
    gate.ranges.replace(vec![
        super::super::ranges::Cidr::parse("192.0.2.0/24").unwrap(),
    ]);
    assert_eq!(gate.decide(&review, REVIEWED), Outcome::Answer(404));
    let github = Delivery {
        sender: Some("192.0.2.9:443".into()),
        ..review
    };
    assert_eq!(gate.decide(&github, REVIEWED), Outcome::Answer(202));

    store.forget_hook(&row.path, &row.name).unwrap();
    assert_eq!(gate.decide(&github, REVIEWED), Outcome::Answer(404));
}

#[test]
fn a_signed_delivery_a_script_lets_go_is_a_nudge_and_one_it_takes_is_not() {
    let queue = Arc::new(nudges::Queue::default());
    let sha = "a".repeat(40);
    let run = |action: &str| {
        format!(
            r#"{{"action":"{action}","repository":{{"full_name":"org/app"}},"check_run":{{"head_sha":"{sha}"}},"workflow_run":{{"head_sha":"{sha}"}}}}"#
        )
        .into_bytes()
    };
    let body = run("completed");
    let mut signed = gate(Verify::Github).with_nudges(queue.clone());
    let taken = delivery("workflow_run", "a", Some(sign(&body)));
    assert!(matches!(signed.decide(&taken, &body), Outcome::Fire(_)));
    assert!(queue.take_due(0).is_empty());
    let other = delivery("check_run", "b", Some(sign(&body)));
    assert_eq!(signed.decide(&other, &body), Outcome::Answer(200));
    assert_eq!(queue.take_due(0).len(), 1);
    // Unsigned, it wakes nothing.
    let mut open = gate(Verify::None).with_nudges(queue.clone());
    assert_eq!(open.decide(&other, &body), Outcome::Answer(200));
    assert!(queue.take_due(100).is_empty());
}

#[test]
fn a_rotated_token_and_secret_count_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.sqlite");
    let store = Store::open(&path).unwrap();
    let old = store.hook("/s/ci.luau", "main-ci", 1).unwrap();
    // The registry still has the trigger under its old token and secret.
    let mut gate = gate(Verify::Github).with_store(Store::open(&path).unwrap());
    store.forget_hook("/s/ci.luau", "main-ci").unwrap();
    let new = store.hook("/s/ci.luau", "main-ci", 2).unwrap();
    let send = |row: &HookRow| Delivery {
        token: row.token.clone(),
        ..delivery("workflow_run", "d", Some(sign_with(&row.secret, COMPLETED)))
    };
    assert_eq!(gate.decide(&send(&old), COMPLETED), Outcome::Answer(404));
    assert!(matches!(
        gate.decide(&send(&new), COMPLETED),
        Outcome::Fire(_)
    ));
}

#[test]
fn a_delivery_the_daemon_has_no_place_for_is_refused_and_may_come_again() {
    use crate::hooks::QUEUE;
    let mut gate = gate_with(|_| {});
    let mut held = Vec::new();
    for n in 0..QUEUE {
        let one = delivery("push", &n.to_string(), Some(sign(b"{}")));
        let Outcome::Fire(fired) = gate.decide(&one, b"{}") else {
            panic!("refused with room left");
        };
        held.push(fired);
    }
    let late = delivery("push", "late", Some(sign(b"{}")));
    assert_eq!(gate.decide(&late, b"{}"), Outcome::Answer(429));
    // One runs: its place is free, and the redelivery is no duplicate.
    held.pop();
    assert!(matches!(gate.decide(&late, b"{}"), Outcome::Fire(_)));
}

#[test]
fn two_hooks_each_run_the_same_delivery_id_once() {
    let mut gate = gate(Verify::Github);
    let other = "u".repeat(43);
    let first = gate.registry.get(TOKEN).unwrap();
    gate.registry.replace(HashMap::from([
        (TOKEN.to_owned(), first.clone()),
        (
            other.clone(),
            Arc::new(Entry {
                name: "other".into(),
                ..Entry::clone(&first)
            }),
        ),
    ]));
    for token in [TOKEN, &other] {
        let mut sent = delivery("workflow_run", "same", Some(sign(COMPLETED)));
        sent.token = token.to_owned();
        assert!(matches!(gate.decide(&sent, COMPLETED), Outcome::Fire(_)));
        assert_eq!(gate.decide(&sent, COMPLETED), Outcome::Answer(200));
    }
}

#[test]
fn refused_deliveries_do_not_push_out_the_ones_that_ran() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.db");
    let registry = |gate: Gate| gate.with_store(Store::open(&path).unwrap());
    let store = Store::open(&path).unwrap();
    let hook = store.hook("/s/ci.luau", "main-ci", 1).unwrap();
    let body = br#"{"action":"completed"}"#;
    let mut first = registry(gate(Verify::Github));
    let mut signed = delivery("workflow_run", "d1", Some(sign_with(&hook.secret, body)));
    signed.token = hook.token.clone();
    let Outcome::Fire(fired) = first.decide(&signed, body) else {
        panic!("not fired");
    };
    first.fired(Sent::of(&fired, body.len()), 202);
    for n in 0..250 {
        let mut unsigned = delivery("workflow_run", &format!("bad{n}"), None);
        unsigned.token = hook.token.clone();
        assert_eq!(first.decide(&unsigned, body), Outcome::Answer(401));
    }
    let shown = store.deliveries("/s/ci.luau", "main-ci", 10).unwrap();
    let ids: Vec<_> = shown.iter().map(|row| row.delivery.as_str()).collect();
    assert_eq!(ids, ["bad249", "bad248", "bad247", "d1"]);
    let kept = |id: &str| {
        store
            .delivery_known("/s/ci.luau", "main-ci", id, 1_000)
            .unwrap()
    };
    assert!(kept("bad150") && !kept("bad149"));
    assert_eq!(
        store.last_accepted("/s/ci.luau", "main-ci").unwrap(),
        Some((1_000, "workflow_run".into()))
    );
    // After a restart it still does not run twice.
    let mut again = registry(gate(Verify::Github));
    assert_eq!(again.decide(&signed, body), Outcome::Answer(200));
}

#[test]
fn an_unsigned_triggers_log_and_run_keep_nothing_of_the_body() {
    let mut gate = gate(Verify::None);
    let body = br#"{"action":"completed","ref":"s3cret"}"#;
    let Outcome::Fire(fired) = gate.decide(&delivery("workflow_run", "d", None), body) else {
        panic!("not fired");
    };
    assert_eq!(fired.about, DeliveryAbout::default());
    assert_eq!(Sent::of(&fired, body.len()).row.about, fired.about);
}
