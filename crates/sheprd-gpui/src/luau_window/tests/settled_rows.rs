//! The Agent View draws its agents as the phone apps' Home does, from
//! the rows their daemons tell phones: Favorites first, then the rest in an
//! order a button rotates. Its composer opens the New worktree window filled
//! in.

use super::Data;
use super::three_pane::slot_texts;
use crate::luau_window::{Action, action};
use moonframe::moonframe_core::{Node, Part, Roots, Stack, TransitionKind, Workspace};

/// An agent whose window reads (`title`, `status`) differ from the `row` its
/// daemon tells phones, which is what the view must say.
fn agent(pane: &str, title: &str, preview: &str, date: f64, row: Vec<(&str, Data)>) -> Data {
    let mut fields = vec![
        ("title", title.into()),
        ("preview", preview.into()),
        ("computer", "m4max".into()),
        ("place", "v2 moonframe".into()),
        ("date", date.into()),
        (
            "pr",
            Data::map([
                ("number", 440.0.into()),
                ("tone", "ready".into()),
                ("color", "#1a7f37".into()),
            ]),
        ),
    ];
    fields.extend(row);
    Data::map([
        ("pane", pane.into()),
        ("endpoint", "ssh:m4max".into()),
        ("host", "m4max".into()),
        ("workspace", "w-moon".into()),
        ("project_id", "repo:sheprd".into()),
        ("project_name", "sheprd".into()),
        ("name", "claude".into()),
        ("title", "Read off the screen".into()),
        ("status", "idle".into()),
        ("preview", "❯ Ask Claude…".into()),
        ("unread", true.into()),
        ("favorite", pane.starts_with("p4").into()),
        ("row", Data::map(fields)),
    ])
}

fn agents() -> Vec<Data> {
    let state =
        |state: &str, status: &str| vec![("state", state.into()), ("status", status.into())];
    let with = |mut fields: Vec<(&'static str, Data)>, more: Vec<(&'static str, Data)>| {
        fields.extend(more);
        fields
    };
    vec![
        agent(
            "p1",
            "Continue all three tracks",
            "All three tracks completed.",
            10.,
            with(
                state("idle", "done"),
                vec![("finished", true.into()), ("clock", "3m ago".into())],
            ),
        ),
        // A working agent is the newest, so Recent and Priority differ.
        agent(
            "p2",
            "Look at the Android listing",
            "Reading the rows",
            20.,
            with(state("working", "working"), vec![("clock", "4m".into())]),
        ),
        agent(
            "p3",
            "Approve the push",
            "May I push?",
            5.,
            with(state("asking", "blocked"), vec![("time", "5m".into())]),
        ),
        agent(
            "p4",
            "The starred one",
            "Two suites left.",
            1.,
            with(
                state("idle", "idle"),
                vec![("running", 2.0.into()), ("time", "26m".into())],
            ),
        ),
    ]
}

fn settled_stream_texts() -> Vec<String> {
    slot_texts(&settled_stream(false), "settled_agents")
}

/// The Agent View over four agents of one linked worktree on m4max.
fn settled_stream(hide_host: bool) -> Workspace {
    settled_stream_of(agents(), hide_host)
}

fn settled_stream_of(agents: Vec<Data>, hide_host: bool) -> Workspace {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    let fields = vec![
        ("id", "w-moon".into()),
        ("endpoint", "ssh:m4max".into()),
        ("host", "m4max".into()),
        ("project_id", "repo:sheprd".into()),
        ("project_name", "sheprd".into()),
        ("repo", "sheprd".into()),
        ("label", "v2 moonframe".into()),
        ("branch", "worktree/misty-meadow-227a".into()),
        ("linked", true.into()),
        ("pr", "#440".into()),
    ];
    // The host lists the same checkout again, without the merged list's
    // project id, as a device's own rows do.
    let own = fields
        .iter()
        .filter(|(key, _)| *key != "project_id")
        .cloned()
        .collect::<Vec<_>>();
    let ws = Data::map(fields);
    workspace.set_host(
        "sheprd",
        Data::map([
            ("moonframe_layouts", true.into()),
            ("section", false.into()),
            ("sidebar_visible", true.into()),
            ("multi", true.into()),
            ("hide_host", hide_host.into()),
            (
                "devices",
                Data::List(vec![Data::map([
                    ("id", "ssh:m4max".into()),
                    ("label", "m4max".into()),
                    ("workspaces", Data::List(vec![Data::map(own)])),
                ])]),
            ),
            ("workspaces", Data::List(vec![ws])),
            ("agents", Data::List(agents)),
        ]),
    );
    workspace.send(
        "shell",
        "shell",
        Data::map([("set_window_layout", "settled_stream".into())]),
    );
    workspace.flush();
    workspace
}

