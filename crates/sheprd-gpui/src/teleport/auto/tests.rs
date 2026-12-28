use super::*;
use crate::{
    control::protocol::hosts::TeleportBlock,
    dispatch::{Repository, rank},
    i18n::errors::Localize,
    teleport::remote::{RemoteId, RepoIdentity},
};

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod consent;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod endings;
mod history;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod moves;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod restart;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod scene;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) use scene::hosts_that_print;

const NOW: u64 = 1_800_000_000;
const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;

fn repository(name: &str, origin: Option<&str>) -> RepoIdentity {
    RepoIdentity {
        name: name.into(),
        remotes: origin
            .and_then(RemoteId::parse)
            .map(|id| ("origin".into(), id))
            .into_iter()
            .collect(),
    }
}

fn worktree(branch: &str) -> Worktree {
    Worktree::new(
        &repository("app", Some("git@github.com:me/app.git")),
        branch,
    )
    .unwrap()
}

fn moved(branch: &str, from: &str, to: &str, ago: u64) -> Move {
    Move {
        worktree: worktree(branch),
        from: from.into(),
        to: to.into(),
        from_machine: None,
        to_machine: None,
        at: NOW - ago,
    }
}

/// A connected host with `cores`, `load` of them busy.
fn host(id: &str, cores: u32, load: f32) -> Candidate {
    Candidate {
        endpoint_id: id.into(),
        label: id.into(),
        online: true,
        load: Some(Load {
            cores: Some(cores),
            load5: Some(load),
            ..Load::default()
        }),
        repository: Repository::Present,
        ..Candidate::default()
    }
}

/// A busy `local` beside two idle hosts, `a` the better one; all allowed.
struct Case {
    settings: TeleportConfig,
    candidates: Vec<Candidate>,
    source: &'static str,
    /// A host Teleport cannot use.
    blocked: &'static str,
    /// Endpoints that are one machine, whose name is the second.
    machines: Vec<(&'static str, &'static str)>,
    history: Option<Vec<Move>>,
}

impl Case {
    fn new() -> Self {
        Self {
            settings: TeleportConfig {
                auto_moves: true,
                auto_move_allowed_hosts: vec!["a".into(), "b".into(), "local".into()],
                auto_move_refused_hosts: Vec::new(),
            },
            candidates: vec![
                Candidate {
                    current: true,
                    ..host("local", 10, 40.)
                },
                host("b", 8, 1.),
                host("a", 16, 1.),
            ],
            source: "local",
            blocked: "",
            machines: Vec::new(),
            history: Some(Vec::new()),
        }
    }

    fn after(moves: Vec<Move>) -> Self {
        Self {
            history: Some(moves),
            ..Self::new()
        }
    }

    fn decide(&self) -> Result<String, Stay> {
        let hosts: Vec<Ranked> = rank(&self.candidates)
            .into_iter()
            .map(|index| Ranked {
                candidate: self.candidates[index].clone(),
                paused: false,
                load_error: None,
                block: (self.candidates[index].endpoint_id == self.blocked)
                    .then_some(TeleportBlock::SameMachine),
                machine: self
                    .machines
                    .iter()
                    .find(|(id, _)| *id == self.candidates[index].endpoint_id)
                    .map(|(_, machine)| (*machine).to_owned()),
            })
            .collect();
        decide(&Request {
            settings: &self.settings,
            hosts: &hosts,
            source: self.source,
            worktree: &worktree("feat"),
            history: self.history.as_deref(),
            now: NOW,
        })
        .map(|target| target.candidate.endpoint_id.clone())
    }

    fn host(&mut self, id: &str) -> &mut Candidate {
        self.candidates
            .iter_mut()
            .find(|candidate| candidate.endpoint_id == id)
            .unwrap()
    }
}

#[test]
fn a_busy_host_s_work_goes_to_the_allowed_host_with_the_most_room() {
    let mut case = Case::new();
    assert_eq!(case.decide(), Ok("a".into()));
    case.settings.auto_move_allowed_hosts = vec!["b".into()];
    assert_eq!(case.decide(), Ok("b".into()));
}

