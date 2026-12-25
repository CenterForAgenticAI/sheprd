//! Settings > MCP: the installed list, and the form that adds a server.
use super::*;
use crate::settings_window::gateway::auth::Secrets;
use crate::settings_window::gateway::form::{
    COMMAND, SECRET as TOKEN, URL, join_command, name_from_command, name_from_url, split_command,
};
use sheprd_mcp::gateway::{Auth, Record, Server, ToolDetail};

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let at = cx.debug_bounds(id).unwrap_or_else(|| panic!("{id}"));
    cx.simulate_click(at.center(), Default::default());
    draw(cx);
}

fn words(line: &str) -> Vec<String> {
    split_command(line).unwrap()
}

fn open_page(view: &Entity<SettingsWindow>, servers: Vec<Record>, cx: &mut VisualTestContext) {
    cx.simulate_resize(size(px(960.), px(2000.)));
    view.update(cx, |view, cx| {
        view.section = Section::Mcp;
        view.init_gateway_fields(cx);
        view.gateway.settings.servers = servers;
        cx.notify();
    });
    draw(cx);
}

fn type_in(view: &Entity<SettingsWindow>, field: usize, text: &str, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.gateway.fields[field].update(cx, |input, cx| input.set_text_quiet(text, cx));
        cx.notify();
    });
    draw(cx);
}

#[test]
fn command_lines_split_and_join_without_loss() {
    assert_eq!(
        words("npx  -y '@scope/a b' \"it's\""),
        ["npx", "-y", "@scope/a b", "it's"]
    );
    assert_eq!(words(r"C:\tools\mcp.exe --x"), [r"C:\tools\mcp.exe", "--x"]);
    assert!(split_command("run \"open").is_none());
    assert!(words("  ").is_empty());
    let hard = ["a b", "", "it's", "say \"hi\"", "it's \"both\"", r"C:\x y"].map(String::from);
    assert_eq!(words(&join_command(&hard)), hard);
}

#[test]
fn names_come_from_the_target() {
    for (url, name) in [
        ("https://mcp.linear.app/mcp", "linear"),
        ("https://api.example.com/v1/mcp", "example"),
        ("http://homeassistant.local:8123/api/mcp/x", "homeassistant"),
        (
            "http://192.168.1.20:8123/api/mcp/homeassistant",
            "homeassistant",
        ),
        ("http://nas:80/mcp", "nas"),
        ("http://localhost:3000/mcp", "server"),
        ("not a url", ""),
    ] {
        assert_eq!(name_from_url(url), name, "{url}");
    }
    for (command, name) in [
        ("npx -y @playwright/mcp@0.0.87", "playwright"),
        ("npx -y @modelcontextprotocol/server-memory", "memory"),
        ("uvx mcp-server-git --repository .", "git"),
        ("/opt/bin/github-mcp-server stdio", "github-mcp-server"),
        ("", ""),
    ] {
        assert_eq!(name_from_command(&words(command)), name, "{command}");
    }
}

#[gpui::test]
fn form_shows_only_what_the_choice_needs(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    open_page(&view, vec![], cx);
    assert!(cx.debug_bounds("mcp-form").is_none());
    click(cx, "mcp-new");
    assert!(cx.debug_bounds("mcp-form").is_some());
    assert!(cx.debug_bounds("mcp-workspace").is_none());

    // An empty form says what is missing, and typing clears that.
    click(cx, "mcp-save");
    assert!(cx.debug_bounds("mcp-form-feedback").is_some());
    view.read_with(cx, |view, _| assert!(!view.gateway.busy));

    type_in(&view, URL, "http://ha.local:8123/api/mcp", cx);
    view.read_with(cx, |view, cx| {
        let server = view.gateway_server(cx).unwrap();
        assert_eq!(server.name, "ha");
        assert_eq!(server.auth, Auth::Oauth);
    });
    // Plain HTTP to another device is allowed, with a warning.
    assert!(cx.debug_bounds("mcp-http-warning").is_some());
    type_in(&view, URL, "http://localhost:3000/mcp", cx);
    assert!(cx.debug_bounds("mcp-http-warning").is_none());
    type_in(&view, URL, "http://example.org/mcp", cx);
    view.read_with(cx, |view, cx| assert!(view.gateway_server(cx).is_err()));

    // The second segment is the local command.
    click(cx, "mcp-transport-1");
    assert!(cx.debug_bounds("mcp-workspace").is_some());
    assert!(cx.debug_bounds("mcp-auth-0").is_none());
    type_in(&view, COMMAND, "npx -y \"@scope/mcp\" --dir \"a b\"", cx);
    view.read_with(cx, |view, cx| {
        let server = view.gateway_server(cx).unwrap();
        assert_eq!(server.command.as_deref(), Some("npx"));
        assert_eq!(server.args, ["-y", "@scope/mcp", "--dir", "a b"]);
        assert_eq!((server.name.as_str(), server.auth), ("scope", Auth::None));
    });

    // Cancel hides the form and drops what was typed.
    click(cx, "mcp-reset");
    assert!(cx.debug_bounds("mcp-form").is_none());
    view.read_with(cx, |view, cx| {
        assert!(view.gateway.fields[COMMAND].read(cx).text().is_empty());
    });
}

