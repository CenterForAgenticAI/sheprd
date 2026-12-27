//! Settings > MCP: what the form saves for each way to sign in.
use super::*;
use crate::control::protocol::app::{McpAuth, McpSignIn};
use crate::settings_window::gateway::{
    auth::{Secrets, take_secret_params},
    callback::{return_page, show_server, with_free_port},
    form::{
        AUTHORIZE_URL, CALLBACK, CLIENT, CLIENT_SECRET, SCOPE, SECRET, TOKEN_URL, URL as URL_FIELD,
    },
};
use secrecy::ExposeSecret;
use sheprd_mcp::{
    client::oauth::ClientAuth,
    gateway::{App as OauthApp, Auth, Config as Gateway, Record, Server},
};

const TARGET: &str = "https://mcp.example.com/mcp";

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let at = cx.debug_bounds(id).unwrap_or_else(|| panic!("{id}"));
    cx.simulate_click(at.center(), Default::default());
    draw(cx);
}

fn open(view: &Entity<SettingsWindow>, width: f32, cx: &mut VisualTestContext) {
    cx.simulate_resize(size(px(width), px(2400.)));
    view.update(cx, |view, cx| {
        view.section = Section::Mcp;
        view.init_gateway_fields(cx);
        cx.notify();
    });
    draw(cx);
}

fn fill(
    view: &Entity<SettingsWindow>,
    editing: Option<&Record>,
    server: &Server,
    cx: &mut VisualTestContext,
) {
    view.update(cx, |view, cx| {
        view.fill_gateway(editing.cloned(), server.clone(), None, cx)
    });
    draw(cx);
}

fn set(view: &Entity<SettingsWindow>, field: usize, text: &str, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.gateway.fields[field].update(cx, |input, cx| input.set_text_quiet(text, cx));
        cx.notify();
    });
    draw(cx);
}

fn key(
    view: &Entity<SettingsWindow>,
    index: usize,
    param: bool,
    name: &str,
    value: &str,
    cx: &mut VisualTestContext,
) {
    view.update(cx, |view, cx| {
        while view.gateway.form.keys.len() <= index {
            view.add_gateway_key(false, "", cx);
        }
        view.set_gateway_key_place(index, param, cx);
        let key = &view.gateway.form.keys[index];
        let (name_field, value_field) = (key.name.clone(), key.value.clone());
        name_field.update(cx, |input, cx| input.set_text_quiet(name, cx));
        value_field.update(cx, |input, cx| input.set_text_quiet(value, cx));
    });
    draw(cx);
}

type Read = Result<(Server, Option<Secrets>), String>;

fn read(view: &Entity<SettingsWindow>, cx: &mut VisualTestContext) -> Read {
    view.read_with(cx, |view, cx| {
        let server = view.gateway_server(cx)?;
        let secrets = view.gateway.secrets(&server, cx)?;
        Ok((server, secrets))
    })
}

fn server(auth: Auth) -> Server {
    Server {
        name: "example".into(),
        url: Some(TARGET.into()),
        auth,
        enabled: true,
        ..Server::default()
    }
}

/// Stores what the form gave, as saving does, and says if it can sign in.
/// None where only the person's own credential store could hold it.
fn stored(server: Server, secrets: Secrets) -> Option<bool> {
    if !cfg!(unix) {
        return None;
    }
    let root = tempfile::tempdir().unwrap();
    // The store refuses a folder others can write to, as a umask of 002 makes.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let config = Gateway::at(root.path().into());
    // A file in the test's folder, not the Secret Service.
    config
        .edit(|settings| {
            settings.allow_plaintext = true;
            Ok(())
        })
        .unwrap();
    let record = config.put(None, Record::new(server)).unwrap();
    secrets.save(&config, &record).unwrap();
    if config.needs_secret_address(&record).unwrap() {
        assert!(!config.signed_in(&record).unwrap());
        config
            .confirm_secret_address(&record, "https://login.example.com/token")
            .unwrap();
    }
    let text = std::fs::read_to_string(config.path()).unwrap();
    assert!(!text.contains("s3cret"), "{text}");
    assert!(!config.needs_client_secret(&record).unwrap());
    Some(config.signed_in(&record).unwrap())
}

