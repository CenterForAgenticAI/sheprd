use super::{
    super::{CONDITIONAL_REFRESH_LEVEL, Reply, Request},
    *,
};
use crate::control::fleet::FleetId;
use sheprd_mcp::gateway::App;

/// The wire of builds at levels 2 to 4, copied as they were. Never update it.
mod old {
    use serde::{Deserialize, Serialize};
    use std::collections::{BTreeMap, BTreeSet};

    #[derive(Clone, Debug, Default, Deserialize, Serialize)]
    #[serde(rename_all = "snake_case")]
    pub enum Auth {
        #[default]
        None,
        Oauth,
        Bearer,
        Header,
    }
    #[derive(Clone, Debug, Default, Deserialize, Serialize)]
    #[serde(default, deny_unknown_fields)]
    pub struct Server {
        pub name: String,
        pub url: Option<String>,
        pub command: Option<String>,
        pub args: Vec<String>,
        pub env: BTreeMap<String, String>,
        pub secret_env: Vec<String>,
        pub workspace: bool,
        pub auth: Auth,
        pub header: Option<String>,
        pub client_id: Option<String>,
        pub enabled: bool,
        pub agents: BTreeSet<String>,
        pub tools: BTreeSet<String>,
    }
    #[derive(Clone, Debug, Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    pub struct Record {
        pub id: uuid::Uuid,
        pub server: Server,
        #[serde(default)]
        pub version: u64,
        #[serde(default)]
        pub writer: String,
        #[serde(default)]
        pub home: String,
        #[serde(default)]
        pub deleted: bool,
        #[serde(default)]
        pub shared: bool,
    }
    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    pub enum Request {
        Sync(Vec<Record>),
        Token {
            key: String,
            retry: bool,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            rejected: Option<Vec<u8>>,
        },
    }
    #[derive(Deserialize, Serialize)]
    pub enum Reply {
        Records(Vec<Record>, Vec<String>),
        Denied,
    }
}

const ME: MemberId = MemberId([1; 32]);
const PEER: MemberId = MemberId([2; 32]);
const THIRD: MemberId = MemberId([3; 32]);
const OLD: u8 = ALL_RECORDS_LEVEL - 1;
const CONFIRMED: Build = Build::Old { confirmed: true };
const UNCONFIRMED: Build = Build::Old { confirmed: false };

fn record(name: &str, writer: MemberId, change: impl FnOnce(&mut Server)) -> Record {
    let mut server = Server {
        name: name.into(),
        url: Some("https://example.org/mcp".into()),
        enabled: true,
        ..Server::default()
    };
    change(&mut server);
    let mut r = Record::new(server);
    r.shared = true;
    r.writer = writer.to_string();
    r.home = writer.to_string();
    r.version = 4;
    r
}
fn header(s: &mut Server) {
    s.auth = Auth::Header;
    s.header = Some("X-Key".into());
}
fn headers(s: &mut Server) {
    header(s);
    s.headers = vec!["Authorization".into()];
}
fn settings(servers: Vec<Record>) -> Settings {
    let mut s = Settings {
        sync: true,
        ..Settings::default()
    };
    s.bind_fleet(FleetId([9; 32]).to_string(), ME.to_string())
        .unwrap();
    s.merge(servers).unwrap();
    s
}
/// The record as it is before it used a field old builds do not know.
fn before(r: &Record, writer: MemberId, version: u64) -> Record {
    let mut r = r.clone();
    r.server.headers.clear();
    r.writer = writer.to_string();
    r.version = version;
    r
}
fn receive(
    s: &mut Settings,
    next: Record,
    build: Build,
    level: impl Fn(MemberId) -> Option<u8>,
) -> bool {
    let mut incoming = vec![next];
    let ask = keep_unseen(s, &mut incoming, PEER, build, level);
    s.merge(incoming).unwrap();
    ask
}

fn every_new_kind() -> Vec<Record> {
    vec![
        record("headers", ME, headers),
        record("standard", ME, |s| {
            s.auth = Auth::Header;
            s.header = Some("Authorization".into());
        }),
        record("params", ME, |s| {
            s.auth = Auth::Header;
            s.params = vec!["key".into()];
        }),
        record("app", ME, |s| {
            s.auth = Auth::Oauth;
            s.app = App {
                scope: Some("read".into()),
                ..App::default()
            };
        }),
        record("machine", ME, |s| {
            s.auth = Auth::ClientCredentials;
            s.client_id = Some("client".into());
            s.app.client_auth = sheprd_mcp::client::ClientAuth::Basic;
        }),
        record("query", ME, |s| {
            s.url = Some("https://example.org/mcp?region=eu".into());
        }),
        record("lan", ME, |s| s.url = Some("http://nas.lan/mcp".into())),
    ]
}

