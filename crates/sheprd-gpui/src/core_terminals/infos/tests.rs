use super::*;
use sheprd_backend::RunState;
use sheprd_client::protocol::AgentStatus;

fn info(name: &str) -> TerminalInfo {
    TerminalInfo {
        agent: AgentStatus::Unknown,
        cwd: None,
        foreground: None,
        id: TerminalId::new(name).unwrap(),
        labels: Default::default(),
        name: None,
        reporter: None,
        state: RunState::Running,
        title: None,
    }
}

/// Delivers `list` as the answer to a read already on its way.
fn answer(infos: &mut Infos, list: Vec<TerminalInfo>) -> bool {
    let (send, receive) = sync_channel(1);
    send.send(Listed {
        core: Some(Ok(list)),
        ..Default::default()
    })
    .unwrap();
    let asked = Instant::now();
    infos.pending = Some((asked, receive));
    infos.last = Some(asked);
    infos.poll(None, None, None, Instant::now())
}

#[test]
fn a_started_terminal_is_known_at_once() {
    let mut infos = Infos::default();
    let started = infos.insert(info("t1"));
    assert_eq!(infos.get(&started.id), Some(&started));
}

#[test]
fn a_started_terminal_outlives_one_list_that_missed_it() {
    let mut infos = Infos::default();
    infos.insert(info("t2"));
    // A list asked for before the start names only the older terminal.
    assert!(answer(&mut infos, vec![info("t1")]));
    assert!(infos.get(&TerminalId::new("t2").unwrap()).is_some());
    assert!(infos.get(&TerminalId::new("t1").unwrap()).is_some());
    // The next one is the truth: a terminal it does not name is gone.
    assert!(answer(&mut infos, vec![info("t1")]));
    assert!(infos.get(&TerminalId::new("t2").unwrap()).is_none());
}

#[test]
fn a_started_terminal_is_starting_until_a_list_names_its_foreground() {
    let mut infos = Infos::default();
    let id = infos.insert_started(info("t2")).id;
    // A list asked for before the start, then one that cannot tell yet.
    answer(&mut infos, Vec::new());
    assert!(infos.is_starting(&id));
    answer(&mut infos, vec![info("t2")]);
    assert!(infos.is_starting(&id));
    let mut named = info("t2");
    named.foreground = Some(sheprd_backend::Process {
        name: "zsh".into(),
        pid: 7,
        argv: vec!["zsh".into()],
    });
    answer(&mut infos, vec![named]);
    assert!(!infos.is_starting(&id));
    // Losing the foreground later does not make it a start again.
    answer(&mut infos, vec![info("t2")]);
    assert!(!infos.is_starting(&id));
}

#[test]
fn a_list_is_dated_by_when_it_was_asked_for() {
    let mut infos = Infos::default();
    assert_eq!(infos.read_at(), None);
    let (send, receive) = sync_channel(1);
    send.send(Listed {
        core: Some(Ok(Vec::new())),
        ..Default::default()
    })
    .unwrap();
    let asked = Instant::now() - Duration::from_secs(3);
    infos.pending = Some((asked, receive));
    infos.last = Some(Instant::now());
    infos.poll(None, None, None, Instant::now());
    assert_eq!(infos.read_at(), Some(asked));
}

#[test]
fn a_list_counts_only_for_the_backend_that_gave_it() {
    let mut infos = Infos::default();
    let terminals = ["t1", "sheprd-a", "rex:a:b"].map(|id| TerminalId::new(id).unwrap());
    let listed = |infos: &Infos| terminals.each_ref().map(|id| infos.has_listed(id));
    assert_eq!(listed(&infos), [false; 3]);
    answer(&mut infos, Vec::new());
    assert_eq!(listed(&infos), [true, false, false]);
}

#[cfg(feature = "tmux")]
#[test]
fn a_failed_core_list_does_not_hide_tmux_changes() {
    let mut infos = Infos::default();
    let tmux = sheprd_tmux::Tmux::named_id("secondary").unwrap();
    infos.list_for_test(vec![info("t1")]);
    let (send, receive) = sync_channel(1);
    send.send(Listed {
        core: Some(Err(sheprd_tmux::Error::Invalid.into())),
        sheprd: None,
        tmux: Some(Ok(vec![info(tmux.as_str())])),
    })
    .unwrap();
    infos.pending = Some((Instant::now(), receive));
    assert!(infos.poll(None, None, None, Instant::now()));
    assert!(infos.get(&tmux).is_some());
    assert_eq!(
        infos
            .core_terminals()
            .map(|info| info.id.as_str())
            .collect::<Vec<_>>(),
        ["t1"]
    );
    assert!(infos.get(&TerminalId::new("t1").unwrap()).is_some());
}