#[gpui::test]
fn a_bearer_token_is_saved_as_typed(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    open(&view, 960., cx);
    fill(&view, None, &server(Auth::Bearer), cx);
    assert!(read(&view, cx).is_err());
    set(&view, SECRET, " s3cret ", cx);
    let (saved, secrets) = read(&view, cx).unwrap();
    assert_eq!(saved, server(Auth::Bearer));
    let secrets = secrets.unwrap();
    assert!(matches!(&secrets, Secrets::Value(token) if token.expose_secret() == "s3cret"));
    assert_ne!(stored(saved, secrets), Some(false));
}

#[gpui::test]
fn keys_take_any_header_and_url_parameters(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    open(&view, 960., cx);
    fill(&view, None, &server(Auth::Oauth), cx);
    click(cx, "mcp-auth-2");
    // One empty header to start with.
    assert!(cx.debug_bounds("mcp-key-0").is_some());
    assert!(cx.debug_bounds("mcp-key-1").is_none());
    assert!(read(&view, cx).is_err());

    // A single header keeps the field every version reads.
    key(&view, 0, false, "Authorization", "Token s3cret", cx);
    let (saved, secrets) = read(&view, cx).unwrap();
    assert_eq!(saved.header.as_deref(), Some("Authorization"));
    assert!(saved.headers.is_empty() && saved.params.is_empty());
    assert_ne!(stored(saved, secrets.unwrap()), Some(false));

    click(cx, "mcp-key-add");
    key(&view, 1, false, "DD-APPLICATION-KEY", "s3cret-2", cx);
    key(&view, 2, true, "api_key", "s3cret+3", cx);
    let (saved, secrets) = read(&view, cx).unwrap();
    assert_eq!(saved.header.as_deref(), Some("Authorization"));
    assert_eq!(saved.headers, ["DD-APPLICATION-KEY"]);
    assert_eq!(saved.params, ["api_key"]);
    let secrets = secrets.unwrap();
    let Secrets::Keys(keys) = &secrets else {
        panic!("not keys")
    };
    assert_eq!(
        keys.headers["DD-APPLICATION-KEY"].expose_secret(),
        "s3cret-2"
    );
    assert_eq!(keys.params["api_key"].expose_secret(), "s3cret+3");
    assert_ne!(stored(saved, secrets), Some(false));

    // Names are unique, and those the transport sets are refused.
    key(&view, 1, false, "authorization", "x", cx);
    assert!(read(&view, cx).is_err());
    key(&view, 1, false, "Content-Type", "x", cx);
    assert!(read(&view, cx).is_err());
    // A value without a name must not vanish.
    key(&view, 1, false, "", "x", cx);
    assert!(read(&view, cx).is_err());
    key(&view, 1, false, "X-Two", "", cx);
    assert!(read(&view, cx).is_err());
    click(cx, "mcp-key-remove-1");
    assert!(read(&view, cx).is_ok());
}

#[gpui::test]
fn saved_keys_stay_while_their_names_do(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    open(&view, 960., cx);
    let one = Server {
        header: Some("X-API-Key".into()),
        ..server(Auth::Header)
    };
    let many = Server {
        headers: vec!["DD-API-KEY".into(), "DD-APPLICATION-KEY".into()],
        params: vec!["site_token".into()],
        ..server(Auth::Header)
    };
    for old in [one, many] {
        let record = Record::new(old.clone());
        fill(&view, Some(&record), &old, cx);
        let (saved, secrets) = read(&view, cx).unwrap();
        // The same binding, so the saved values are still found.
        assert_eq!(saved, old);
        assert_eq!(saved.binding().unwrap(), old.binding().unwrap());
        assert!(secrets.is_none());

        let count = old.secret_headers().count() + old.params.len();
        if count > 1 {
            // The store replaces all values at once.
            key(&view, 0, false, "DD-API-KEY", "typed", cx);
            assert!(read(&view, cx).is_err());
            key(&view, 0, false, "DD-API-KEY", "", cx);
        }
        // Another name needs its value.
        key(&view, count, false, "X-Extra", "", cx);
        assert!(read(&view, cx).is_err());
    }
}