#[test]
fn an_old_build_gets_every_record_it_reads_and_none_that_breaks_the_exchange() {
    let plain = record("plain", ME, header);
    let mut all = every_new_kind();
    all.push(plain.clone());

    let request = Request::Sync(Records(for_old_build(all.clone())));
    let bytes = serde_json::to_vec(&request.for_level(OLD).unwrap()).unwrap();
    let old::Request::Sync(read) = serde_json::from_slice(&bytes).unwrap() else {
        panic!("not a sync");
    };
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].id, plain.id);
    assert_eq!(read[0].server.header.as_deref(), Some("X-Key"));

    let reply = Reply::Records(Records(for_old_build(all.clone())), vec!["key".into()]);
    let bytes = serde_json::to_vec(&reply).unwrap();
    assert!(matches!(
        serde_json::from_slice(&bytes).unwrap(),
        old::Reply::Records(read, recent) if read.len() == 1 && recent == ["key"]
    ));

    // Unfiltered, one such record loses the whole exchange.
    let bytes = serde_json::to_vec(&Reply::Records(Records(all), Vec::new())).unwrap();
    assert!(serde_json::from_slice::<old::Reply>(&bytes).is_err());
}

#[test]
fn a_record_without_new_fields_keeps_its_wire_form() {
    let r = record("plain", ME, header);
    let sent = serde_json::to_value(&r).unwrap();
    let read: old::Record = serde_json::from_value(sent.clone()).unwrap();
    assert_eq!(serde_json::to_value(read).unwrap(), sent);
}

#[test]
fn current_builds_exchange_every_record() {
    let mut all = every_new_kind();
    all.push(record("plain", ME, header));
    assert_eq!(settings(all.clone()).servers.len(), all.len());
    let request = Request::Sync(Records(all.clone()))
        .for_level(ALL_RECORDS_LEVEL)
        .unwrap();
    let bytes = serde_json::to_vec(&request).unwrap();
    let Request::SyncAll(Records(read)) = serde_json::from_slice(&bytes).unwrap() else {
        panic!("not a full sync");
    };
    assert_eq!(read, all);
    // An old build refuses the request itself, so it is never sent one.
    assert!(serde_json::from_slice::<old::Request>(&bytes).is_err());
    for level in [super::super::MCP_LEVEL, CONDITIONAL_REFRESH_LEVEL, OLD] {
        let request = Request::Sync(Records::default()).for_level(level).unwrap();
        assert!(matches!(request, Request::Sync(_)));
    }
}

#[test]
fn an_old_build_is_read_both_ways() {
    let r = before(&record("plain", PEER, header), PEER, 7);
    let theirs: old::Record = serde_json::from_value(serde_json::to_value(&r).unwrap()).unwrap();
    let bytes = serde_json::to_vec(&old::Request::Sync(vec![theirs.clone()])).unwrap();
    let Request::Sync(Records(read)) = serde_json::from_slice(&bytes).unwrap() else {
        panic!("not a sync");
    };
    assert_eq!(read, std::slice::from_ref(&r));
    let bytes = serde_json::to_vec(&old::Reply::Records(vec![theirs], Vec::new())).unwrap();
    assert!(matches!(
        serde_json::from_slice(&bytes).unwrap(),
        Reply::Records(Records(read), _) if read == [r]
    ));
}

#[test]
fn a_record_from_a_newer_build_is_skipped_alone() {
    let r = record("plain", PEER, header);
    let good = serde_json::to_value(&r).unwrap();
    let mut field = good.clone();
    field["server"]["quantum"] = true.into();
    let mut auth = good.clone();
    auth["server"]["auth"] = "passkey".into();
    let sent = serde_json::json!([field, 7, good, auth, null]);
    for wire in [
        serde_json::json!({"Sync": sent}),
        serde_json::json!({"SyncAll": sent}),
    ] {
        let (Request::Sync(Records(read)) | Request::SyncAll(Records(read))) =
            serde_json::from_value(wire).unwrap()
        else {
            panic!("not a sync");
        };
        assert_eq!(read, std::slice::from_ref(&r));
    }
    let reply = serde_json::from_value(serde_json::json!({"Records": [sent, []]})).unwrap();
    assert!(matches!(reply, Reply::Records(Records(read), _) if read == [r]));
    assert!(serde_json::from_value::<Request>(serde_json::json!({"Sync": 1})).is_err());
}

