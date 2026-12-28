use super::*;
use crate::{
    control::{
        protocol::hosts::{HostRank, RepositoryState, TeleportBlock},
        server::hosts::rank::answer,
    },
    endpoint::Endpoint,
    sidebar::layout_tests::snapshot,
    state::ConnectionStatus,
    system_load::{Memory, Sample},
    usage::Host,
};
use sheprd_client::ConnectTarget;
use std::time::{Duration, Instant};

fn target(name: &str) -> ConnectTarget {
    ConnectTarget::Ssh {
        target: format!("nobody@{name}.invalid"),
        session: "default".into(),
    }
}

fn sample(cores: u32, load: f32) -> Sample {
    Sample {
        cpu: Some(load / cores as f32 * 100.),
        memory: Some(Memory { used: 4, total: 10 }),
        cores: Some(cores),
        load: Some([load; 3]),
        disk: None,
        uptime: None,
        gpu: None,
    }
}

/// This computer with linked worktree w4 of a repository, and SSH hosts
/// "box" and "farm" that are connected with the same workspaces.
fn ranked_window(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (view, cx) = window(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.live.status = ConnectionStatus::Connected;
            view.live.local_daemon_peer = true;
            let shown = std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            shown.workspaces = snapshot(7).workspaces;
            view.endpoints[0].connection.target = ConnectTarget::Local;
            for name in ["box", "farm"] {
                let mut remote =
                    Endpoint::new(format!("ssh:{name}"), name.into(), target(name), true);
                remote.live = view.live.clone();
                view.endpoints.push(remote);
            }
        })
    });
    (view, cx)
}

fn record(view: &mut SheprdWindow, name: &str, cores: u32, load: f32) {
    let host = match name {
        "local" => Host::Local,
        name => Host::of(&target(name)).unwrap(),
    };
    view.system_load.record(host, sample(cores, load));
}

/// The ranking once waiting is over, whatever is missing by then. It was
/// asked for a few seconds ago, so what the test recorded answers it.
fn ranking(view: &mut SheprdWindow, caller: &Caller, cx: &App) -> HostRank {
    let now = Instant::now() - Duration::from_secs(5);
    ranking_since(view, caller, now, cx)
}

fn ranking_since(view: &mut SheprdWindow, caller: &Caller, now: Instant, cx: &App) -> HostRank {
    let mut sampling = None;
    let response = answer(view, caller, &mut sampling, now, cx).or_else(|| {
        answer(
            view,
            caller,
            &mut sampling,
            now + Duration::from_secs(9),
            cx,
        )
    });
    match response {
        Some(Response::Host {
            reply: Reply::Rank(rank),
        }) => *rank,
        response => panic!("{response:?}"),
    }
}

fn ids(rank: &HostRank) -> Vec<&str> {
    rank.hosts.iter().map(|host| host.id.as_str()).collect()
}

#[gpui::test]
fn hosts_rank_by_room_from_the_callers_host(cx: &mut TestAppContext) {
    let (view, cx) = ranked_window(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            // With Herdr 2 the pickers count a host online only once its core
            // is joined, which these hosts never are; a ranking does not wait.
            view.choose_herdr_1_for_test();
            record(view, "local", 8, 7.);
            record(view, "box", 16, 2.);
            record(view, "farm", 16, 10.);
            let rank = ranking(view, &caller(Some("w4")), cx);
            assert_eq!(ids(&rank), ["ssh:box", "ssh:farm", "local"]);
            assert_eq!(rank.host, view.endpoints[0].label);
            assert!(rank.repository.is_some());
            let own = &rank.hosts[2];
            assert!(own.own && own.sampled);
            assert_eq!(own.teleport_block, Some(TeleportBlock::OwnHost));
            let offered = cfg!(any(target_os = "linux", target_os = "macos"));
            // Not a second rule: exactly what the pickers' candidates score,
            // where this computer's checkouts can be dispatched from.
            let candidates = view.dispatch_candidates(rank.repository.as_deref().unwrap(), cx);
            for host in rank.hosts.iter().filter(|_| offered) {
                let candidate = candidates.iter().find(|c| c.endpoint_id == host.id);
                assert_eq!(host.score, candidate.unwrap().score(), "{}", host.id);
            }
            let first = &rank.hosts[0];
            assert_eq!(first.spare_cores, Some(14.));
            assert_eq!(first.cores, Some(16));
            assert_eq!(first.load5, Some(2.));
            assert_eq!(first.memory_percent, Some(40.));
            assert_eq!(first.repository, RepositoryState::Present);
            assert_eq!(first.teleport, offered);
            assert!(view.menu.page.is_none(), "nothing opens");
        })
    });
}