#[gpui::test]
fn a_secret_in_the_url_moves_to_the_keys(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    open(&view, 960., cx);
    let plain = Server {
        url: Some(format!("{TARGET}?project_ref=abc")),
        ..server(Auth::None)
    };
    fill(&view, None, &plain, cx);
    assert!(cx.debug_bounds("mcp-url-secret").is_none());
    assert_eq!(read(&view, cx).unwrap().0, plain);

    let url = format!("{TARGET}?project_ref=abc&api_key=s3%20cret%2F1+2&mode=full");
    set(&view, URL_FIELD, &url, cx);
    let refused = read(&view, cx).err().unwrap();
    assert!(!refused.contains("s3"), "{refused}");
    click(cx, "mcp-url-secret-move");
    assert!(cx.debug_bounds("mcp-url-secret").is_none());
    let (saved, secrets) = read(&view, cx).unwrap();
    assert_eq!(
        saved.url.unwrap(),
        format!("{TARGET}?project_ref=abc&mode=full")
    );
    assert_eq!(saved.auth, Auth::Header);
    assert_eq!((saved.header, saved.params), (None, vec!["api_key".into()]));
    let Some(Secrets::Keys(keys)) = secrets else {
        panic!("not keys")
    };
    assert_eq!(keys.params["api_key"].expose_secret(), "s3 cret/1+2");

    // The same name twice would be ambiguous.
    set(&view, URL_FIELD, &format!("{TARGET}?api_key="), cx);
    assert!(read(&view, cx).is_err());
}

#[test]
fn only_secret_parameters_with_a_value_leave_the_url() {
    for kept in [
        "https://a.example/mcp",
        "https://a.example/mcp?project_ref=x&keyword=y",
        "https://a.example/mcp?token=",
    ] {
        assert!(take_secret_params(kept).is_none(), "{kept}");
    }
    let (url, taken) = take_secret_params("https://a.example/mcp?token=a&sig=b").unwrap();
    assert_eq!(url, "https://a.example/mcp");
    assert_eq!(
        taken,
        [("token".into(), "a".into()), ("sig".into(), "b".into())]
    );
}

