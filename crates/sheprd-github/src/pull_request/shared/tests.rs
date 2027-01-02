#![allow(clippy::unwrap_used)]

use super::*;
use crate::{
    Server,
    pull_request::{batch::Batch, key_input, parse::parse_by_number},
};
use serde_json::json;
use std::sync::{Arc, Mutex};
use wire::Board;

fn token() -> ServerToken {
    ServerToken::github(Arc::new("test-secret".into()))
}

fn checkout(branch: &str) -> (crate::pull_request::Input, Target) {
    let input = key_input(
        if cfg!(windows) {
            r"C:\workspace"
        } else {
            "/workspace"
        },
        Some(branch),
    )
    .unwrap();
    (
        input,
        Target {
            server: Server::GitHub,
            owner: "example".into(),
            repo: "project".into(),
            ask: Ask::Branch {
                branch: branch.into(),
                head: None,
            },
        },
    )
}

fn pull() -> Value {
    json!({
        "number":8,"id":"PR_valid","url":"https://github.com/example/project/pull/8",
        "title":"private title", "state":"OPEN","isDraft":false,
        "headRefName":"feature","baseRefName":"main","headRefOid":"a".repeat(40),
        "headRepositoryOwner":{"login":"example"},"headRepository":{"name":"project"},
        "additions":1,"deletions":0,"changedFiles":1,"updatedAt":"2026-01-01T00:00:00Z",
        "mergeStateStatus":"CLEAN","reviewDecision":"APPROVED",
        "commits":{"nodes":[{"commit":{"statusCheckRollup":{"contexts":{"nodes":[
            {"__typename":"CheckRun","name":"unit","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://github.com/example/project/actions/runs/1"}
        ]}}}}]}
    })
}

fn response() -> Value {
    json!({"data":{"repository":{"nameWithOwner":"example/project","mergeCommitAllowed":true,"pullRequests":{"nodes":[pull()]}}}})
}

fn broker(board: &Mutex<Board>, member: u8) -> impl Fn(Exchange) -> Reply + '_ {
    move |request| {
        let wire = serde_json::to_string(&request).unwrap();
        for private in ["private title", "test-secret", "example", "feature"] {
            assert!(!wire.contains(private));
        }
        board.lock().unwrap().exchange(
            [member; 32],
            serde_json::from_str(&wire).unwrap(),
            Instant::now(),
            now().0,
        )
    }
}

fn refresh(cache: &mut Reads<'_>, token: &ServerToken) {
    let mut targets = vec![checkout("feature")];
    cache.select(
        &mut targets,
        &crate::pull_request::Origin::Local,
        token,
        &|| false,
        &mut Batch::default(),
    );
    assert_eq!(targets.len(), 1);
    let pr = cache
        .answer(response(), &targets[0].1, token, &|| false, None)
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(pr.number, 8);
    assert!(cache.owned.values().all(Option::is_some));
}

#[test]
fn two_computers_reuse_one_alias_and_reopen_the_result_offline() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let board = Mutex::new(Board::default());
    let (first, second) = (broker(&board, 1), broker(&board, 2));
    let token = token();
    let mut writer = Reads::open(&token, a.path(), &first).unwrap();
    refresh(&mut writer, &token);
    assert_eq!(writer.owned.len(), 1);
    writer.complete(&token, false, false, &mut None);

    let mut reader = Reads::open(&token, b.path(), &second).unwrap();
    let mut targets = vec![checkout("feature"), checkout("missing")];
    let mut batch = Batch::default();
    reader.select(
        &mut targets,
        &crate::pull_request::Origin::Local,
        &token,
        &|| false,
        &mut batch,
    );
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].0.branch, "missing");
    let found = batch.found[0].1.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(found.title, "private title");
    assert_eq!(found.check_list().next().unwrap().0, "unit");
    assert!(found.merge_methods.len() == 1);
    reader.complete(&token, false, false, &mut None);
    let mut offline = Reads::open(&token, b.path(), &|_| panic!("unexpected IPC")).unwrap();
    let mut targets = vec![checkout("feature")];
    offline.select(
        &mut targets,
        &crate::pull_request::Origin::Local,
        &token,
        &|| false,
        &mut Batch::default(),
    );
    assert!(targets.is_empty());
}