/// The window shows this computer while the caller works on "box".
#[gpui::test]
fn the_callers_own_host_need_not_be_the_one_shown(cx: &mut TestAppContext) {
    let (view, cx) = ranked_window(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let live = &mut view.endpoints[1].live;
            let theirs = std::sync::Arc::make_mut(live.snapshot.as_mut().unwrap());
            for workspace in &mut theirs.workspaces {
                workspace.workspace_id = format!("box-{}", workspace.workspace_id);
            }
            for name in ["local", "box", "farm"] {
                record(view, name, 16, 4.);
            }
            let rank = ranking(view, &caller(Some("box-w4")), cx);
            assert_eq!(view.selected_endpoint, 0);
            assert_eq!(rank.host, "box");
            // Equal load: the bonus for staying put goes to the caller's host.
            assert_eq!(rank.hosts[0].id, "ssh:box");
            let own: Vec<_> = rank.hosts.iter().filter(|host| host.own).collect();
            assert_eq!(own.len(), 1);
            assert_eq!(own[0].id, "ssh:box");
        })
    });
}

#[gpui::test]
fn an_unsampled_host_is_waited_for_then_marked(cx: &mut TestAppContext) {
    let (view, cx) = ranked_window(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            // No room at all, and four working agents' worth below zero
            // would still be known: "farm" is not.
            assert!(!view.dispatch_sampling());
            let caller = caller(Some("w4"));
            let mut sampling = None;
            let now = Instant::now();
            record(view, "local", 8, 30.);
            record(view, "box", 8, 30.);
            assert!(answer(view, &caller, &mut sampling, now, cx).is_none());
            assert!(view.dispatch_sampling(), "the request has hosts sampled");
            let later = now + Duration::from_secs(5);
            assert!(answer(view, &caller, &mut sampling, later, cx).is_none());

            let rank = ranking(view, &caller, cx);
            let farm = rank.hosts.last().unwrap();
            assert_eq!(farm.id, "ssh:farm", "unknown room ranks below none");
            assert!(farm.online && !farm.sampled);
            assert_eq!((farm.score, farm.spare_cores), (None, None));

            // It answers as soon as the last host has.
            record(view, "farm", 16, 1.);
            assert!(answer(view, &caller, &mut sampling, later, cx).is_some());
            assert_eq!(ids(&ranking(view, &caller, cx))[0], "ssh:farm");
        })
    });
}

/// Every host was read, but before the request, as before a sleep.
#[gpui::test]
fn load_from_before_the_request_does_not_count(cx: &mut TestAppContext) {
    let (view, cx) = ranked_window(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let names = ["local", "box", "farm"];
            for name in names {
                record(view, name, 16, 0.);
            }
            std::thread::sleep(Duration::from_millis(2));
            let caller = caller(Some("w4"));
            let now = Instant::now();
            let mut sampling = None;
            assert!(answer(view, &caller, &mut sampling, now, cx).is_none());
            let rank = ranking_since(view, &caller, now, cx);
            for host in &rank.hosts {
                assert!(host.online && !host.sampled, "{}", host.id);
                assert_eq!((host.score, host.load5), (None, None));
            }
            for name in names {
                record(view, name, 16, 8.);
            }
            assert!(answer(view, &caller, &mut sampling, now, cx).is_some());
            let rank = ranking_since(view, &caller, now, cx);
            assert!(rank.hosts.iter().all(|host| host.load5 == Some(8.)));
        })
    });
}

#[gpui::test]
fn a_failed_sample_is_unknown_and_not_waited_for(cx: &mut TestAppContext) {
    let (view, cx) = ranked_window(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let now = Instant::now();
            record(view, "local", 8, 4.);
            record(view, "box", 8, 4.);
            // Idle when last seen, unreachable now.
            record(view, "farm", 64, 0.);
            let error = crate::Error::NotInCheckout;
            let host = Host::of(&target("farm")).unwrap();
            view.system_load.fail(host, error);
            let caller = caller(Some("w4"));
            assert!(answer(view, &caller, &mut None, now, cx).is_some());
            let rank = ranking(view, &caller, cx);
            let farm = rank.hosts.last().unwrap();
            assert_eq!(farm.id, "ssh:farm");
            assert!(!farm.sampled && farm.sample_error.is_some());
            assert_eq!(farm.score, None);
        })
    });
}

