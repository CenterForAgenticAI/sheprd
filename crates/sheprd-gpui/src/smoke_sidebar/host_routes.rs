//! Isolated native host-menu & connection-route picker screenshots, without a
//! running daemon or real network probes.
use super::*;
use crate::{
    endpoint::{
        Endpoint,
        routes::{ProbeResult, RouteProbe, RouteSource},
    },
    menu::devices::HostApp,
    state::ConnectionStatus,
};
use sheprd_client::{ConnectTarget, RouteKind, app_host::AppState};

const HOST_A: &str = "ssh:0123456789abcdef0123456789abcdef";
const HOST_B: &str = "ssh:1123456789abcdef0123456789abcdef";
const HOST_C: &str = "ssh:2123456789abcdef0123456789abcdef";

fn seed_hosts(view: &mut SheprdWindow) {
    view.endpoints.truncate(1);
    view.endpoints[0].connection.target = ConnectTarget::Local;
    view.endpoints[0].collapsed = true;
    view.endpoints[0].live.status = ConnectionStatus::Connected;

    let now = Instant::now();

    // Host 1: deduplicated multi-route host, currently using Local (LAN, 1 ms).
    let mut studio = Endpoint::new(
        HOST_A.into(),
        "studio-1".into(),
        ConnectTarget::Ssh {
            target: "dev@studio-1.local".into(),
            session: "default".into(),
        },
        true,
    );
    studio.live.status = ConnectionStatus::Connected;
    if let Some(routes) = studio.routes.as_mut() {
        routes.add_discovered(
            "studio-1.tail1234.ts.net".into(),
            RouteKind::Tailscale,
            RouteSource::TailscaleDiscovery,
        );
        routes.add_discovered(
            "dev@r-73d6e8be8c302847.sheprd.invalid".into(),
            RouteKind::Relay,
            RouteSource::Fleet,
        );
        routes.apply_probe(
            vec![
                ProbeResult {
                    target: "dev@studio-1.local".into(),
                    probe: RouteProbe::Reachable { rtt_ms: 1 },
                    detail: None,
                },
                ProbeResult {
                    target: "studio-1.tail1234.ts.net".into(),
                    probe: RouteProbe::Reachable { rtt_ms: 8 },
                    detail: None,
                },
                ProbeResult {
                    target: "dev@r-73d6e8be8c302847.sheprd.invalid".into(),
                    probe: RouteProbe::Reachable { rtt_ms: 45 },
                    detail: Some("fra1".into()),
                },
            ],
            now,
        );
    }

    // Host 2: Tailscale-active host.
    let mut mini = Endpoint::new(
        HOST_B.into(),
        "studio-2".into(),
        ConnectTarget::Ssh {
            target: "studio-2.tail1234.ts.net".into(),
            session: "default".into(),
        },
        true,
    );
    mini.live.status = ConnectionStatus::Connected;

    // Host 3: Relay-active host (shows globe icon in sidebar).
    let mut build = Endpoint::new(
        HOST_C.into(),
        "build-01".into(),
        ConnectTarget::Ssh {
            target: "dev@r-6daa517b70c09470.sheprd.invalid".into(),
            session: "default".into(),
        },
        true,
    );
    build.live.status = ConnectionStatus::Connected;

    view.endpoints.extend([studio, mini, build]);
}

pub(super) async fn run(handle: WindowHandle<SheprdWindow>, cx: &mut AsyncApp) -> Result<()> {
    for (theme, label) in [("Catppuccin Mocha", "dark"), ("Catppuccin Latte", "light")] {
        // `blocked`: Local stopped answering and Auto fell back to the
        // relay; `refused`: the check found macOS refusing the local network.
        // `app`: what the device said of its own Sheprd app.
        let running = HostApp::Known(AppState::Running);
        let stopped = HostApp::Known(AppState::Stopped);
        for (mode, open_picker, blocked, refused, app) in [
            ("host-menu", false, false, false, running),
            ("host-menu-app-stopped", false, false, false, stopped),
            (
                "host-menu-app-starting",
                false,
                false,
                false,
                HostApp::Starting,
            ),
            ("route-picker", true, false, false, running),
            ("route-picker-local-offline", true, true, false, running),
            ("route-picker-local-network", true, true, true, running),
        ] {
            handle.update(cx, |view, window, cx| -> Result<()> {
                view.config.theme = theme.into();
                view.theme = view.config.theme(label == "light")?;
                seed_hosts(view);
                // macOS refused the app the local network on the last check:
                // Local does not answer, and Auto fell back to the relay.
                if blocked
                    && let Some(studio) = view
                        .endpoints
                        .iter_mut()
                        .find(|endpoint| endpoint.id == HOST_A)
                    && let Some(routes) = studio.routes.as_mut()
                {
                    let relay = "dev@r-73d6e8be8c302847.sheprd.invalid";
                    routes.local_network_refused = refused;
                    routes.apply_probe(
                        vec![ProbeResult {
                            target: "dev@studio-1.local".into(),
                            probe: RouteProbe::Unreachable,
                            detail: None,
                        }],
                        Instant::now(),
                    );
                    routes.active = relay.into();
                    studio.connection.target = ConnectTarget::Ssh {
                        target: relay.into(),
                        session: "default".into(),
                    };
                }
                window.resize(size(px(760.), px(560.)));
                view.menu.reset();
                // A check already under way keeps the menu from asking the
                // made-up device over SSH.
                view.menu.host_apps.insert(HOST_A.into(), HostApp::Checking);
                view.open_host_menu(HOST_A, point(px(210.), px(120.)), window, cx);
                view.menu.host_apps.insert(HOST_A.into(), app);
                if open_picker {
                    view.open_device_routes(cx);
                }
                cx.notify();
                Ok(())
            })??;
            cx.background_executor()
                .timer(Duration::from_millis(650))
                .await;
            AnyWindowHandle::from(handle).update(cx, |_, window, cx| {
                window.draw(cx).clear(cx);
            })?;
            #[cfg(feature = "mockup")]
            if let Some(dir) = std::env::var_os("HERDR_TEST_HOST_ROUTES_CAPTURE") {
                let path = std::path::PathBuf::from(dir).join(format!("{mode}-{label}.png"));
                if !path.is_absolute() {
                    bail!("capture destination must be absolute");
                }
                let image = AnyWindowHandle::from(handle)
                    .update(cx, |_, window, _| window.render_to_image())??;
                cx.background_executor()
                    .spawn(async move {
                        if let Some(parent) = path.parent() {
                            std::fs::create_dir_all(parent)?;
                        }
                        image.save(&path).context("save native host routes capture")
                    })
                    .await?;
            }
            // Where the window cannot render itself to an image (Linux), an
            // outside tool captures each state while it is held on screen.
            if let Some(hold) = std::env::var("HERDR_TEST_HOST_ROUTES_HOLD_MS")
                .ok()
                .and_then(|ms| ms.parse().ok())
            {
                eprintln!("HOST ROUTES READY {mode}-{label}");
                cx.background_executor()
                    .timer(Duration::from_millis(hold))
                    .await;
            }
        }
    }
    Ok(())
}