#[test]
fn rows_say_what_the_phones_say() {
    let texts = settled_stream_texts();
    for expected in [
        "Continue all three tracks",
        "All three tracks completed.",
        "v2 moonframe",
        "m4max",
        "#440",
        "Finished 3m ago",
        "Reading the rows",
        "Working · 4m",
        "May I push?",
        "Question · needs an answer",
        "5m",
        "Idle · 2 still running",
        "26m",
    ] {
        assert!(
            texts.iter().any(|text| text == expected),
            "missing `{expected}` in {texts:?}"
        );
    }
    // Not the window's own reading of the agent's screen.
    for scraped in ["Read off the screen", "❯ Ask Claude…"] {
        assert!(!texts.iter().any(|text| text == scraped), "{texts:?}");
    }
}

/// The view's headings and titles, in order.
fn outline(workspace: &Workspace) -> Vec<String> {
    let shown = [
        "Favorites",
        "The starred one",
        "Needs you",
        "Approve the push",
        "Done",
        "Continue all three tracks",
        "Working",
        "Look at the Android listing",
        "Recent",
        "v2 moonframe · m4max",
    ];
    slot_texts(workspace, "settled_agents")
        .into_iter()
        .filter(|text| shown.contains(&text.as_str()))
        .collect()
}

fn tell(workspace: &mut Workspace, message: Data) {
    workspace.send("settled_agents", "settled_agents", message);
    workspace.flush();
}

#[test]
fn only_what_needs_you_comes_before_favorites() {
    let mut workspace = settled_stream(false);
    let orders: [&[&str]; 3] = [
        &[
            "Needs you",
            "Approve the push",
            "Favorites",
            "The starred one",
            "Done",
            "Continue all three tracks",
            "Working",
            "Look at the Android listing",
        ],
        // The sort button's own label comes before the list.
        &[
            "Favorites",
            "The starred one",
            "Recent",
            "Look at the Android listing",
            "Continue all three tracks",
            "Approve the push",
        ],
        &[
            "Favorites",
            "The starred one",
            "v2 moonframe · m4max",
            "Look at the Android listing",
            "Continue all three tracks",
            "Approve the push",
        ],
    ];
    for order in orders {
        let seen = outline(&workspace);
        let listed = seen
            .iter()
            .skip_while(|text| *text != order[0])
            .collect::<Vec<_>>();
        assert_eq!(listed, order.iter().collect::<Vec<_>>());
        tell(&mut workspace, Data::map([("cycle_sort", true.into())]));
    }
}

#[test]
fn a_starred_agent_that_needs_you_lists_there() {
    let mut agents = agents();
    agents.push(agent(
        "p4-asks",
        "Pick a name",
        "Which one?",
        9.,
        vec![("state", "asking".into()), ("status", "blocked".into())],
    ));
    let texts = slot_texts(&settled_stream_of(agents, false), "settled_agents");
    let at = |wanted: &str| texts.iter().position(|text| text == wanted);
    assert!(at("Needs you") < at("Pick a name"), "{texts:?}");
    assert!(at("Pick a name") < at("Approve the push"), "{texts:?}");
    assert!(at("Approve the push") < at("Favorites"), "{texts:?}");
    assert!(at("Favorites") < at("The starred one"), "{texts:?}");
}

#[test]
fn a_section_folds_and_keeps_its_count() {
    let mut workspace = settled_stream(false);
    tell(&mut workspace, Data::map([("fold", "favorites".into())]));
    let texts = slot_texts(&workspace, "settled_agents");
    let count = texts.iter().skip_while(|text| *text != "Favorites").nth(1);
    assert_eq!(count.map(String::as_str), Some("1"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "The starred one"));
    tell(&mut workspace, Data::map([("fold", "favorites".into())]));
    assert!(outline(&workspace).contains(&"The starred one".to_owned()));
}

