#![allow(clippy::unwrap_used)]

use super::{Map, diagram};
use crate::devices_overview::{Device, Link, Route};
use moonframe_diagram::{EdgeKind, Tone};
use sheprd_client::protocol::AgentStatus;

fn device(label: &str, route: Route, link: Link) -> Device {
    let mut device = Device::for_test(label, link, &[AgentStatus::Working, AgentStatus::Idle]);
    device.route = route;
    device
}

/// A label without Fluent's isolation marks around its numbers.
fn plain(text: Option<&String>) -> String {
    text.unwrap().replace(['\u{2068}', '\u{2069}'], "")
}

#[test]
fn hosts_hang_from_this_computer_by_how_they_are_reached() {
    let devices = [
        device("studio", Route::This, Link::Online),
        device("build-01", Route::Ssh, Link::Online),
        device("build-02", Route::Ssh, Link::Offline),
        device("mac-mini", Route::Relay, Link::Connecting),
        device("garage", Route::Relay, Link::Disabled),
    ];
    let shown: Vec<&Device> = devices.iter().collect();
    let map = diagram(&shown);
    // This computer, two routes, four hosts; this computer is not its own host.
    assert_eq!(map.nodes.len(), 7);
    assert!(map.node("device-studio").is_none());
    let root = map.node("this").unwrap();
    assert_eq!(plain(root.sublabel.as_ref()), "1/2 working");
    let ssh = map.node("route-Ssh").unwrap();
    assert_eq!(plain(ssh.sublabel.as_ref()), "2 devices");

    let edge = |to: &str| map.edges.iter().find(|edge| edge.to == to).unwrap();
    assert_eq!(edge("route-Ssh").from, "this");
    assert_eq!(edge("route-Relay").kind, EdgeKind::Dashed);
    assert_eq!(edge("device-build-01").from, "route-Ssh");
    assert_eq!(
        edge("device-build-01").tone,
        None,
        "a reached host's line is plain"
    );
    assert_eq!(edge("device-build-02").tone, Some(Tone::Danger));
    assert_eq!(edge("device-mac-mini").kind, EdgeKind::Dashed);
    assert_eq!(
        edge("device-garage").kind,
        EdgeKind::Dotted,
        "a disabled host"
    );

    let tone = |id: &str| map.node(id).unwrap().tone;
    assert_eq!(tone("device-build-01"), Some(Tone::Success));
    assert_eq!(tone("device-mac-mini"), Some(Tone::Warning));
    assert_eq!(
        plain(map.node("device-build-02").unwrap().sublabel.as_ref()),
        "Offline"
    );
}

#[test]
fn the_chart_is_kept_while_the_map_says_the_same() {
    let devices = [device("build-01", Route::Ssh, Link::Online)];
    let shown: Vec<&Device> = devices.iter().collect();
    let map = Map::default();
    let first = map.chart(diagram(&shown)).unwrap();
    let again = map.chart(diagram(&shown)).unwrap();
    assert!(std::rc::Rc::ptr_eq(&first, &again));
    let changed = [device("build-01", Route::Ssh, Link::Offline)];
    let shown: Vec<&Device> = changed.iter().collect();
    assert!(!std::rc::Rc::ptr_eq(
        &first,
        &map.chart(diagram(&shown)).unwrap()
    ));
}
