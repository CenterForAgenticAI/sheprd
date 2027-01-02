use super::*;
use serde_json::json;

fn workspace_row(id: usize, endpoint: &str, focused: bool) -> Value {
    json!({
        "project_key": Value::Null,
        "local_folder": if endpoint == "local" { json!(format!("/repo/{id}")) } else { Value::Null },
        "project_group": Value::Null,
        "group_session": Value::Null,
        "added": Value::Null,
        "agent_status": "idle",
        "ahead": 0,
        "behind": 0,
        "branch": format!("branch-{id}"),
        "child": true,
        "collapsed": false,
        "fold_glyph": Value::Null,
        "dirty": false,
        "endpoint": endpoint,
        "focused": focused,
        "group": Value::Null,
        "id": format!("w{id}"),
        "kept": false,
        "label": format!("worktree-{id}"),
        "linked": true,
        "local_counts": false,
        "muted": false,
        "note": Value::Null,
        "number": id,
        "origin": Value::Null,
        "pr": Value::Null,
        "pr_color": Value::Null,
        "retained": false,
        "removed": Value::Null,
        "repo": "sheprd",
        "repo_tile": Value::Null,
        "repo_key": "sheprd",
        "teleported": false,
        "shared_checkout": Value::Null,
        "shared_with": Value::Null,
    })
}

fn search_row(id: usize, endpoint: &str) -> Value {
    json!({
        "agent_status": "idle",
        "branch": format!("branch-{id}"),
        "endpoint": endpoint,
        "id": format!("w{id}"),
        "label": format!("worktree-{id}"),
        "note": Value::Null,
    })
}

fn agent_row(id: usize, workspace: &str, endpoint: &str) -> Value {
    json!({
        "activity": Value::Null,
        "core": false,
        "drafted": false,
        "endpoint": endpoint,
        "focused": false,
        "host": if endpoint == "local" { Value::Null } else { json!(endpoint) },
        "kind": "pi",
        "name": "Pi",
        "pane": format!("p{id}"),
        "pane_name": format!("pane-{id}"),
        "state": Value::Null,
        "status": "idle",
        "tab": Value::Null,
        "title": Value::Null,
        "unread": false,
        "workspace": workspace,
        "workspace_label": workspace,
    })
}

fn fleet_payload(hosts: usize, workspaces_per_host: usize, agents_per_host: usize) -> Value {
    let mut devices = Vec::new();
    let mut agents = Vec::new();
    let mut selected_workspaces = Vec::new();
    for host_ix in 0..hosts {
        let id = if host_ix == 0 {
            "local".to_owned()
        } else {
            format!("host-{host_ix}")
        };
        let selected = host_ix == 0;
        let rows: Vec<Value> = (0..workspaces_per_host)
            .map(|w| workspace_row(w, &id, selected && w == 0))
            .collect();
        if selected {
            selected_workspaces = rows.clone();
        }
        let search: Vec<Value> = (0..workspaces_per_host)
            .map(|w| search_row(w, &id))
            .collect();
        for a in 0..agents_per_host {
            agents.push(agent_row(host_ix * 1000 + a, &format!("w{a}"), &id));
        }
        devices.push(json!({
            "wash": Value::Null,
            "opacity": 1.0,
            "collapsed": false,
            "connected": true,
            "enabled": true,
            "id": id,
            "label": id,
            "load": Value::Null,
            "load_lines": false,
            "removing": false,
            "search": search,
            "project_groups": if selected { json!([{"id": "g1", "name": "Core", "folded": false, "color": "#fff"}]) } else { Value::Null },
            "selected": selected,
            "workspaces": rows,
        }));
    }
    json!({
        "agents": agents,
        "connected": true,
        "devices": devices,
        "workspaces": selected_workspaces,
    })
}

#[test]
fn stripping_nulls_preserves_falsy_values_and_array_indices() {
    let mut value = json!({
        "keep_false": false,
        "keep_zero": 0,
        "keep_empty": "",
        "drop_null": Value::Null,
        "list": [1, Value::Null, 3],
    });
    fit(&mut value);
    assert_eq!(value["keep_false"], false);
    assert_eq!(value["keep_zero"], 0);
    assert_eq!(value["keep_empty"], "");
    assert!(value.as_object().unwrap().get("drop_null").is_none());
    assert_eq!(value["list"], json!([1, Value::Null, 3]));
}