/// The daemon knows of a question before the pane, still idle, reports it.
#[test]
fn an_agent_whose_row_asks_is_never_filtered_out_or_settled() {
    let mut agents = agents();
    // Read already, so only its question keeps it listed.
    let Data::Map(asking) = &mut agents[2] else {
        panic!("an agent is a map");
    };
    asking.insert("unread".into(), false.into());
    let mut workspace = settled_stream_of(agents, false);
    let listed = |workspace: &Workspace| {
        let seen = outline(workspace);
        let at = seen.iter().position(|text| text == "Needs you");
        at.and_then(|at| seen.get(at + 1).cloned())
    };
    assert_eq!(listed(&workspace).as_deref(), Some("Approve the push"));
    tell(
        &mut workspace,
        Data::map([("settle", "ssh:m4max/p3".into())]),
    );
    assert_eq!(listed(&workspace).as_deref(), Some("Approve the push"));
    tell(&mut workspace, Data::map([("toggle_unread", true.into())]));
    assert_eq!(listed(&workspace).as_deref(), Some("Approve the push"));
}

/// The stacks of `class` in `node`, top to bottom.
fn stacks<'a>(node: &'a Node, class: &str, found: &mut Vec<&'a Stack>) {
    let children = match node {
        Node::Stack(stack) => {
            if stack.look.class.iter().any(|name| name == class) {
                found.push(stack);
            }
            &stack.children
        }
        Node::Popover(popover) => &popover.anchor,
        Node::List(list) => &list.rows,
        _ => return,
    };
    for child in children {
        stacks(child, class, found);
    }
}

/// The parts of the Agent View drawn with `class`.
fn parts<'a>(workspace: &'a Workspace, class: &str) -> Vec<&'a Stack> {
    let view = workspace
        .slot("settled_agents")
        .and_then(|slot| slot.view())
        .unwrap_or_else(|| panic!("missing the Agent View's view"));
    let mut found = Vec::new();
    stacks(view, class, &mut found);
    found
}

#[test]
fn search_fills_its_own_row_above_sort_and_filter() {
    let mut workspace = settled_stream(false);
    for width in [220., 460.] {
        tell(
            &mut workspace,
            Data::map([("measured", "width".into()), ("width", width.into())]),
        );
        let rails = parts(&workspace, "mf-settled-rail");
        let [rail] = rails.as_slice() else {
            panic!("expected one agent list");
        };
        let [Node::Stack(search), Node::Stack(controls), ..] = rail.children.as_slice() else {
            panic!("missing search and controls");
        };
        let [Node::Input(input)] = search.children.as_slice() else {
            panic!("search should have the full row");
        };
        assert_eq!(input.id.as_deref(), Some("settled-search"));
        assert!(input.grow && input.width.is_none());
        assert!(matches!(
            controls.children.as_slice(),
            [Node::Stack(_), Node::Popover(_)]
        ));
    }
}

#[test]
fn selected_row_leads_with_the_space_and_keeps_the_pr_beside_it() {
    use moonframe::moonframe_core::{Text, Weight};

    fn labels<'a>(stack: &'a Stack, found: &mut Vec<&'a Text>) {
        for node in &stack.children {
            match node {
                Node::Stack(child) => labels(child, found),
                Node::Text(text) => found.push(text),
                _ => {}
            }
        }
    }

    let mut agents = agents();
    let Data::Map(agent) = &mut agents[0] else {
        panic!("an agent is a map");
    };
    agent.insert("focused".into(), true.into());
    agent.insert("unread".into(), false.into());
    agents.truncate(1);
    let mut workspace = settled_stream_of(agents, false);
    workspace.set_host(
        "sheprd_theme",
        Data::map([
            ("accent", "#a32c9e".into()),
            ("foreground", "#212121".into()),
            ("subtext", "#555555".into()),
        ]),
    );
    workspace.flush();
    let rows = parts(&workspace, "mf-stream-selected");
    assert_eq!(rows.len(), 1);
    assert!(rows[0].look.style.background.is_some());
    let mut texts = Vec::new();
    labels(rows[0], &mut texts);
    let [space, pr, title, preview, ..] = texts.as_slice() else {
        panic!("missing row labels: {texts:?}");
    };
    assert_eq!(space.text, "v2 moonframe");
    assert!(space.truncate);
    assert_eq!(space.weight, Some(Weight::Bold));
    assert_eq!(pr.text, "#440");
    assert_eq!(title.text, "Continue all three tracks");
    assert_eq!(title.weight, Some(Weight::Medium));
    assert_eq!(preview.text, "All three tracks completed.");
    assert!(preview.tone.is_none());
    assert!(preview.look.style.color.is_some());
}