#[test]
fn only_matching_accounts_share_backoff_and_cached_status_is_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let board = Mutex::new(Board::default());
    let send = broker(&board, 1);
    let token = token();
    let mut cache = Reads::open(&token, dir.path(), &send).unwrap();
    refresh(&mut cache, &token);
    cache.complete(&token, true, false, &mut Some(Duration::from_secs(120)));
    let mut reader = Reads::open(&token, other.path(), &send).unwrap();
    reader.since = now().0 + 1;
    let mut targets = vec![checkout("feature"), checkout("missing")];
    let mut batch = Batch::default();
    reader.select(
        &mut targets,
        &crate::pull_request::Origin::Local,
        &token,
        &|| false,
        &mut batch,
    );
    assert!(targets.is_empty());
    assert!(batch.cached[0].paused.is_some());
    let pr = batch.found[0].1.as_ref().unwrap().as_ref().unwrap();
    assert!(pr.id.is_empty() && pr.merge_methods.is_empty());
    assert!(matches!(batch.found[1].1, Err(Error::RateLimit { .. })));
    drop(reader);
    assert!(
        Reads::open(&token, other.path(), &|_| Reply::Unavailable)
            .unwrap()
            .paused()
            .is_some()
    );
    for other_token in [
        ServerToken::github(Arc::new("different".into())),
        ServerToken::new(
            Server::Enterprise("enterprise.test".into()),
            Arc::clone(&token.token),
        ),
    ] {
        let mut other = Reads::open(&other_token, dir.path(), &send).unwrap();
        let mut targets = vec![checkout("feature")];
        other.select(
            &mut targets,
            &crate::pull_request::Origin::Local,
            &other_token,
            &|| false,
            &mut Batch::default(),
        );
        assert_eq!(targets.len(), 1);
        assert!(other.paused().is_none());
    }
}

#[test]
fn authenticated_views_cannot_be_relabelled_or_replayed_over_a_new_revision() {
    let token = token();
    let dir = tempfile::tempdir().unwrap();
    let mut cache = Reads::open(&token, dir.path(), &|_| Reply::Unavailable).unwrap();
    let id = cache.keys.id("test").unwrap();
    let view = json!({"data":{"repository":{"pullRequest":pull()}}});
    let parse = |v| Some(parse_by_number(v, &Server::GitHub, "example", "project", 8));
    let mut pr = parse(view.clone()).unwrap().unwrap().unwrap();
    cache.began -= 200;
    cache.remember(id, &pr, &view);
    let mut sealed = cache.disk.read(&id, 0).unwrap().unwrap();
    assert!(cache.keys.open::<Value>(&[0; 32], &sealed).is_none());
    sealed.at += 1;
    assert!(cache.keys.open::<Value>(&id, &sealed).is_none());
    sealed.at -= 1;
    pr.head_ref_oid = "b".repeat(40);
    let newer = disk::report(&cache.account, &pr, now().0, "local").unwrap();
    assert!(cache.disk.accept(newer, Origin::Network, None).unwrap());
    cache.hits.insert(id, (sealed, Origin::Fleet));
    assert!(cache.hit(id, parse).is_none());
}