#[gpui::test]
fn an_own_oauth_app_saves_its_secret_apart(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    open(&view, 960., cx);
    fill(&view, None, &server(Auth::Oauth), cx);
    // Discovery needs nothing more.
    let (saved, secrets) = read(&view, cx).unwrap();
    assert_eq!(saved, server(Auth::Oauth));
    assert!(secrets.is_none());

    assert!(cx.debug_bounds("mcp-app").is_none());
    click(cx, "mcp-advanced");
    assert!(cx.debug_bounds("mcp-callback").is_none());
    assert!(cx.debug_bounds("mcp-client-auth-0").is_none());
    set(&view, CLIENT_SECRET, "s3cret", cx);
    assert!(cx.debug_bounds("mcp-client-auth-0").is_some());
    // A secret belongs to a client.
    assert!(read(&view, cx).is_err());
    set(&view, CLIENT, "my-app", cx);
    assert!(cx.debug_bounds("mcp-callback").is_some());
    click(cx, "mcp-callback-copy");
    let copied = cx.update(|_, cx| cx.read_from_clipboard()?.text());
    assert_eq!(
        copied.as_deref(),
        Some(sheprd_mcp::client::oauth::CALLBACK_URL)
    );

    let (saved, _) = read(&view, cx).unwrap();
    assert_eq!(saved.app.client_auth, ClientAuth::Basic);
    click(cx, "mcp-client-auth-1");
    set(&view, SCOPE, " read   write ", cx);
    set(&view, AUTHORIZE_URL, "https://login.example.com/auth", cx);
    assert!(read(&view, cx).is_err(), "one endpoint is not enough");
    set(&view, TOKEN_URL, "https://login.example.com/token", cx);
    for bad in [
        "https://127.0.0.1:9000/cb",
        "http://127.0.0.1/cb",
        "http://example.com:9000/cb",
        "http://localhost:9000/cb?x=1",
    ] {
        set(&view, CALLBACK, bad, cx);
        assert!(read(&view, cx).is_err(), "{bad}");
    }
    set(&view, CALLBACK, "http://localhost:9000/cb", cx);
    let (saved, secrets) = read(&view, cx).unwrap();
    assert_eq!(saved.client_id.as_deref(), Some("my-app"));
    assert_eq!(
        saved.app,
        OauthApp {
            client_auth: ClientAuth::Post,
            scope: Some("read write".into()),
            authorization_endpoint: Some("https://login.example.com/auth".into()),
            token_endpoint: Some("https://login.example.com/token".into()),
            callback_url: Some("http://localhost:9000/cb".into()),
        }
    );
    // The secret alone is not a sign-in: the browser comes next.
    assert_ne!(stored(saved, secrets.unwrap()), Some(true));
}

#[gpui::test]
fn an_app_is_edited_without_retyping_its_secret(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    open(&view, 960., cx);
    let old = Server {
        client_id: Some("my-app".into()),
        app: OauthApp {
            client_auth: ClientAuth::Post,
            scope: Some("read".into()),
            ..OauthApp::default()
        },
        ..server(Auth::Oauth)
    };
    let record = Record::new(old.clone());
    fill(&view, Some(&record), &old, cx);
    assert!(cx.debug_bounds("mcp-app").is_some());
    let (saved, secrets) = read(&view, cx).unwrap();
    assert_eq!(saved, old);
    assert!(secrets.is_none());

    // The gateway carries the secret over to other scopes, not to another
    // client.
    set(&view, SCOPE, "read write", cx);
    let (saved, secrets) = read(&view, cx).unwrap();
    assert_eq!(saved.app.client_auth, ClientAuth::Post);
    assert!(secrets.is_none());
    set(&view, CLIENT, "other-app", cx);
    assert!(read(&view, cx).is_err());
    set(&view, CLIENT_SECRET, "typed", cx);
    let (_, secrets) = read(&view, cx).unwrap();
    assert!(matches!(secrets, Some(Secrets::Client(_))));
    set(&view, CLIENT_SECRET, "", cx);
    click(cx, "mcp-client-secret-remove");
    assert_eq!(read(&view, cx).unwrap().0.app.client_auth, ClientAuth::None);

    // Nothing typed stays behind a closed form.
    set(&view, CLIENT_SECRET, "typed", cx);
    click(cx, "mcp-reset");
    view.read_with(cx, |view, cx| {
        assert!(
            view.gateway.fields[CLIENT_SECRET]
                .read(cx)
                .text()
                .is_empty()
        );
    });
}

#[gpui::test]
fn client_credentials_need_an_id_and_a_secret(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    open(&view, 960., cx);
    fill(&view, None, &server(Auth::Oauth), cx);
    click(cx, "mcp-auth-3");
    assert!(cx.debug_bounds("mcp-client-auth-0").is_some());
    assert!(read(&view, cx).is_err());
    set(&view, CLIENT, "robot", cx);
    assert!(read(&view, cx).is_err());
    set(&view, CLIENT_SECRET, "s3cret", cx);
    let (saved, secrets) = read(&view, cx).unwrap();
    assert_eq!(saved.auth, Auth::ClientCredentials);
    assert_eq!(saved.app.client_auth, ClientAuth::Basic);
    assert_ne!(stored(saved, secrets.unwrap()), Some(false));
}