#[gpui::test]
fn paused_and_offline_hosts_come_last_without_a_score(cx: &mut TestAppContext) {
    let (view, cx) = ranked_window(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            record(view, "local", 8, 7.);
            record(view, "box", 64, 0.);
            record(view, "farm", 64, 0.);
            view.endpoints[1].enabled = false;
            view.endpoints[2].live.status = ConnectionStatus::Disconnected;
            let rank = ranking(view, &caller(Some("w4")), cx);
            assert_eq!(rank.hosts[0].id, "local");
            for host in &rank.hosts[1..] {
                assert!(!host.online && !host.sampled, "{}", host.id);
                assert_eq!((host.score, host.cpu_percent), (None, None));
                assert!(!host.teleport);
            }
            if cfg!(any(target_os = "linux", target_os = "macos")) {
                let block = |id: &str| {
                    let host = rank.hosts.iter().find(|host| host.id == id);
                    host.unwrap().teleport_block
                };
                assert_eq!(block("ssh:box"), Some(TeleportBlock::Paused));
                assert_eq!(block("ssh:farm"), Some(TeleportBlock::Offline));
            }
        })
    });
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[gpui::test]
fn what_teleport_cannot_take_says_why(cx: &mut TestAppContext) {
    let (view, cx) = ranked_window(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            for name in ["local", "box", "farm"] {
                record(view, name, 8, 1.);
            }
            // The main checkout stays where it is.
            let rank = ranking(view, &caller(Some("w3")), cx);
            for host in rank.hosts.iter().filter(|host| !host.own) {
                assert_eq!(host.teleport_block, Some(TeleportBlock::NotLinkedWorktree));
            }
            let block = |rank: &HostRank, id: &str| {
                let host = rank.hosts.iter().find(|host| host.id == id);
                host.unwrap().teleport_block
            };
            // The source's own machine is no destination under any session.
            let ConnectTarget::Ssh { target: name, .. } = target("box") else {
                panic!("an SSH host");
            };
            let session = |session: &str| ConnectTarget::Ssh {
                target: name.clone(),
                session: session.into(),
            };
            view.endpoints[2].connection.target = session("work");
            let origin = |view: &SheprdWindow, id: &str| {
                let theirs = view.sessions(0).herdr_1.unwrap();
                crate::dispatch::Origin::of(id, theirs.workspace("w4").unwrap())
            };
            let sampling = view.request_host_loads(Instant::now());
            let from_box = view
                .rank_hosts(&origin(view, "ssh:box"), sampling, cx)
                .unwrap();
            let twin = from_box
                .iter()
                .find(|host| host.candidate.endpoint_id == "ssh:farm")
                .unwrap();
            assert_eq!(twin.block, Some(TeleportBlock::SameMachine));
            let own = from_box.iter().find(|host| host.candidate.current);
            assert!(twin.machine.is_some());
            assert_eq!(twin.machine, own.unwrap().machine);
            // Saved twice, another machine is a destination by both names.
            for name in ["work", "default"] {
                view.endpoints[2].connection.target = session(name);
                let rank = ranking(view, &caller(Some("w4")), cx);
                assert_eq!(block(&rank, "ssh:box"), None);
                assert_eq!(block(&rank, "ssh:farm"), None, "{name}");
            }
            view.endpoints[2].connection.target = ConnectTarget::Socket("/tmp/other.sock".into());
            let rank = ranking(view, &caller(Some("w4")), cx);
            assert_eq!(block(&rank, "ssh:farm"), Some(TeleportBlock::NotScriptable));
        })
    });
}

#[gpui::test]
fn a_caller_in_no_workspace_is_refused_before_any_sampling(cx: &mut TestAppContext) {
    let (view, cx) = ranked_window(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let response = answer(view, &caller(Some("w_gone")), &mut None, Instant::now(), cx);
            assert_eq!(
                error_code(&response.unwrap()),
                Some(ErrorCode::WorkspaceNotFound)
            );
            assert!(!view.dispatch_sampling());
        })
    });
}