#[gpui::test]
fn token_is_asked_for_with_the_server_and_kept_on_other_edits(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let record = Record::new(Server {
        name: "ha".into(),
        url: Some("http://ha.local:8123/api/mcp".into()),
        auth: Auth::Bearer,
        enabled: true,
        ..Server::default()
    });
    open_page(&view, vec![record.clone()], cx);

    // A new server needs its token before anything is saved.
    view.update(cx, |view, cx| {
        let mut server = record.server.clone();
        server.name = "other".into();
        view.fill_gateway(None, server, None, cx);
    });
    draw(cx);
    click(cx, "mcp-save");
    view.read_with(cx, |view, _| {
        assert!(view.gateway.form.error.is_some());
        assert!(!view.gateway.busy);
    });

    // A taken name is refused, except for the record being edited.
    view.update(cx, |view, cx| {
        view.fill_gateway(None, record.server.clone(), None, cx);
        assert!(view.gateway_server(cx).is_err());
        view.fill_gateway(Some(record.clone()), record.server.clone(), None, cx);
        let server = view.gateway_server(cx).unwrap();
        assert_eq!(server, record.server);
        assert!(view.gateway.secrets(&server, cx).unwrap().is_none());
        let moved = Server {
            url: Some("http://nas.local/mcp".into()),
            ..server
        };
        assert!(view.gateway.secrets(&moved, cx).is_err());
    });
    type_in(&view, TOKEN, "typed", cx);
    view.read_with(cx, |view, cx| {
        let secret = view.gateway.secrets(&record.server, cx).unwrap();
        assert!(secret.is_some());
    });
}

#[gpui::test]
fn secret_values_keep_their_spaces(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let server = Server {
        name: "local".into(),
        command: Some("/opt/bin/mcp".into()),
        secret_env: vec!["API_KEY".into()],
        enabled: true,
        ..Server::default()
    };
    open_page(&view, vec![], cx);
    view.update(cx, |view, cx| {
        view.fill_gateway(None, server.clone(), None, cx);
        let (_, value) = view.gateway.form.secrets[0].clone();
        value.update(cx, |input, cx| input.set_text_quiet(" pass word ", cx));
        let Some(Secrets::Value(secret)) = view.gateway.secrets(&server, cx).unwrap() else {
            panic!("not a plain value")
        };
        assert_eq!(
            secrecy::ExposeSecret::expose_secret(&secret),
            r#"{"API_KEY":" pass word "}"#
        );
    });
}

fn tool(name: &str, read_only: Option<bool>) -> ToolDetail {
    ToolDetail {
        name: name.into(),
        description: format!("What {name} does"),
        read_only,
        ..ToolDetail::default()
    }
}

