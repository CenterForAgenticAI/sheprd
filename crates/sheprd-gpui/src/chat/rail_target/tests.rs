#![allow(clippy::unwrap_used)]

use super::*;
use sheprd_chat_protocol::Agent;

fn record(dir: &Path, pane: &str, socket: &Path) -> EndpointId {
    let endpoint = EndpointId::random();
    restore::Record {
        adapter: true,
        agent: Agent::Claude,
        cwd: dir.to_owned(),
        endpoint: endpoint.clone(),
        pane: pane.into(),
        pi_program: None,
        session: "s1".into(),
        socket: socket.to_owned(),
        thread: None,
    }
    .write(dir)
    .unwrap();
    endpoint
}

fn address(endpoint: &EndpointId) -> PathBuf {
    PathBuf::from(endpoint.as_str())
}

#[test]
fn a_pane_names_its_live_chat_in_either_herdr() {
    let dir = tempfile::tempdir().unwrap();
    let server = dir.path().join("herdr.sock");
    let dead = record(dir.path(), "w1:p2", &server);
    let live = record(dir.path(), "w1:p2", &server);
    let core = record(&dir.path().join("core"), "t1c", &server);
    let up = |endpoint: &EndpointId| (*endpoint != dead).then(|| address(endpoint));

    assert_eq!(find(dir.path(), "w1:p2", &[], up).unwrap(), address(&live));
    assert_eq!(find(dir.path(), "t1c", &[], up).unwrap(), address(&core));
    // As `sheprd chat` lists it.
    assert_eq!(
        find(dir.path(), "core:t1c", &[], up).unwrap(),
        address(&core)
    );
    assert!(matches!(
        find(dir.path(), "w9:p9", &[], up),
        Err(Error::NoPaneChat(pane)) if pane == "w9:p9"
    ));
    assert!(matches!(
        find(dir.path(), "w1:p2", &[], |_| None),
        Err(Error::NoPaneChat(_))
    ));
}

#[test]
fn two_servers_with_the_pane_need_the_callers_own() {
    let dir = tempfile::tempdir().unwrap();
    let (one, two) = (dir.path().join("one.sock"), dir.path().join("two.sock"));
    record(dir.path(), "w1:p2", &one);
    let own = record(dir.path(), "w1:p2", &two);
    let up = |endpoint: &EndpointId| Some(address(endpoint));

    assert!(matches!(
        find(dir.path(), "w1:p2", &[], up),
        Err(Error::ManyPaneChats(_))
    ));
    assert_eq!(
        find(dir.path(), "w1:p2", &[two.as_os_str()], up).unwrap(),
        address(&own)
    );
}

#[test]
fn more_records_than_one_page_are_all_searched() {
    let dir = tempfile::tempdir().unwrap();
    let server = dir.path().join("herdr.sock");
    let count = restore::MAX_RECORDS + 10;
    for at in 0..count {
        record(dir.path(), &format!("w1:p{at}"), &server);
    }
    assert_eq!(records(dir.path()).len(), count);
}
