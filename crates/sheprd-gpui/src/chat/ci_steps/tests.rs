use super::*;

fn job() -> Job {
    Job::default()
}

#[test]
fn a_finished_job_is_read_once_and_a_running_one_again_later() {
    let mut steps = CiSteps::default();
    let now = Instant::now();
    assert!(steps.due(1, Outcome::Failed, now));
    steps.start(1);
    assert_eq!(steps.steps(1), Steps::Loading);
    assert!(!steps.due(1, Outcome::Failed, now));
    steps.finish(1, Outcome::Failed, Ok(job()), now);
    assert!(matches!(steps.steps(1), Steps::Loaded(_)));
    assert!(!steps.due(1, Outcome::Failed, now + Duration::from_secs(3600)));

    steps.finish(2, Outcome::Pending, Ok(job()), now);
    assert!(!steps.due(2, Outcome::Pending, now + Duration::from_secs(5)));
    assert!(steps.due(2, Outcome::Pending, now + RUNNING_EVERY));
    // A running job that finished is read once more, at once.
    assert!(steps.due(2, Outcome::Failed, now + Duration::from_secs(5)));
}

#[test]
fn an_unreadable_job_says_so_waits_and_keeps_earlier_steps() {
    let mut steps = CiSteps::default();
    let now = Instant::now();
    steps.start(1);
    steps.finish(
        1,
        Outcome::Failed,
        Err(sheprd_github::Error::Status(404)),
        now,
    );
    assert_eq!(steps.steps(1), Steps::Unavailable);
    assert!(!steps.due(1, Outcome::Failed, now + Duration::from_secs(10)));
    assert!(steps.due(1, Outcome::Failed, now + RETRY));

    steps.finish(2, Outcome::Pending, Ok(job()), now);
    steps.finish(
        2,
        Outcome::Pending,
        Err(sheprd_github::Error::Status(502)),
        now,
    );
    assert!(matches!(steps.steps(2), Steps::Loaded(_)));
}

#[test]
fn reads_in_flight_and_kept_jobs_are_bounded() {
    let mut steps = CiSteps::default();
    let now = Instant::now();
    for job in 0..MAX_IN_FLIGHT as u64 {
        steps.start(job);
    }
    assert!(!steps.due(99, Outcome::Failed, now));
    let mut steps = CiSteps::default();
    for job in 0..(MAX_JOBS as u64 + 10) {
        steps.finish(
            job,
            Outcome::Failed,
            Ok(Job::default()),
            now + Duration::from_secs(job),
        );
    }
    assert_eq!(steps.jobs.len(), MAX_JOBS);
    assert!(!steps.jobs.contains_key(&0));
}

#[test]
fn failed_checks_are_listed_before_running_ones() {
    let pr = crate::pull_request::fixture().unwrap();
    let names: Vec<_> = shown_checks(&pr).iter().map(|check| check.name).collect();
    assert_eq!(names, ["ci/lint", "build"]);
}
