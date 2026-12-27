use crate::log_targets::LOG_TARGETS;

#[test]
fn every_sheprd_crate_the_app_links_is_logged() {
    let manifest: toml::Table = toml::from_str(include_str!("../../Cargo.toml")).unwrap();
    let dependencies = manifest["dependencies"].as_table().unwrap();
    let linked: Vec<String> = dependencies
        .keys()
        .filter(|name| name.starts_with("sheprd-"))
        .map(|name| name.replace('-', "_"))
        .collect();
    assert!(!linked.is_empty());
    for name in linked {
        assert!(LOG_TARGETS.contains(&name.as_str()), "{name} is not logged");
    }
    assert!(LOG_TARGETS.contains(&"sheprd_gpui"));
}

#[test]
fn sql_profile_reports_real_cached_reads_without_including_bound_data() {
    use std::sync::{Arc, Mutex};
    use tracing_subscriber::{Layer, Registry, layer::Context, prelude::*};

    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<String>>>);
    impl Layer<Registry> for Capture {
        fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, Registry>) {
            if event.metadata().target() == "sheprd_client::sql_log" {
                self.0.lock().unwrap().push(format!("{event:?}"));
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("traces/private-test-path.sqlite3");
    drop(sheprd_traces::Store::open(&db).unwrap());
    let capture = Capture::default();
    tracing::subscriber::with_default(tracing_subscriber::registry().with(capture.clone()), || {
        for store in [
            sheprd_traces::Store::open(&db).unwrap(),
            sheprd_traces::Store::open_read_only(&db).unwrap().unwrap(),
        ] {
            for _ in 0..1_200 {
                assert!(store.session("private-session-value").unwrap().is_none());
            }
        }
    });
    let events = capture.0.lock().unwrap();
    assert!(
        events
            .iter()
            .all(|s| !s.contains("private-session-value") && !s.contains("private-test-path"))
    );
    let samples: Vec<_> = events
        .iter()
        .filter(|s| s.contains("from sessions"))
        .collect();
    assert_eq!(samples.len(), 2, "{events:?}");
    for sample in samples {
        assert!(
            sample.contains("traces")
                && sample.contains("query_id")
                && sample.contains("stmt_vm_steps"),
            "{sample}"
        );
    }
}