#[test]
fn nothing_moves_unless_the_person_allowed_it() {
    let mut case = Case::new();
    case.settings.auto_moves = false;
    assert_eq!(case.decide(), Err(Stay::Off));
    case.settings = TeleportConfig::default();
    // An empty list means none yet, never all.
    assert_eq!(case.decide(), Err(unanswered("a")));
    // Nor is the host it is on somewhere to go.
    case.settings.auto_move_allowed_hosts = vec!["local".into()];
    assert_eq!(case.decide(), Err(unanswered("a")));
    case.settings.answer("a", false);
    assert_eq!(case.decide(), Err(unanswered("b")));
    case.settings.answer("b", false);
    assert_eq!(case.decide(), Err(Stay::NoAllowedHost));
}

fn unanswered(host: &str) -> Stay {
    Stay::NotAnswered {
        endpoint_id: host.into(),
        host: host.into(),
    }
}

/// The person is asked only when no answer they gave before will do, and
/// only about a host the work would move to.
#[test]
fn a_host_is_asked_about_only_when_work_would_move_there() {
    let mut case = Case::new();
    case.settings.auto_move_allowed_hosts = vec!["b".into()];
    assert_eq!(case.decide(), Ok("b".into()), "though a has more room");
    case.host("b").load = host("b", 8, 7.).load;
    assert_eq!(case.decide(), Err(unanswered("a")));
    case.host("a").load = host("a", 16, 15.).load;
    assert_eq!(case.decide(), Err(Stay::NoClearGain));
    case.host("a").load = host("a", 16, 1.).load;
    case.history = Some(vec![moved("feat", "a", "local", 2 * HOUR)]);
    assert!(matches!(case.decide(), Err(Stay::WouldReturn { .. })));
}

#[test]
fn this_computer_takes_work_back_only_when_listed() {
    let mut case = Case::new();
    case.source = "a";
    case.candidates = vec![host("a", 16, 40.), host("local", 10, 0.)];
    assert_eq!(case.decide(), Ok("local".into()));
    case.settings.auto_move_allowed_hosts = vec!["a".into(), "b".into()];
    assert_eq!(case.decide(), Err(unanswered("local")));
}

#[test]
fn an_offline_host_is_no_target() {
    let mut case = Case::new();
    case.host("a").online = false;
    assert_eq!(case.decide(), Ok("b".into()));
    case.host("b").online = false;
    assert_eq!(case.decide(), Err(Stay::NoAllowedHost));
}

#[test]
fn a_host_teleport_cannot_use_is_no_target() {
    let mut case = Case::new();
    case.blocked = "a";
    assert_eq!(case.decide(), Ok("b".into()));
    case.settings.answer("b", false);
    assert_eq!(case.decide(), Err(Stay::NoAllowedHost));
}

#[test]
fn an_unknown_load_is_never_taken_for_room() {
    for unknown in [
        None,
        Some(Load::default()),
        // Cores alone, or a load alone, says nothing.
        Some(Load {
            cores: Some(8),
            ..Load::default()
        }),
        Some(Load {
            load5: Some(0.),
            ..Load::default()
        }),
        Some(Load {
            cores: Some(0),
            load5: Some(0.),
            ..Load::default()
        }),
        Some(Load {
            cores: Some(8),
            load5: Some(f32::NAN),
            ..Load::default()
        }),
        Some(Load {
            cores: Some(8),
            load5: Some(-90.),
            ..Load::default()
        }),
    ] {
        let mut case = Case::new();
        case.host("a").load = unknown;
        assert_eq!(case.decide(), Ok("b".into()), "{unknown:?}");
        case.host("b").load = unknown;
        assert_eq!(case.decide(), Err(Stay::TargetUnknown), "{unknown:?}");
        let mut case = Case::new();
        case.host("local").load = unknown;
        assert_eq!(case.decide(), Err(Stay::SourceUnknown), "{unknown:?}");
    }
    let mut case = Case::new();
    case.host("local").online = false;
    assert_eq!(case.decide(), Err(Stay::SourceUnknown));
    case.candidates.remove(0);
    assert_eq!(case.decide(), Err(Stay::SourceUnknown));
}