#[gpui::test]
fn rows_count_tools_by_access_and_never_list_them(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let record = Record::new(Server {
        name: "linear".into(),
        url: Some("https://mcp.linear.app/mcp".into()),
        enabled: true,
        ..Server::default()
    });
    open_page(&view, vec![record.clone()], cx);
    let list = |marked: bool| -> Vec<ToolDetail> {
        (0..30)
            .map(|n| tool(&format!("t{n}"), (marked && n < 10).then_some(true)))
            .collect()
    };
    // Without the marks that isolate a number in right-to-left text.
    let summary = |state: &gateway::Page| {
        state
            .tool_summary(&record)
            .map(|text| text.replace(['\u{2068}', '\u{2069}'], ""))
    };
    view.update(cx, |view, _| {
        let state = &mut view.gateway;
        assert_eq!(summary(state), None);
        // A gateway from an older version only gives a number.
        state.connections.local.insert("linear".into(), 30);
        assert_eq!(summary(state).unwrap(), "30 tools");
        state
            .tools
            .insert(record.id, (record.server.clone(), list(false)));
        assert_eq!(summary(state).unwrap(), "30 tools");
        state
            .tools
            .insert(record.id, (record.server.clone(), list(true)));
        assert_eq!(summary(state).unwrap(), "10 read tools, 20 write tools");
        // Switching a server off and on keeps its list; a new target does not.
        let mut next = record.clone();
        next.server.enabled = false;
        assert!(state.known_tools(&next).is_some());
        next.server.url = Some("https://example.org/mcp".into());
        assert!(state.known_tools(&next).is_none());
    });
    draw(cx);
    assert!(cx.debug_bounds("mcp-tool-t0-row").is_none());
    assert!(cx.debug_bounds("mcp-tools-read").is_none());
}

#[gpui::test]
fn a_server_opens_on_its_own_page_and_edits_there(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let record = Record::new(Server {
        name: "linear".into(),
        url: Some("https://mcp.linear.app/mcp".into()),
        auth: Auth::Oauth,
        enabled: true,
        ..Server::default()
    });
    let id = record.id;
    let named = |prefix: &str| -> &'static str { format!("{prefix}-{id}").leak() };
    open_page(&view, vec![record.clone()], cx);
    assert!(cx.debug_bounds(named("mcp-sign-in")).is_some());
    assert!(cx.debug_bounds(named("mcp-enable")).is_some());
    assert!(cx.debug_bounds(named("mcp-remove")).is_none());
    assert!(cx.debug_bounds("settings-breadcrumb-parent").is_none());

    click(cx, named("mcp-open"));
    assert!(cx.debug_bounds(named("mcp-page")).is_some());
    assert!(cx.debug_bounds(named("mcp-remove")).is_some());
    assert!(cx.debug_bounds("mcp-servers").is_none());
    assert!(cx.debug_bounds("settings-pane-hero").is_none());
    assert!(cx.debug_bounds("mcp-tools-read").is_none());
    view.update(cx, |view, cx| {
        let tools = vec![tool("search", Some(true)), tool("save", None)];
        view.gateway
            .tools
            .insert(id, (record.server.clone(), tools));
        cx.notify();
    });
    draw(cx);
    let read = cx.debug_bounds("mcp-tools-read").unwrap();
    let write = cx.debug_bounds("mcp-tools-write").unwrap();
    assert!(read.bottom() <= write.top());

    // The form takes the place of the actions.
    click(cx, named("mcp-edit"));
    assert!(cx.debug_bounds("mcp-form").is_some());
    assert!(cx.debug_bounds(named("mcp-remove")).is_none());
    click(cx, "mcp-reset");

    // Back and the breadcrumb both lead to the list.
    for way in ["settings-nav-back", "settings-breadcrumb-parent"] {
        click(cx, way);
        assert!(cx.debug_bounds("mcp-servers").is_some(), "{way}");
        view.read_with(cx, |view, _| assert_eq!(view.section, Section::Mcp));
        click(cx, named("mcp-open"));
    }

    // A server removed elsewhere takes its page with it.
    view.update(cx, |view, cx| {
        view.gateway.settings.servers.clear();
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("mcp-servers").is_some());
}

#[gpui::test]
fn a_row_is_edited_in_place(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let record = Record::new(Server {
        name: "linear".into(),
        url: Some("https://mcp.linear.app/mcp".into()),
        ..Server::default()
    });
    let edit: &'static str = format!("mcp-edit-{}", record.id).leak();
    open_page(&view, vec![record], cx);
    click(cx, edit);
    let form = cx.debug_bounds("mcp-form").unwrap();
    assert!(form.bottom() <= cx.debug_bounds("mcp-add").unwrap().top());
}
