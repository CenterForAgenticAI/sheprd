//! Starting Dolt fixes its Beads source, which then syncs again at once
//! rather than after its failures' backoff; other sources keep waiting.
use super::*;

#[test]
fn a_repaired_source_forgets_its_backoff() {
    let (_service, mut worker, _) = Service::prepare(Request {
        target: ConnectTarget::Local,
        checkout: "/nowhere".into(),
        workspace_id: "w1".into(),
        token: None,
        data_root: None,
        azure_store: Default::default(),
        gitlab_store: Default::default(),
        timing: Timing::default(),
    });
    let source = |provider, repository: &str| SourceKey {
        provider,
        host: "local".into(),
        repository: repository.into(),
    };
    let (beads, github) = (
        source(Provider::Beads, "/work/app"),
        source(Provider::Github, "penso/app"),
    );
    let later = Instant::now() + Duration::from_secs(300);
    for key in [&beads, &github] {
        worker.retry.push((key.clone(), later));
        worker.failures.insert(key.clone(), 3);
    }
    let action = Action::StartDolt {
        source: beads.clone(),
    };
    worker.repaired(action.repairs().unwrap());
    assert_eq!(worker.retry, [(github.clone(), later)]);
    assert_eq!(worker.failures.keys().collect::<Vec<_>>(), [&github]);
}