#[test]
fn work_stays_where_a_quarter_of_the_cores_are_idle() {
    let mut case = Case::new();
    *case.host("local") = host("local", 8, 6.);
    assert_eq!(case.decide(), Err(Stay::SourceNotBusy));
    *case.host("local") = host("local", 8, 6.1);
    assert_eq!(case.decide(), Ok("a".into()));
}

#[test]
fn a_small_gain_moves_nothing() {
    let mut case = Case::new();
    case.candidates = vec![host("local", 8, 7.), host("a", 8, 5.1)];
    assert_eq!(case.decide(), Err(Stay::NoClearGain));
    *case.host("a") = host("a", 8, 5.);
    assert_eq!(case.decide(), Ok("a".into()));
    // However overloaded the source, the target needs that room itself.
    case.candidates = vec![host("local", 8, 90.), host("a", 8, 6.5)];
    case.host("local").working = 20;
    assert_eq!(case.decide(), Err(Stay::NoClearGain));
    // The agents at work there, and a clone, take their share of it.
    *case.host("a") = host("a", 8, 5.);
    assert_eq!(case.decide(), Ok("a".into()));
    case.host("a").repository = Repository::Missing;
    case.host("a").working = 1;
    assert_eq!(case.decide(), Err(Stay::NoClearGain));
}

#[test]
fn habits_are_not_room() {
    let mut case = Case::new();
    case.candidates = vec![host("local", 8, 8.), host("a", 8, 7.)];
    case.host("a").picks = 100;
    case.host("a").current = true;
    assert_eq!(case.decide(), Err(Stay::NoClearGain));
}

#[test]
fn a_worktree_rests_after_a_move() {
    let case = Case::after(vec![moved("feat", "c", "local", 10 * MINUTE)]);
    assert_eq!(case.decide(), Err(Stay::Cooldown { minutes_left: 50 }));
    let case = Case::after(vec![moved("feat", "c", "local", HOUR - 1)]);
    assert_eq!(case.decide(), Err(Stay::Cooldown { minutes_left: 1 }));
    let case = Case::after(vec![moved("feat", "c", "local", HOUR)]);
    assert_eq!(case.decide(), Ok("a".into()));
    // Another worktree's move does not hold this one back.
    let case = Case::after(vec![moved("other", "c", "local", MINUTE)]);
    assert_eq!(case.decide(), Ok("a".into()));
    // With the clock set back, a move from the future is a new one.
    let mut future = moved("feat", "c", "local", 0);
    future.at = NOW + HOUR;
    assert_eq!(
        Case::after(vec![future]).decide(),
        Err(Stay::Cooldown { minutes_left: 60 })
    );
}

#[test]
fn a_worktree_moves_three_times_a_day() {
    let mut moves = vec![
        moved("feat", "c", "d", 20 * HOUR),
        moved("feat", "d", "e", 10 * HOUR),
    ];
    assert_eq!(Case::after(moves.clone()).decide(), Ok("a".into()));
    moves.push(moved("feat", "e", "local", 2 * HOUR));
    assert_eq!(
        Case::after(moves.clone()).decide(),
        Err(Stay::DailyLimit { moves: 3 })
    );
    moves[0].at = NOW - 24 * HOUR;
    assert_eq!(Case::after(moves).decide(), Ok("a".into()));
}

#[test]
fn work_never_bounces_back_within_a_day() {
    // It came from `a`, so `b` is next best.
    let mut case = Case::after(vec![moved("feat", "a", "local", 2 * HOUR)]);
    assert_eq!(case.decide(), Ok("b".into()));
    case.host("b").online = false;
    assert_eq!(case.decide(), Err(Stay::WouldReturn { host: "a".into() }));
    // Sent to `a` and brought back by hand: it is not sent there again.
    case.history = Some(vec![moved("feat", "local", "a", 2 * HOUR)]);
    assert_eq!(case.decide(), Err(Stay::WouldReturn { host: "a".into() }));
    case.history = Some(vec![moved("feat", "a", "local", 24 * HOUR)]);
    assert_eq!(case.decide(), Ok("a".into()));
}