#[gpui::test]
fn a_missing_client_secret_is_asked_for_instead_of_a_sign_in(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let record = Record::new(Server {
        client_id: Some("my-app".into()),
        app: OauthApp {
            client_auth: ClientAuth::Basic,
            ..OauthApp::default()
        },
        ..server(Auth::Oauth)
    });
    let sign_in: &'static str = format!("mcp-sign-in-{}", record.id).leak();
    view.update(cx, |view, _| {
        view.gateway.settings.servers = vec![record.clone()];
        view.gateway.needs_client.insert(record.id);
    });
    open(&view, 960., cx);
    click(cx, sign_in);
    // No browser: the form opens where the secret goes.
    assert!(cx.debug_bounds("mcp-app").is_some());
    view.read_with(cx, |view, _| {
        assert!(!view.gateway.busy);
        assert!(view.gateway.form.client_kept);
    });
    // Another computer's sign-in needs no secret here.
    view.update(cx, |view, _| {
        let mut elsewhere = record.clone();
        elsewhere.shared = true;
        elsewhere.home = "other".into();
        assert!(view.gateway.wants_client_secret(&record));
        assert!(!view.gateway.wants_client_secret(&elsewhere));
    });
}

#[gpui::test]
fn every_choice_fits_a_narrow_window(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    open(&view, 640., cx);
    for auth in [
        Auth::Oauth,
        Auth::Bearer,
        Auth::Header,
        Auth::ClientCredentials,
        Auth::None,
    ] {
        fill(&view, None, &server(auth), cx);
        view.update(cx, |view, cx| {
            view.gateway.form.advanced = true;
            cx.notify();
        });
        draw(cx);
        let form = cx.debug_bounds("mcp-form").unwrap();
        for id in [
            "mcp-auth-0",
            "mcp-auth-3",
            "mcp-auth-4",
            "mcp-key-0",
            "mcp-key-remove-0",
            "mcp-app",
            "mcp-save",
        ] {
            if let Some(bounds) = cx.debug_bounds(id) {
                assert!(bounds.right() <= form.right() + px(0.5), "{auth:?} {id}");
            }
        }
    }
}

#[gpui::test]
fn a_command_line_proposal_fills_the_form(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    open(&view, 960., cx);
    let propose = |view: &mut SettingsWindow, sign_in, cx: &mut Context<SettingsWindow>| {
        view.propose_gateway("example".into(), TARGET.into(), vec![], sign_in, cx)
    };
    view.update(cx, |view, cx| {
        let sign_in = McpSignIn {
            auth: Some(McpAuth::Keys),
            headers: vec!["X-A".into(), "X-B".into()],
            params: vec!["token".into()],
            ..McpSignIn::default()
        };
        propose(view, sign_in, cx);
        assert_eq!(view.gateway.auth, Auth::Header);
        let names: Vec<_> = view
            .gateway
            .form
            .keys
            .iter()
            .map(|key| (key.param, key.name.read(cx).text().to_owned()))
            .collect();
        assert_eq!(
            names,
            [
                (false, "X-A".into()),
                (false, "X-B".into()),
                (true, "token".into())
            ]
        );
        let sign_in = McpSignIn {
            client_id: Some("my-app".into()),
            scope: Some("read".into()),
            ..McpSignIn::default()
        };
        propose(view, sign_in, cx);
        assert_eq!(view.gateway.auth, Auth::Oauth);
        assert!(view.gateway.form.advanced);
        let server = view.gateway_server(cx).unwrap();
        assert_eq!(server.client_id.as_deref(), Some("my-app"));
        assert_eq!(server.app.scope.as_deref(), Some("read"));
    });
}