#[test]
fn an_old_build_cannot_overwrite_or_delete_what_it_was_not_sent() {
    let mine = record("issues", ME, headers);
    for deleted in [false, true] {
        let mut s = settings(vec![mine.clone()]);
        let mut edit = before(&mine, PEER, 9);
        edit.deleted = deleted;

        // It may have been updated since: keep ours, and ask it.
        assert!(receive(&mut s, edit.clone(), UNCONFIRMED, |_| Some(OLD)));
        assert_eq!(s.servers, std::slice::from_ref(&mine));
        // It is old for sure: ours now outranks its edit everywhere.
        assert!(!receive(&mut s, edit.clone(), CONFIRMED, |_| Some(OLD)));
        assert_eq!(s.servers[0].server, mine.server);
        assert!(!s.servers[0].deleted);
        assert_eq!(s.servers[0].version, 10);
        assert_eq!(s.servers[0].writer, mine.writer);

        // Updated, it sends the same edit as a current build, and loses.
        assert!(!receive(&mut s, edit.clone(), Build::Current, |_| None));
        assert_eq!(s.servers[0].server, mine.server);
        // A computer that only ever saw the old edit takes ours.
        let mut other = settings(vec![edit]);
        other.merge(s.servers.clone()).unwrap();
        assert_eq!(other.servers, s.servers);
    }
    let mut s = settings(vec![mine.clone()]);
    receive(&mut s, before(&mine, PEER, u64::MAX), CONFIRMED, |_| None);
    assert_eq!(s.servers, [mine]);
}

#[test]
fn an_old_edit_passed_on_by_another_computer_loses_too() {
    let mine = record("issues", ME, headers);
    let edit = before(&mine, THIRD, 9);
    for build in [Build::Current, UNCONFIRMED, CONFIRMED] {
        let mut s = settings(vec![mine.clone()]);
        assert!(!receive(&mut s, edit.clone(), build, |_| Some(OLD)));
        assert_eq!(s.servers, std::slice::from_ref(&mine));
    }
    // An old build cannot say whether an unknown writer is current.
    let mut s = settings(vec![mine.clone()]);
    receive(&mut s, edit, CONFIRMED, |_| None);
    assert_eq!(s.servers, [mine]);
}

#[test]
fn a_current_build_still_removes_new_fields_and_servers() {
    let mine = record("issues", ME, headers);
    for deleted in [false, true] {
        let mut edit = before(&mine, PEER, 5);
        edit.deleted = deleted;
        let mut s = settings(vec![mine.clone()]);
        receive(&mut s, edit.clone(), Build::Current, |_| None);
        assert_eq!(s.servers, std::slice::from_ref(&edit));

        // Also when an old build is what brings it.
        edit.writer = THIRD.to_string();
        let mut s = settings(vec![mine.clone()]);
        receive(&mut s, edit.clone(), CONFIRMED, |_| Some(ALL_RECORDS_LEVEL));
        assert_eq!(s.servers, [edit]);
    }
}

#[test]
fn a_removal_reaches_old_builds_without_the_fields_they_reject() {
    let mut gone = record("issues", ME, headers);
    let copy = before(&gone, ME, 3);
    gone.deleted = true;
    let sent = for_old_build(vec![gone.clone()]);
    let bytes = serde_json::to_vec(&sent).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("example.org"));
    let read: Vec<old::Record> = serde_json::from_slice(&bytes).unwrap();
    assert!(read[0].deleted && read[0].id == gone.id && read[0].version == gone.version);

    // Merging has not changed since, so it stands in for an old build here.
    let mut s = settings(vec![copy]);
    s.merge(sent.clone()).unwrap();
    assert!(s.active().next().is_none());
    // Back at a computer that has the whole record, nothing changes.
    let mut s = settings(vec![gone.clone()]);
    s.merge(sent).unwrap();
    assert_eq!(s.servers, [gone]);
}