#[test]
fn nine_host_fleet_over_raw_limit_fits_without_dropping_rows() {
    // 9 hosts x 26 workspaces + 45 agents starts above 10,000 raw values
    // because of null fields, and fits completely once nulls are stripped.
    let mut payload = fleet_payload(9, 26, 5);
    assert!(count_values(&payload) > MAX_ENTRIES);
    fit(&mut payload);
    assert!(within_limits(&payload));
    assert_eq!(payload["workspaces"].as_array().unwrap().len(), 26);
    assert_eq!(payload["devices"].as_array().unwrap().len(), 9);
    assert_eq!(
        payload["devices"][8]["workspaces"]
            .as_array()
            .unwrap()
            .len(),
        26
    );
}

#[test]
fn massive_fleet_sheds_lowest_priority_lists_and_keeps_focused_context() {
    // 12 hosts x 60 workspaces = 720 workspaces (> 25,000 raw values).
    let mut payload = fleet_payload(12, 60, 10);
    assert!(count_values(&payload) > MAX_ENTRIES * 2);
    fit(&mut payload);
    assert!(within_limits(&payload));
    // All device headers and the selected device's project_groups stay.
    let devices = payload["devices"].as_array().unwrap();
    assert_eq!(devices.len(), 12);
    assert_eq!(devices[0]["project_groups"][0]["name"], "Core");
    // Focused workspace and its agent stay intact.
    let workspaces = payload["workspaces"].as_array().unwrap();
    assert!(
        workspaces
            .iter()
            .any(|row| row["focused"] == true && row["id"] == "w0")
    );
    let agents = payload["agents"].as_array().unwrap();
    assert!(
        agents
            .iter()
            .any(|agent| agent["workspace"] == "w0" && agent["endpoint"] == "local")
    );
}

#[test]
fn focused_agents_survive_when_workspaces_alone_exceed_the_limit() {
    // One host with 650 workspaces: even after stripping nulls and shedding
    // `devices[0].search` and `devices[0].workspaces`, `root.workspaces` alone
    // exceeds `MAX_ENTRIES`. Trimming non-focused workspaces must run before
    // any focused agent is dropped so Details still lists the focused agents.
    let mut payload = fleet_payload(1, 650, 2);
    // Add a second agent on the focused workspace `w0` alongside non-focused agents.
    payload["agents"]
        .as_array_mut()
        .unwrap()
        .push(agent_row(999, "w0", "local"));
    let mut workspaces_only = payload["workspaces"].clone();
    strip_nulls(&mut workspaces_only);
    assert!(count_values(&workspaces_only) > MAX_ENTRIES);

    fit(&mut payload);
    assert!(within_limits(&payload));

    let workspaces = payload["workspaces"].as_array().unwrap();
    assert!(
        workspaces
            .iter()
            .any(|row| row["focused"] == true && row["id"] == "w0")
    );
    let focused_agents: Vec<&str> = payload["agents"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|agent| agent["workspace"] == "w0" && agent["endpoint"] == "local")
        .filter_map(|agent| agent["pane"].as_str())
        .collect();
    assert_eq!(focused_agents, vec!["p0", "p999"]);
}

#[test]
fn focused_agents_keep_title_and_activity_while_null_activity_is_stripped() {
    let mut payload = fleet_payload(12, 60, 10);
    let agents = payload["agents"].as_array_mut().unwrap();
    let focused = agents
        .iter_mut()
        .find(|agent| agent["workspace"] == "w0" && agent["endpoint"] == "local")
        .unwrap();
    focused["title"] = json!("Improve details agents panel");
    focused["activity"] = json!("Editing details/main.luau");

    fit(&mut payload);
    assert!(within_limits(&payload));

    let agents = payload["agents"].as_array().unwrap();
    let focused = agents
        .iter()
        .find(|agent| agent["workspace"] == "w0" && agent["endpoint"] == "local")
        .unwrap();
    assert_eq!(focused["title"], "Improve details agents panel");
    assert_eq!(focused["activity"], "Editing details/main.luau");
    for agent in agents {
        if agent["pane"] != focused["pane"] {
            assert!(
                agent.as_object().unwrap().get("activity").is_none(),
                "null activity must be stripped to stay within budget: {agent}"
            );
        }
    }
}

#[test]
fn chat_timeline_keeps_its_endpoints_when_the_sidebar_alone_is_over_budget() {
    for total in [1, 2, 3, 30] {
        let mut payload = fleet_payload(1, 650, 2);
        let turns: Vec<_> = (1..=total)
            .map(|id| json!({"id": id.to_string(), "label": "You", "summary": "Prompt"}))
            .collect();
        payload["chat_turns"] = json!({"total": total, "entries": turns});
        fit(&mut payload);
        assert!(within_limits(&payload));
        let entries = payload["chat_turns"]["entries"].as_array().unwrap();
        assert_eq!(entries.first(), turns.first());
        assert_eq!(entries.last(), turns.last());
        if total <= 3 {
            assert_eq!(entries, &turns);
        } else {
            assert!(entries[1].get("day").is_some());
        }
    }
}