#[test]
fn a_free_port_keeps_the_rest_of_the_callback() {
    let port = |url: Option<String>| url::Url::parse(&url.unwrap()).unwrap().port().unwrap();
    let default = with_free_port("", |_| true).unwrap();
    assert!(default.starts_with("http://127.0.0.1:") && default.ends_with("/callback"));
    let own = with_free_port("http://localhost:17824/cb", |_| true).unwrap();
    assert!(own.starts_with("http://localhost:") && own.ends_with("/cb"));
    // Never the port that did not work.
    assert_ne!(port(Some(own)), 17824);
    let busy = port(with_free_port("", |_| true));
    assert_ne!(port(with_free_port("", |port| port != busy)), busy);
    assert_eq!(with_free_port("", |_| false), None);
}

#[gpui::test]
fn the_form_picks_a_free_port(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    open(&view, 960., cx);
    let own = Server {
        client_id: Some("my-app".into()),
        ..server(Auth::Oauth)
    };
    fill(&view, None, &own, cx);
    click(cx, "mcp-callback-port");
    cx.run_until_parked();
    let (saved, _) = read(&view, cx).unwrap();
    let picked = saved.app.callback_url.unwrap();
    assert_ne!(picked, sheprd_mcp::client::oauth::CALLBACK_URL);
}

#[gpui::test]
fn a_busy_port_offers_another_one(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let record = Record::new(Server {
        client_id: Some("my-app".into()),
        ..server(Auth::Oauth)
    });
    view.update(cx, |view, _| {
        let state = &mut view.gateway;
        state.settings.servers = vec![record.clone()];
        state.place = gateway::Place::Row(record.id);
        state.error = Some("port 17823 is in use".into());
        state.busy_port = Some(record.id);
    });
    open(&view, 960., cx);
    click(cx, "mcp-replace-port");
    cx.run_until_parked();
    let (saved, _) = read(&view, cx).unwrap();
    assert!(saved.app.callback_url.is_some());
    view.read_with(cx, |view, _| {
        assert_eq!(view.gateway.editing.as_ref().unwrap().id, record.id);
        assert!(view.gateway.error.is_none());
    });
}

#[gpui::test]
fn a_link_shows_a_server_and_starts_nothing(cx: &mut TestAppContext) {
    let main = cx.add_window(crate::sidebar::layout_tests::fixture_window);
    let record = Record::new(server(Auth::None));
    cx.update(|cx| {
        let source = main.update(cx, |_, _, cx| cx.weak_entity()).unwrap();
        open_fixture(source, cx);
    });
    cx.run_until_parked();
    let settings = cx.update(|cx| cx.global::<SettingsWindowHandle>().window.unwrap());
    let known = record.clone();
    settings
        .update(cx, |view, _, cx| {
            view.init_gateway_fields(cx);
            view.gateway.settings.servers = vec![known];
            // Typed before the link came.
            view.fill_gateway(None, server(Auth::Bearer), None, cx);
        })
        .unwrap();
    for (id, shows) in [(record.id, true), (uuid::Uuid::new_v4(), false)] {
        cx.update(|cx| {
            let source = main.update(cx, |_, _, cx| cx.weak_entity()).unwrap();
            show_server(source, id, cx);
        });
        cx.run_until_parked();
        settings
            .read_with(cx, |view, _| {
                assert_eq!(view.section, Section::Mcp);
                assert_eq!(view.gateway_open_server().is_some(), shows);
                assert!(!view.gateway.busy);
                assert!(view.gateway.form.open);
            })
            .unwrap();
    }
}

#[test]
fn the_return_page_carries_only_the_record_and_speaks_plainly() {
    let record = Record::new(server(Auth::Oauth));
    let page = return_page(&record);
    assert_eq!(page.server, "example");
    let link = crate::link::Link::parse(&page.link.unwrap()).unwrap();
    assert_eq!(link, crate::link::Link::Mcp { server: record.id });
    // English is what the page says by itself, so neither may drift.
    assert_eq!(page.text, sheprd_mcp::client::oauth::PageText::default());
}
