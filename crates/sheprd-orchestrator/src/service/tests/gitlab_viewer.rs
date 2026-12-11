//! Whom GitLab's token signs in as is the reader the Issues scopes match: a
//! token gone or replaced never leaves the last reader's name behind.
use super::*;

#[test]
fn a_token_looked_up_again_forgets_the_last_reader() {
    let dir = tempfile::tempdir().unwrap();
    let (_service, mut worker, _host) = opened(dir.path());
    let api = gitlab::Api::new("gitlab.example.test", gitlab::Scheme::Https, &[]);
    worker.snapshot.viewer = Some("former".into());
    // Signed out: no token now, so no one to ask about.
    worker.gitlab_token = Some((api.instance.clone(), None));
    worker.gitlab_viewer_read = false;
    worker.read_gitlab_viewer(&api);
    assert_eq!(worker.snapshot.viewer, None);

    // Asked once per token: a later sync keeps what it learned.
    worker.snapshot.viewer = Some("penso".into());
    worker.read_gitlab_viewer(&api);
    assert_eq!(worker.snapshot.viewer.as_deref(), Some("penso"));
}
