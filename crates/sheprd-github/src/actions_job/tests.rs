use super::*;

fn parse(value: serde_json::Value) -> Job {
    serde_json::from_value::<RawJob>(value).unwrap().into()
}

#[test]
fn a_timed_out_job_names_the_step_it_was_cancelled_on() {
    let job = parse(serde_json::json!({
        "status": "completed",
        "conclusion": "cancelled",
        "steps": [
            {"number": 1, "name": "Set up job", "status": "completed", "conclusion": "success",
             "started_at": "2026-12-08T10:00:00Z", "completed_at": "2026-12-08T10:00:02Z"},
            {"number": 5, "name": "Run cargo nextest", "status": "completed", "conclusion": "cancelled",
             "started_at": "2026-12-08T10:01:00Z", "completed_at": "2026-12-08T11:01:00Z"},
            {"number": 6, "name": "Upload test report", "status": "completed", "conclusion": "skipped"}
        ]
    }));
    let culprit = job.culprit().unwrap();
    assert_eq!(culprit.name, "Run cargo nextest");
    assert_eq!(culprit.state, StepState::Cancelled);
    assert_eq!(culprit.elapsed(Utc::now()), Some(Duration::from_secs(3600)));
    assert_eq!(job.steps[2].state, StepState::Skipped);
}

#[test]
fn a_failure_outranks_a_cancelled_step_and_a_running_one_shows_its_time_so_far() {
    let job = parse(serde_json::json!({"steps": [
        {"number": 1, "name": "Build", "status": "in_progress", "conclusion": null,
         "started_at": "2026-12-08T10:00:00Z"},
        {"number": 2, "name": "Cleanup", "status": "completed", "conclusion": "cancelled"},
        {"number": 3, "name": "Test", "status": "completed", "conclusion": "failure"}
    ]}));
    assert_eq!(job.culprit().unwrap().name, "Test");
    let now = DateTime::parse_from_rfc3339("2026-12-08T10:06:00Z")
        .unwrap()
        .with_timezone(&Utc);
    assert_eq!(job.steps[0].elapsed(now), Some(Duration::from_secs(360)));
    assert_eq!(job.steps[1].elapsed(now), None);
}

#[test]
fn step_names_are_one_bounded_line_and_steps_are_capped() {
    let steps: Vec<_> = (0..MAX_STEPS + 10)
        .map(|number| serde_json::json!({"number": number, "name": "a\nb\u{202e}c"}))
        .collect();
    let job = parse(serde_json::json!({ "steps": steps }));
    assert_eq!(job.steps.len(), MAX_STEPS);
    assert_eq!(job.steps[0].name, "a bc");
    assert_eq!(job.steps[0].state, StepState::Queued);
    let long = parse(serde_json::json!({"steps": [{"name": "x".repeat(500)}]}));
    assert_eq!(long.steps[0].name.chars().count(), MAX_NAME);
}