#[test]
fn lease_is_bound_to_the_reader_and_expires_after_disconnect() {
    let mut board = Board::default();
    let start = Instant::now();
    let request = |action| Exchange {
        account: [9; 32],
        ticket: [1; 16],
        action,
    };
    let acquire = || {
        request(Action::Acquire {
            keys: vec![([0; 32], 0)],
        })
    };
    let read = |slot| Reply::Read {
        slots: vec![slot],
        pause: None,
    };
    assert_eq!(
        board.exchange([1; 32], acquire(), start, 0),
        read(Decision::Fetch)
    );
    let stolen = request(Action::Finish {
        results: vec![(
            [0; 32],
            Some(Sealed {
                at: 1,
                data: "fake".into(),
            }),
        )],
        pause: None,
    });
    board.exchange([2; 32], stolen, start, 0);
    assert_eq!(
        board.exchange([2; 32], acquire(), start, 0),
        read(Decision::Wait)
    );
    assert_eq!(
        board.exchange([2; 32], acquire(), start + Duration::from_secs(31), 31000),
        read(Decision::Fetch)
    );
    assert!(
        !request(Action::Acquire {
            keys: vec![([0; 32], 0); 21],
        })
        .valid()
    );
}

#[test]
fn first_refusal_restores_only_matching_lookups_and_keeps_the_reset() {
    let dir = tempfile::tempdir().unwrap();
    let board = Mutex::new(Board::default());
    let send = broker(&board, 1);
    let token = token();
    let mut cache = Reads::open(&token, dir.path(), &send).unwrap();
    refresh(&mut cache, &token);
    cache.complete(&token, false, false, &mut None);
    let mut reads = Reads::open(&token, dir.path(), &|_| Reply::Unavailable).unwrap();
    reads.since = now().0 + 1;
    let mut batch = Batch::default();
    let mut targets = vec![checkout("feature"), checkout("other")];
    reads.select(
        &mut targets,
        &crate::pull_request::Origin::Local,
        &token,
        &|| false,
        &mut batch,
    );
    assert_eq!(targets.len(), 2);
    let wait = Duration::from_secs(100);
    batch.failed.push((
        targets.into_iter().map(|(i, _)| i).collect(),
        rate_error(wait),
    ));
    reads.restore(&mut batch, &token, wait, &|| false);
    assert_eq!(batch.cached.len(), 1);
    assert!(batch.cached[0].paused.is_some());
    assert_eq!(batch.failed[0].0.len(), 1);
    assert_eq!(batch.failed[0].0[0].branch, "other");
    assert!(
        batch.found[0]
            .1
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .id
            .is_empty()
    );
}

#[test]
fn local_numbered_reads_exclude_competing_workers_and_release_on_cancellation() {
    let dir = tempfile::tempdir().unwrap();
    let token = token();
    let a = Reads::open(&token, dir.path(), &|_| Reply::Unavailable).unwrap();
    let b = Reads::open(&token, dir.path(), &|_| Reply::Unavailable).unwrap();
    let address = ("example", "project", 8);
    let mk::Refresh::Fetch(lease) = a.disk.begin(&a.account, address).unwrap() else {
        panic!()
    };
    assert!(matches!(
        b.disk.begin(&b.account, address).unwrap(),
        mk::Refresh::InFlight(_)
    ));
    a.disk.release(&lease).unwrap();
    assert!(matches!(
        b.disk.begin(&b.account, address).unwrap(),
        mk::Refresh::Fetch(_)
    ));
}

#[test]
fn successful_empty_branch_results_are_shared_but_never_used_during_a_pause() {
    let dir = tempfile::tempdir().unwrap();
    let token = token();
    let board = Mutex::new(Board::default());
    let send = broker(&board, 1);
    let mut reads = Reads::open(&token, dir.path(), &send).unwrap();
    let mut targets = vec![checkout("feature")];
    reads.select(
        &mut targets,
        &crate::pull_request::Origin::Local,
        &token,
        &|| false,
        &mut Batch::default(),
    );
    let empty = json!({"data":{"repository":{"pullRequests":{"nodes":[]}}}});
    assert!(
        reads
            .answer(empty, &targets[0].1, &token, &|| false, None)
            .unwrap()
            .unwrap()
            .is_none()
    );
    reads.complete(&token, false, false, &mut None);
    for paused in [false, true] {
        let mut cache = Reads::open(&token, dir.path(), &send).unwrap();
        if paused {
            cache.pause(UnixMillis(now().0 + 60000));
        }
        let mut batch = Batch::default();
        let mut targets = vec![checkout("feature")];
        cache.select(
            &mut targets,
            &crate::pull_request::Origin::Local,
            &token,
            &|| false,
            &mut batch,
        );
        assert!(targets.is_empty());
        assert_eq!(matches!(batch.found[0].1, Ok(None)), !paused);
    }
}