#[test]
fn agents_deciding_at_once_do_not_pile_onto_one_host() {
    let mut case = Case::new();
    let mut went = Vec::new();
    for index in 0..5 {
        let Ok(target) = case.decide() else {
            break;
        };
        case.history
            .as_mut()
            .unwrap()
            .push(moved(&format!("other-{index}"), "local", &target, 0));
        went.push(target);
    }
    assert_eq!(went, ["a", "a", "b", "b"]);
    assert_eq!(case.decide(), Err(Stay::HostTaken { host: "a".into() }));
    for made in case.history.as_mut().unwrap() {
        made.at -= 10 * MINUTE;
    }
    assert_eq!(case.decide(), Ok("a".into()));
}

/// One machine saved for two Herdr sessions shares its limits, whichever
/// entry a move named, and also for a move saved without its machine.
#[test]
fn a_machine_listed_twice_is_one_host() {
    let twice = |moves: Vec<Move>| Case {
        machines: vec![("local", "local"), ("a", "ssh:big"), ("b", "ssh:big")],
        ..Case::after(moves)
    };
    assert_eq!(twice(Vec::new()).decide(), Ok("a".into()));
    // It left `b`, so it does not go back there as `a`.
    let left = moved("feat", "b", "local", 2 * HOUR);
    let back = Err(Stay::WouldReturn { host: "a".into() });
    assert_eq!(twice(vec![left.clone()]).decide(), back);
    // The entry it named is gone; its machine is not.
    let renamed = Move {
        from: "old".into(),
        from_machine: Some("ssh:big".into()),
        ..left
    };
    assert_eq!(twice(vec![renamed]).decide(), back);
    let arrivals = vec![
        moved("one", "local", "a", MINUTE),
        moved("two", "local", "b", MINUTE),
    ];
    assert_eq!(
        twice(arrivals).decide(),
        Err(Stay::HostTaken { host: "a".into() })
    );
}

/// What a move that never got there leaves behind is an attempt, and is
/// called that.
#[test]
fn an_attempt_is_not_told_as_a_move_that_was_made() {
    for stay in [
        Stay::Cooldown { minutes_left: 5 },
        Stay::DailyLimit { moves: 3 },
        Stay::WouldReturn { host: "a".into() },
    ] {
        let text = stay.localize();
        assert!(text.contains("began") && text.contains("finish"), "{text}");
        assert!(!text.contains("already moved"), "{text}");
    }
    let history = Stay::HistoryUnavailable.localize();
    assert!(history.contains("clears the limits"), "{history}");
}

#[test]
fn an_unavailable_history_means_staying() {
    let mut case = Case::new();
    case.history = None;
    assert_eq!(case.decide(), Err(Stay::HistoryUnavailable));
}

#[test]
fn every_reason_to_stay_has_its_own_words() {
    let host = || "studio".to_owned();
    let texts: Vec<String> = [
        Stay::Off,
        Stay::HistoryUnavailable,
        Stay::Cooldown { minutes_left: 5 },
        Stay::DailyLimit { moves: 3 },
        Stay::SourceUnknown,
        Stay::SourceNotBusy,
        Stay::NoAllowedHost,
        Stay::TargetUnknown,
        Stay::NoClearGain,
        Stay::WouldReturn { host: host() },
        Stay::HostTaken { host: host() },
        Stay::Unnamed,
        unanswered("studio"),
    ]
    .iter()
    .map(Localize::localize)
    .collect();
    let distinct: std::collections::HashSet<_> = texts.iter().collect();
    assert_eq!(distinct.len(), texts.len());
    for text in &texts {
        assert!(!text.contains("teleport-stay"), "{text}");
    }
    assert!(texts[2].contains('5') && texts[3].contains('3'));
    assert!([9, 10, 12].iter().all(|&at| texts[at].contains("studio")));
}
