//! Many hosts, each sampling on its own clock, draw the window together.

use super::super::{Error, GPU, INTERVAL, Monitor, Reading, SystemLoad, Timed, gpu_wanted};
use super::Sample;
use crate::{
    host_feed::{Feed, Pool},
    usage::Host,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const FRAME: Duration = Duration::from_millis(16);

/// `count` remote hosts whose answers the test publishes itself.
fn hosts(count: usize) -> (SystemLoad, Vec<Host>, Vec<Arc<Feed<Timed>>>) {
    let pool = Pool::default();
    let mut load = SystemLoad::default();
    let mut hosts = Vec::new();
    let mut feeds = Vec::new();
    for index in 0..count {
        let host = Host::Ssh(format!("build-{index:02}"));
        let worker = pool.read(&host, 4, |feed| {
            feeds.push(feed);
            true
        });
        load.monitors.insert(
            host.clone(),
            Monitor {
                worker,
                reading: Reading::default(),
            },
        );
        hosts.push(host);
    }
    (load, hosts, feeds)
}

fn sample(cpu: f32) -> crate::Result<Timed> {
    Ok(Timed {
        began: Instant::now(),
        sample: Sample {
            cpu: Some(cpu),
            ..Sample::default()
        },
    })
}

#[test]
fn an_answer_kept_from_before_a_request_is_not_newer_than_it() {
    // As when a window joins a sampler whose last answer is from before
    // this computer slept: it hears that answer only now.
    let (mut load, hosts, feeds) = hosts(1);
    assert!(feeds[0].publish(sample(1.)));
    std::thread::sleep(Duration::from_millis(2));
    let requested = Instant::now();
    load.poll_at(hosts.clone(), false, requested);
    let reading = load.get(&hosts[0]).unwrap();
    assert!(reading.latest().is_some());
    assert!(!reading.sampled_since(requested));
    assert!(feeds[0].publish(sample(2.)));
    load.poll_at(hosts.clone(), false, requested + FRAME);
    assert!(load.get(&hosts[0]).unwrap().sampled_since(requested));
}

#[test]
fn newer_samples_of_many_hosts_draw_once_per_interval() {
    let (mut load, hosts, feeds) = hosts(14);
    let start = Instant::now();
    for feed in &feeds {
        assert!(feed.publish(sample(1.)));
    }
    assert!(
        load.poll_at(hosts.clone(), false, start),
        "first samples show at once"
    );
    // Each host's next sample lands on a frame of its own.
    let mut at = start;
    let mut draws = 0;
    for (index, feed) in feeds.iter().enumerate() {
        assert!(feed.publish(sample(index as f32)));
        at += FRAME;
        draws += usize::from(load.poll_at(hosts.clone(), false, at));
    }
    assert_eq!(draws, 0, "newer samples wait for the interval");
    assert_eq!(
        load.get(&hosts[13])
            .and_then(Reading::latest)
            .and_then(|s| s.cpu),
        Some(13.),
        "but are taken meanwhile"
    );
    assert!(
        load.poll_at(hosts.clone(), false, start + INTERVAL),
        "all are drawn together"
    );
    assert!(
        !load.poll_at(hosts, false, start + INTERVAL + FRAME),
        "nothing is left to draw"
    );
}

#[test]
fn a_failure_or_a_dropped_host_draws_at_once() {
    let (mut load, hosts, feeds) = hosts(2);
    let start = Instant::now();
    for feed in &feeds {
        assert!(feed.publish(sample(1.)));
    }
    assert!(load.poll_at(hosts.clone(), false, start));
    let unreachable = Error::Remote(Box::new(sheprd_usage::Error::Unreachable.into()));
    assert!(feeds[0].publish(Err(unreachable.into())));
    assert!(
        load.poll_at(hosts.clone(), false, start + FRAME),
        "a host that stops answering shows it at once"
    );
    assert!(
        load.poll_at(hosts[1..].to_vec(), false, start + FRAME * 2),
        "so does a host no longer listed"
    );
}

#[test]
fn a_window_asking_for_the_gpu_is_not_overruled_by_one_that_does_not() {
    let (mut asking, mut stale) = (SystemLoad::default(), SystemLoad::default());
    asking.poll(std::iter::empty(), true);
    stale.poll(std::iter::empty(), false);
    stale.poll(std::iter::empty(), false);
    assert!(gpu_wanted(), "one window asking is enough");
    let id = asking.id;
    drop(asking);
    assert!(
        !GPU.lock().unwrap().contains_key(&id),
        "a closed window asks for nothing"
    );
}