#[test]
fn concurrent_numbered_readers_spend_one_github_request() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = AtomicUsize::new(0);
    let board = Mutex::new(Board::default());
    let dir1 = tempfile::tempdir().unwrap();
    let dir2 = tempfile::tempdir().unwrap();
    let token = token();
    let (claimed, reader) = std::sync::mpsc::sync_channel(1);
    let (waiting, join) = std::sync::mpsc::sync_channel(1);
    let first = broker(&board, 1);
    let second = broker(&board, 2);
    std::thread::scope(|scope| {
        let calls = &calls;
        let token = &token;
        let waiter = scope.spawn(move || {
            reader.recv_timeout(Duration::from_secs(3)).unwrap();
            let send = |request| {
                let reply = second(request);
                if matches!(&reply,Reply::Read{slots,..} if slots.contains(&Decision::Wait)) {
                    let _ = waiting.try_send(());
                }
                reply
            };
            let cache = Reads::open(token, dir2.path(), &send).unwrap();
            numbered(
                Some(cache),
                token,
                ("example", "project", 8),
                || false,
                &mut None,
                |_| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Err(Error::Status(500))
                },
            )
        });
        let cache = Reads::open(token, dir1.path(), &first).unwrap();
        let pr = numbered(
            Some(cache),
            token,
            ("example", "project", 8),
            || false,
            &mut None,
            |_| {
                calls.fetch_add(1, Ordering::SeqCst);
                claimed.send(()).unwrap();
                join.recv_timeout(Duration::from_secs(3)).unwrap();
                Ok(json!({"data":{"repository":{"pullRequest":pull()}}}))
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(pr.url, waiter.join().unwrap().unwrap().unwrap().url);
    });
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn paused_restart_restores_local_answers_despite_an_unrelated_refresh() {
    use crate::pull_request::Origin::Local;
    let dir = tempfile::tempdir().unwrap();
    let token = token();
    let mut first = Reads::open(&token, dir.path(), &|_| Reply::Unavailable).unwrap();
    let (mut input, target) = checkout("feature");
    input.repo_key = Some("/isolated-restart".into());
    first.began -= 120_000;
    first
        .answer(response(), &target, &token, &|| false, None)
        .unwrap()
        .unwrap();
    drop(first);
    let mut other = input.clone();
    other.branch = "unrelated".into();
    Mark::checkout(&Local, &other).invalidate();
    Mark::pull("https://github.com/example/project/pull/99999").invalidate();
    let mut reader = Reads::open(&token, dir.path(), &|_| {
        panic!("no fleet request during local restore")
    })
    .unwrap();
    assert!(reader.paused().is_none());
    let mut batch = Batch::default();
    let mut targets = vec![(input.clone(), target.clone()), checkout("unknown")];
    let until = Instant::now() + Duration::from_secs(60);
    reader.saved(&mut targets, &Local, &token, &|| false, &mut batch, until);
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].0.branch, "unknown");
    let pr = batch.found[0].1.as_ref().unwrap().as_ref().unwrap();
    assert!(pr.id.is_empty() && pr.merge_methods.is_empty());
    assert!(batch.cached[0].age >= Duration::from_secs(120));
    assert!(batch.cached[0].paused.is_some());
    Mark::checkout(&Local, &input).invalidate();
    let later = UnixMillis(now().0 + 120_000);
    reader.until = Some(later);
    let mut targets = vec![(input, target)];
    let mut batch = Batch::default();
    reader.saved(&mut targets, &Local, &token, &|| false, &mut batch, until);
    assert_eq!(reader.until, Some(later));
    assert!(batch.found.is_empty());
    assert_eq!(targets.len(), 1);
}
