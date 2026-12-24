//! Settings > MCP: the installed list, and the form that adds a server.
use super::*;
use crate::settings_window::gateway::form::{
    join_command, name_from_command, name_from_url, split_command,
};
use sheprd_mcp::gateway::{Auth, Record, Server};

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

const URL: usize = 1;
const COMMAND: usize = 2;
const TOKEN: usize = 6;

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
        assert!(view.gateway_secret(&server, cx).unwrap().is_none());
        let moved = Server {
            url: Some("http://nas.local/mcp".into()),
            ..server
        };
        assert!(view.gateway_secret(&moved, cx).is_err());
    });
    type_in(&view, TOKEN, "typed", cx);
    view.read_with(cx, |view, cx| {
        let secret = view.gateway_secret(&record.server, cx).unwrap();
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
        let secret = view.gateway_secret(&server, cx).unwrap().unwrap();
        assert_eq!(
            secrecy::ExposeSecret::expose_secret(&secret),
            r#"{"API_KEY":" pass word "}"#
        );
    });
}

#[gpui::test]
fn tools_of_a_test_without_a_gateway_show_until_the_server_changes(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let record = Record::new(Server {
        name: "linear".into(),
        url: Some("https://mcp.linear.app/mcp".into()),
        enabled: true,
        ..Server::default()
    });
    let id = record.id;
    let list: &'static str = format!("mcp-tool-list-{id}").leak();
    open_page(&view, vec![record.clone()], cx);
    click(cx, format!("mcp-expand-{id}").leak());
    assert!(cx.debug_bounds(list).is_none());
    view.update(cx, |view, cx| {
        let tested = (record.clone(), vec!["search".to_owned()]);
        view.gateway.tested.insert(id, tested);
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds(list).is_some());
    view.update(cx, |view, cx| {
        view.gateway.settings.servers[0].version += 1;
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds(list).is_none());
}

#[gpui::test]
fn installed_rows_expand_and_edit_in_place(cx: &mut TestAppContext) {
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
    open_page(&view, vec![record], cx);
    assert!(cx.debug_bounds(named("mcp-sign-in")).is_some());
    assert!(cx.debug_bounds(named("mcp-enable")).is_some());
    assert!(cx.debug_bounds(named("mcp-remove")).is_none());

    click(cx, named("mcp-expand"));
    assert!(cx.debug_bounds(named("mcp-remove")).is_some());
    assert!(cx.debug_bounds(named("mcp-tool-list")).is_none());
    let tools = vec!["linear__search".to_owned(), "other__search".to_owned()];
    view.update(cx, |view, cx| {
        view.gateway
            .connections
            .inventory
            .push(sheprd_mcp::gateway::Inventory {
                revision: String::new(),
                folder: None,
                agent: String::new(),
                tools,
                partial: false,
            });
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds(named("mcp-tool-list")).is_some());

    // Editing replaces the details in the row and leaves the catalog.
    click(cx, named("mcp-edit"));
    let form = cx.debug_bounds("mcp-form").unwrap();
    assert!(form.bottom() <= cx.debug_bounds("mcp-add").unwrap().top());
    assert!(cx.debug_bounds(named("mcp-remove")).is_none());
}