#[test]
fn the_status_ends_the_row_with_the_phone_s_mark() {
    let workspace = settled_stream(false);
    let marks = parts(&workspace, "mf-stream-status")
        .iter()
        .map(|status| match status.children.as_slice() {
            [Node::Icon(icon), Node::Text(_)] => Some((icon.name.name(), icon.spin)),
            [Node::Stack(_), Node::Text(_)] => None,
            other => panic!("a mark, then the word: {other:?}"),
        })
        .collect::<Vec<_>>();
    // Needs you and done have a dot; something the starred agent between them
    // started still runs, and the working agent has the turning orbit.
    assert_eq!(
        marks,
        [
            None,
            Some(("app-status-background", false)),
            None,
            Some(("app-status-orbit", true))
        ]
    );
}

#[test]
fn rows_keep_their_key_as_the_order_changes_so_they_can_move() {
    let mut workspace = settled_stream(false);
    let keys = |workspace: &Workspace| {
        parts(workspace, "mf-stream-item")
            .iter()
            .filter_map(|row| row.key.clone())
            .filter(|key| key.starts_with("ag2"))
            .collect::<Vec<_>>()
    };
    let before = keys(&workspace);
    assert_eq!(before.len(), 4);
    workspace.send(
        "settled_agents",
        "settled_agents",
        Data::map([("cycle_sort", true.into())]),
    );
    workspace.flush();
    let mut after = keys(&workspace);
    assert_ne!(before, after, "Recent has another order");
    let mut sorted = before;
    sorted.sort();
    after.sort();
    assert_eq!(sorted, after);
}

/// The rows a `ui.list` under `node` holds itself.
fn list_rows<'a>(node: &'a Node, found: &mut Vec<&'a Node>) {
    match node {
        Node::List(list) => found.extend(&list.rows),
        Node::Stack(stack) => {
            for child in &stack.children {
                list_rows(child, found);
            }
        }
        _ => {}
    }
}

/// Moonframe eases a list's own row to a new place only when it has a key
/// and its rules, resolved as here, give it a transition that takes time.
/// Its tests cover the motion (`e2e/list_leaving.rs`, `render/list/moving`);
/// this one, that the app's stylesheet asks for it.
#[test]
fn every_row_has_a_transition_to_move_with() {
    let workspace = settled_stream(false);
    let slot = workspace
        .slot("settled_agents")
        .unwrap_or_else(|| panic!("missing the settled_agents slot"));
    let view = slot
        .view()
        .unwrap_or_else(|| panic!("missing the Agent View's view"));
    let mut rows = Vec::new();
    list_rows(view, &mut rows);
    // Four agents under their headings.
    assert!(rows.len() > 4, "{} rows", rows.len());
    for row in rows {
        let Node::Stack(stack) = row else {
            panic!("a row that cannot move: {row:?}");
        };
        assert!(stack.key.is_some(), "a row without a key: {stack:?}");
        let transition = workspace
            .stylesheet()
            .resolve(Part::Column, &stack.look, false, slot.rules())
            .base
            .transition
            .unwrap_or_else(|| panic!("{:?} has no transition", stack.key));
        assert_ne!(transition.kind, TransitionKind::None, "{:?}", stack.key);
        assert_eq!(
            transition.duration,
            std::time::Duration::from_millis(260),
            "{:?}",
            stack.key
        );
    }
}

#[test]
fn rows_honor_the_hide_host_setting() {
    let visible = settled_stream(false);
    let hosts = parts(&visible, "mf-stream-host");
    assert_eq!(hosts.len(), 4);
    for host in hosts {
        let [Node::Icon(icon), Node::Text(name)] = host.children.as_slice() else {
            panic!("expected a server icon followed by the host name");
        };
        assert_eq!(icon.name.name(), "server");
        assert_eq!(name.text, "m4max");
        assert!(name.truncate);
    }

    let hidden = settled_stream(true);
    assert!(parts(&hidden, "mf-stream-host").is_empty());
    let texts = slot_texts(&hidden, "settled_agents");
    assert!(
        texts.iter().any(|text| text == "v2 moonframe")
            // The composer's host chip alone still names it.
            && texts.iter().filter(|text| *text == "m4max").count() == 1,
        "the host hidden: {texts:?}"
    );
}

#[test]
fn the_sort_button_rotates_priority_recent_and_workspace() {
    let mut workspace = settled_stream(false);
    let mut seen = Vec::new();
    for _ in 0..4 {
        let texts = slot_texts(&workspace, "settled_agents");
        let label = ["Priority", "Recent", "Workspace"]
            .into_iter()
            .find(|label| texts.iter().any(|text| text == label));
        seen.push(label);
        workspace.send(
            "settled_agents",
            "settled_agents",
            Data::map([("cycle_sort", true.into())]),
        );
        workspace.flush();
    }
    assert_eq!(
        seen,
        [
            Some("Priority"),
            Some("Recent"),
            Some("Workspace"),
            Some("Priority")
        ]
    );
}

