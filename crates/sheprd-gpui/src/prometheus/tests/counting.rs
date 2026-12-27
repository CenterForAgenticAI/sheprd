use super::{
    super::{
        count::{App, Plan, Plans},
        tally::Totals,
        text::render,
    },
    agent, counted, device,
};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

const SECOND: Duration = Duration::from_secs(1);

#[test]
fn two_windows_on_one_device_count_it_once() {
    let now = Instant::now();
    let one = counted([("local", device("online", vec![agent("p1", "working")]))]);
    let two = counted([
        ("local", device("online", vec![agent("p1", "working")])),
        ("mini", device("online", vec![agent("p1", "blocked")])),
    ]);
    let tally = Totals::default().merge([(now, &one), (now, &two)], App::default(), now);
    let text = render(&tally);
    assert!(text.contains("\nsheprd_windows 2\n"), "{text}");
    assert!(
        text.contains("sheprd_agents{location=\"local\",backend=\"herdr1\",state=\"working\"} 1\n")
    );
    assert!(
        text.contains("sheprd_agents{location=\"local\",backend=\"herdr1\",state=\"blocked\"} 1\n")
    );
    assert!(text.contains("sheprd_workspaces{location=\"local\",backend=\"herdr1\"} 4\n"));
}

#[test]
fn a_window_that_reaches_a_device_wins_over_one_that_does_not() {
    let now = Instant::now();
    let offline = counted([("mini", device("offline", Vec::new()))]);
    let online = counted([("mini", device("online", vec![agent("p1", "idle")]))]);
    // The one that cannot reach it counted last.
    let tally = Totals::default().merge(
        [(now, &online), (now + SECOND, &offline)],
        App::default(),
        now,
    );
    assert!(tally.devices[0].online());
}

#[test]
fn agent_time_and_changes_add_up() {
    let start = Instant::now();
    let mut totals = Totals::default();
    let mut step = |after: Duration, state| {
        let now = start + after;
        let counted = counted([("local", device("online", vec![agent("p1", state)]))]);
        totals.merge([(now, &counted)], App::default(), now)
    };
    step(Duration::ZERO, "working");
    step(SECOND * 2, "working");
    step(SECOND * 5, "blocked");
    // Asleep for an hour: nobody watched, so it counts for nothing.
    let tally = step(SECOND * 3_605, "blocked");
    let text = render(&tally);
    assert!(
        text.contains("sheprd_agent_seconds_total{state=\"working\"} 5\n"),
        "{text}"
    );
    assert!(
        text.contains("sheprd_agent_seconds_total{state=\"blocked\"} 0\n"),
        "{text}"
    );
    assert!(
        text.contains("sheprd_agent_state_changes_total{state=\"blocked\"} 1\n"),
        "{text}"
    );
    assert!(
        text.contains("sheprd_agent_state_changes_total{state=\"working\"} 0\n"),
        "{text}"
    );
}

#[test]
fn a_kind_of_agent_that_left_reads_zero() {
    let now = Instant::now();
    let mut totals = Totals::default();
    let with = counted([("local", device("online", vec![agent("p1", "idle")]))]);
    totals.merge([(now, &with)], App::default(), now);
    let without = counted([("local", device("online", Vec::new()))]);
    let text = render(&totals.merge([(now, &without)], App::default(), now));
    assert!(
        text.contains("sheprd_agents_by_kind{agent=\"claude\",state=\"idle\"} 0\n"),
        "{text}"
    );
}

#[test]
fn the_text_is_well_formed_and_names_nothing() {
    let now = Instant::now();
    let mut counted = counted([(
        "ssh:secret-host",
        device("online", vec![agent("secret-pane", "done")]),
    )]);
    counted.load = Some(crate::system_load::Sample {
        cpu: Some(50.),
        ..Default::default()
    });
    counted.plans = Plans {
        updated: Some(2.),
        windows: [(
            ("claude", "weekly"),
            Plan {
                used: 0.25,
                resets_at: Some(3.),
            },
        )]
        .into(),
    };
    let text = render(&Totals::default().merge([(now, &counted)], App::default(), now));
    assert!(!text.contains("secret"), "{text}");
    assert!(text.contains("sheprd_plan_usage_ratio{provider=\"claude\",window=\"weekly\"} 0.25\n"));
    assert!(text.contains("sheprd_host_cpu_usage_ratio 0.5\n"));
    let (mut families, mut series) = (HashSet::new(), HashSet::new());
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("# TYPE ") {
            assert!(
                families.insert(rest.split(' ').next().unwrap()),
                "{line} twice"
            );
        } else if !line.starts_with('#') {
            let (name, value) = line.rsplit_once(' ').unwrap();
            assert!(value.parse::<f64>().is_ok(), "{line}");
            assert!(
                families.contains(name.split('{').next().unwrap()),
                "{line} has no type"
            );
            assert!(series.insert(name), "{line} twice");
        }
    }
}

/// A count with every family in it.
fn full() -> crate::prometheus::tally::Tally {
    let now = Instant::now();
    let mut counted = counted([("local", device("online", vec![agent("p1", "idle")]))]);
    let memory = Some(crate::system_load::Memory { used: 1, total: 2 });
    counted.load = Some(crate::system_load::Sample {
        cpu: Some(1.),
        memory,
        cores: Some(1),
        load: Some([1.; 3]),
        disk: Some(crate::system_load::Disk {
            available: 1,
            total: 2,
        }),
        uptime: Some(1),
        gpu: Some(crate::system_load::Gpu {
            busy: Some(1.),
            memory,
            count: 1,
        }),
    });
    counted.plans = Plans {
        updated: Some(2.),
        windows: [(
            ("claude", "weekly"),
            Plan {
                used: 0.25,
                resets_at: Some(3.),
            },
        )]
        .into(),
    };
    let app = App {
        latency: Some(0.1),
        loss: Some(0.),
        phones_paired: Some(1),
        ..App::default()
    };
    Totals::default().merge([(now, &counted)], app, now)
}

/// Each family's name is in the catalog people build dashboards from. A crate
/// taken out of its repository has no catalog to check.
#[test]
fn every_family_is_in_the_catalog() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/metrics.md");
    let Ok(catalog) = std::fs::read_to_string(path) else {
        return;
    };
    let text = render(&full());
    for line in text.lines() {
        let Some(name) = line
            .strip_prefix("# TYPE ")
            .and_then(|rest| rest.split(' ').next())
        else {
            continue;
        };
        assert!(
            catalog.contains(&format!("`{name}`")),
            "docs/metrics.md lacks {name}"
        );
    }
}
