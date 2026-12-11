//! The host map: this computer, each way the app reaches other devices, and
//! the devices, left to right, laid out and drawn by Moonframe's diagram
//! crate as chat diagrams are. Built from the devices the overview lists
//! when the tab draws; its chart, and so its layout, is kept while the map
//! says the same.

use super::{Device, Link, Look, Route};
use crate::{
    SheprdWindow,
    browser::Slot,
    chat::{Chart, DiagramPalette, diagram_picture},
    i18n::fl,
};
use gpui::{prelude::*, *};
use moonframe_diagram::{Diagram, Direction, Edge, EdgeKind, Node, NodeKind, Options, Size, Tone};
use std::{collections::BTreeMap, rc::Rc};

/// The tallest the map stands before it is shrunk to fit: room for every
/// host of a big fleet at full size, the page scrolling past it.
const MOST_HEIGHT: f32 = 4000.;

const THIS: &str = "this";

/// The map of `devices`.
pub(crate) fn diagram(devices: &[&Device]) -> Diagram {
    let mut diagram = Diagram {
        direction: Direction::Right,
        ..Diagram::default()
    };
    let mut root = Node::new(THIS, fl!("devices-overview-map-this"));
    root.kind = NodeKind::Pill;
    root.tone = Some(Tone::Accent);
    root.sublabel = devices
        .iter()
        .find(|device| device.route == Route::This)
        .map(|device| status(device));
    diagram.nodes.push(root);
    let mut routes: BTreeMap<Route, Vec<&Device>> = BTreeMap::new();
    for device in devices.iter().filter(|device| device.route != Route::This) {
        routes.entry(device.route).or_default().push(device);
    }
    for (route, devices) in routes {
        let id = format!("route-{route:?}");
        let mut node = Node::new(id.clone(), route_label(route));
        node.kind = NodeKind::Pill;
        node.sublabel = Some(fl!(
            "devices-overview-map-route-count",
            count = devices.len()
        ));
        diagram.nodes.push(node);
        let mut edge = Edge::new(format!("{THIS}-{id}"), THIS, id.clone());
        edge.kind = line(route);
        diagram.edges.push(edge);
        for device in devices {
            let node_id = format!("device-{}", device.id);
            let mut node = Node::new(node_id.clone(), device.label.clone());
            node.kind = NodeKind::Rounded;
            node.sublabel = Some(status(device));
            node.tone = tone(device.link);
            diagram.nodes.push(node);
            let mut edge = Edge::new(format!("{id}-{node_id}"), id.clone(), node_id);
            edge.kind = if device.link == Link::Disabled {
                EdgeKind::Dotted
            } else {
                line(route)
            };
            edge.tone = tone(device.link).filter(|tone| *tone != Tone::Success);
            diagram.edges.push(edge);
        }
    }
    diagram
}

fn route_label(route: Route) -> String {
    match route {
        Route::This => fl!("devices-overview-map-this"),
        Route::Local => fl!("devices-overview-map-route-local"),
        Route::Ssh => fl!("devices-overview-map-route-ssh"),
        Route::Relay => fl!("devices-overview-map-route-relay"),
        Route::Wsl => fl!("devices-overview-map-route-wsl"),
        #[cfg(feature = "cloud")]
        Route::Cloud => fl!("devices-overview-map-route-cloud"),
    }
}

/// A direct connection is a solid line, one through relays dashed, a cloud
/// provider's dotted.
fn line(route: Route) -> EdgeKind {
    match route {
        Route::Relay => EdgeKind::Dashed,
        #[cfg(feature = "cloud")]
        Route::Cloud => EdgeKind::Dotted,
        Route::This | Route::Local | Route::Ssh | Route::Wsl => EdgeKind::Solid,
    }
}

fn tone(link: Link) -> Option<Tone> {
    Some(match link {
        Link::Online => Tone::Success,
        Link::Connecting => Tone::Warning,
        Link::Offline => Tone::Danger,
        Link::Disabled => Tone::Muted,
    })
}

/// A device's second line: its agents while reached, else why not.
fn status(device: &Device) -> String {
    match device.link {
        Link::Online if device.tally.total() == 0 => fl!("devices-overview-no-agents"),
        Link::Online => fl!(
            "devices-overview-agents-working",
            working = device.tally.working,
            total = device.tally.total()
        ),
        Link::Connecting => fl!("devices-overview-connecting"),
        Link::Offline => fl!("devices-overview-offline"),
        Link::Disabled => fl!("devices-overview-disabled"),
    }
}

/// Hosts stacked closer than a chat diagram's boxes, so a fleet of tens of
/// hosts stays a page or two tall.
pub(crate) fn options() -> Options {
    Options {
        node_gap: 10.,
        rank_gap: 72.,
        padding: Size::new(14., 5.),
        min_node: Size::new(72., 34.),
        ..Options::default()
    }
}

/// A tab's map: its chart, kept while the devices draw the same diagram.
#[derive(Default)]
pub(crate) struct Map {
    chart: std::cell::RefCell<Option<Rc<Chart>>>,
}

impl Map {
    fn chart(&self, diagram: Diagram) -> Option<Rc<Chart>> {
        let mut kept = self.chart.borrow_mut();
        if let Some(chart) = &*kept
            && *chart.diagram() == diagram
        {
            return Some(chart.clone());
        }
        let chart = Chart::of("hosts", diagram, options()).map(Rc::new);
        kept.clone_from(&chart);
        chart
    }
}

impl SheprdWindow {
    /// The map of `devices` for the tab whose page keeps `map`.
    pub(super) fn host_map(
        &self,
        look: &Look,
        devices: &[&Device],
        map: &Map,
        slot: Slot,
    ) -> AnyElement {
        let panel = look
            .panel()
            .debug_selector(move || slot.selector("devices-map"))
            .p_3();
        match map.chart(diagram(devices)) {
            Some(chart) => panel
                .child(diagram_picture(
                    chart,
                    DiagramPalette::of(look.theme, look.ui),
                    MOST_HEIGHT,
                ))
                .into_any_element(),
            None => panel
                .text_color(rgb(look.theme.subtext()))
                .child(fl!("devices-overview-map-too-big"))
                .into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests;