#[test]
fn the_composer_opens_new_worktree_for_the_project_with_the_prompt_and_host() {
    let mut workspace = settled_stream(false);
    let texts = slot_texts(&workspace, "settled_agents");
    assert!(
        texts.iter().any(|text| text == "sheprd") && texts.iter().any(|text| text == "m4max"),
        "the composer's project and host chips: {texts:?}"
    );
    workspace.take_outbox();
    for message in [
        Data::map([
            ("prompt_edit", true.into()),
            ("value", "Fix the rail".into()),
        ]),
        Data::map([(
            "start_new",
            Data::map([
                ("workspace", "w-moon".into()),
                ("endpoint", "ssh:m4max".into()),
                ("host", "ssh:m4max".into()),
            ]),
        )]),
    ] {
        workspace.send("settled_agents", "settled_agents", message);
        workspace.flush();
    }
    let asked = workspace
        .take_outbox()
        .into_iter()
        .filter_map(|(_, _, message)| action(&message))
        .collect::<Vec<_>>();
    assert_eq!(
        asked,
        [Action::NewWorktreeFor {
            endpoint: Some("ssh:m4max".into()),
            workspace: "w-moon".into(),
            host: Some("ssh:m4max".into()),
            prompt: "Fix the rail".into(),
        }]
    );
    // Sent, the prompt clears.
    let texts = slot_texts(&workspace, "settled_agents");
    assert!(
        !texts.iter().any(|text| text == "Fix the rail"),
        "{texts:?}"
    );
}

#[test]
fn the_composer_lists_a_checkout_once_whichever_list_names_it() {
    let mut workspace = settled_stream(false);
    let count = |workspace: &Workspace| {
        slot_texts(workspace, "settled_agents")
            .iter()
            .filter(|text| *text == "sheprd")
            .count()
    };
    let closed = count(&workspace);
    workspace.send(
        "settled_agents",
        "settled_agents",
        Data::map([("composer_menu", "project".into())]),
    );
    workspace.flush();
    // One project, so its chip opens no menu and adds no row.
    assert_eq!(count(&workspace), closed);
}

#[test]
fn sending_while_a_draft_is_open_keeps_the_prompt() {
    let mut workspace = settled_stream(false);
    let start = |keep: bool| {
        Data::map([(
            "start_new",
            Data::map([
                ("workspace", "w-moon".into()),
                ("endpoint", "ssh:m4max".into()),
                ("keep", keep.into()),
            ]),
        )])
    };
    workspace.take_outbox();
    for message in [
        Data::map([
            ("prompt_edit", true.into()),
            ("value", "Fix the rail".into()),
        ]),
        // Refused by the app while a draft is open, so the text stays.
        start(true),
        start(false),
        // Sent, it clears.
        start(false),
    ] {
        workspace.send("settled_agents", "settled_agents", message);
        workspace.flush();
    }
    let prompts = workspace
        .take_outbox()
        .into_iter()
        .filter_map(|(_, _, message)| match action(&message) {
            Some(Action::NewWorktreeFor { prompt, .. }) => Some(prompt),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(prompts, ["Fix the rail", "Fix the rail", ""]);
}

#[test]
fn the_right_click_menu_shows_tiles_over_favorites_and_actions() {
    let mut workspace = settled_stream(false);
    // The fixture's `p4` alone is a favorite.
    for (pane, favorites) in [("p1", "Add to Favorites"), ("p4", "Remove from Favorites")] {
        workspace.send(
            "settled_agents",
            "settled_agents",
            Data::map([(
                "open_menu",
                Data::map([
                    ("key", format!("ssh:m4max/{pane}").into()),
                    ("pane", pane.into()),
                ]),
            )]),
        );
        workspace.flush();
        let problems = workspace
            .problems()
            .into_iter()
            .filter(|(name, _)| *name == "settled_agents")
            .collect::<Vec<_>>();
        assert!(problems.is_empty(), "{problems:?}");
        let texts = slot_texts(&workspace, "settled_agents");
        for label in ["Settle", "Spaces", "Open", favorites, "Agent Actions…"] {
            assert!(texts.iter().any(|text| text == label), "{label}: {texts:?}");
        }
    }
}