#[test]
fn trimmed_timeline_centers_the_remaining_ticks_and_preserves_preview_room() {
    let entries: Vec<_> = (1..=46)
        .map(|id| json!({"id": id.to_string(), "label": format!("{id}/46"), "summary": "Prompt"}))
        .collect();
    let mut payload = fleet_payload(1, 650, 2);
    payload["chat_turns"] = json!({
        "total": 46, "entries": entries, "selected": "46",
        "top": 100., "height": 592., "inset": 20., "spacing": 12.,
    });
    fit(&mut payload);
    assert!(within_limits(&payload));
    let turns = &payload["chat_turns"];
    // First prompt, gap, and the last two prompts, centered at y = 396.
    assert_eq!(turns["entries"].as_array().unwrap().len(), 4);
    assert_eq!(turns["entries"][1]["day"], "…");
    assert_eq!(turns["entries"][2]["label"], "45/46");
    assert_eq!(turns["top"], 307.);
    assert_eq!(turns["height"], 178.);
    assert_eq!(turns["inset"], 61.);
    assert_eq!(turns["spacing"], 14.);
}

#[test]
fn chat_timeline_too_large_by_itself_leaves_no_empty_ruler() {
    let mut payload = json!({
        "chat_turns": {"entries": [{"id": "1", "label": "x".repeat(MAX_JSON)}]},
        "connected": true,
    });
    fit(&mut payload);
    assert!(within_limits(&payload));
    assert!(payload.get("chat_turns").is_none());
    assert_eq!(payload["connected"], true);
}

#[test]
fn trimmed_chat_turns_keep_the_first_and_count_the_rest_in_a_marker() {
    let turn = |id: usize| json!({"id": id.to_string(), "label": "x".repeat(400)});
    let mut entries: Vec<Value> = (1..=4000).map(turn).collect();
    entries.insert(
        1,
        marker(
            "2",
            Hidden {
                prompts: Some(100),
                deleted: true,
            },
        ),
    );
    let mut value = json!({
        "chat_turns": {"total": 4100, "deleted": true, "entries": entries},
    });
    fit(&mut value);
    assert!(within_limits(&value));
    let entries = value["chat_turns"]["entries"].as_array().unwrap();
    assert_eq!(entries[0]["id"], "1");
    assert_eq!(entries.last().unwrap()["id"], "4000");
    let shown = entries.len() - 1;
    let markers: Vec<_> = entries
        .iter()
        .filter(|entry| entry.get("day").is_some())
        .collect();
    assert_eq!(markers.len(), 1);
    assert_eq!(markers[0], &entries[1]);
    let label = entries[1]["label"].as_str().unwrap();
    let digits: String = label.chars().filter(char::is_ascii_digit).collect();
    assert_eq!(digits, (4100 - shown).to_string(), "{label}");
    // The marker stands right before the first prompt still shown.
    let next: usize = entries[2]["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(entries[1]["id"], (next - 1).to_string());
}

#[test]
fn clearing_one_search_list_stops_at_the_exact_node_limit() {
    let mut payload = json!({
        "devices": [
            {"selected": true, "search": ["focused"]},
            {"selected": false, "search": ["keep"]},
            {"selected": false, "search": [{"nested": [1, null], "strip": null}]},
        ],
        "padding": [],
    });
    // The last search list contains four retained nodes, excluding the
    // array itself. Padding must not cost an earlier device its list.
    let count = strip_nulls(&mut payload);
    assert_eq!(count, count_values(&payload));
    payload["padding"] = Value::Array(vec![Value::Null; MAX_ENTRIES + 4 - count]);
    fit(&mut payload);
    assert_eq!(count_values(&payload), MAX_ENTRIES);
    assert_eq!(payload["devices"][2]["search"], json!([]));
    assert_eq!(payload["devices"][1]["search"], json!(["keep"]));
    assert_eq!(payload["devices"][0]["search"], json!(["focused"]));
}

#[test]
fn small_node_count_still_enforces_the_byte_limit() {
    let mut payload = json!({"devices": [
        {"selected": true, "search": ["keep"]},
        {"selected": false, "search": ["x".repeat(MAX_JSON)]},
    ]});
    fit(&mut payload);
    assert!(within_limits(&payload));
    assert_eq!(payload["devices"][0]["search"], json!(["keep"]));
    assert_eq!(payload["devices"][1]["search"], json!([]));
}
