//! The Usage section's Machines page: each device's CPU and memory over the
//! range picked, drawn as a table, lines, or a heatmap, with whether it
//! needs replacing. The rows are prepared on the tick, at most once a
//! minute or when the view changes, so drawing only reads them.

use crate::browser::Slot;
use crate::capacity::{self, Capacity, Judgement, Layout, Range, Reason, Series, View};
use crate::devices_overview::{
    Device, Look, Parts, Place,
    fleet::{self, Agents, Fault, Fleet, Totals, aligned},
    network::Section,
};
use crate::i18n::fl;
use crate::{SheprdWindow, config::corners};
use gpui::{prelude::*, *};
use sheprd_client::link::ops::MetricsRange;
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

mod agents;
mod draw;

/// One device's history over the range shown, and its verdict.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub id: String,
    pub label: String,
    pub address: String,
    pub series: Series,
    /// None for a cloud machine, whose load this app does not sample.
    pub judgement: Option<Judgement>,
    /// Its own agents, once its service answered.
    pub agents: Option<Agents>,
    pub fault: Option<Fault>,
}

/// What the page draws, prepared on the tick.
#[derive(Default)]
pub(crate) struct Prepared {
    pub view: View,
    pub rows: Vec<Row>,
    pub totals: Totals,
    /// The last step of the range shown, since the epoch.
    pub last: u32,
    /// When the rows were read, in minutes, and for how many devices.
    minute: u64,
    devices: usize,
}

/// The rows of every device with a machine to ask, at `now` (a half-hour
/// slot).
pub(crate) fn prepare(capacity: &Capacity, devices: &[Device], range: Range, now: u64) -> Vec<Row> {
    devices
        .iter()
        .filter_map(|device| {
            let sampled = device.host.as_ref().map(capacity::key);
            if sampled.is_none() {
                fleet::key(device)?;
            }
            let empty = capacity::Track::default();
            let track = sampled.as_ref().and_then(|key| capacity.track(key));
            let track = track.unwrap_or(&empty);
            Some(Row {
                id: device.id.clone(),
                label: device.label.clone(),
                address: device.address.clone(),
                series: Series::of(track, now, range.step(), range.steps()),
                judgement: sampled.map(|_| capacity::judge(track, now)),
                agents: None,
                fault: None,
            })
        })
        .collect()
}

/// The rows and the fleet's sums over `view`'s range, whose last step is
/// `last`.
pub(super) fn gather(
    capacity: &Capacity,
    fleet: &Fleet,
    devices: &[Device],
    view: View,
    slot: u64,
    last: u32,
) -> (Vec<Row>, Totals, u32) {
    let range = view.shown();
    let mut rows = prepare(capacity, devices, view.range, slot);
    overlay(
        &mut rows,
        capacity,
        fleet,
        devices,
        (view.range, range),
        last,
    );
    (rows, fleet.totals(devices, range, last), last)
}

/// Puts what the devices' own services recorded into `rows`. Theirs has no
/// gap while this app was closed, so it goes before this app's samples, which
/// stay for the steps from before a service first ran.
fn overlay(
    rows: &mut [Row],
    capacity: &Capacity,
    fleet: &Fleet,
    devices: &[Device],
    (kept, range): (Range, MetricsRange),
    last: u32,
) {
    // This app keeps half hours, too coarse for the short ranges.
    let short = matches!(range, MetricsRange::Hour | MetricsRange::SixHours);
    for row in rows {
        if short {
            row.series = Series {
                cpu: vec![None; range.steps()],
                memory: vec![None; range.steps()],
            };
        }
        let Some(device) = devices.iter().find(|device| device.id == row.id) else {
            continue;
        };
        row.agents = fleet.agents(device, range, last);
        row.fault = fleet.fault(device, range);
        if let Some(metrics) = fleet.metrics(device, range)
            && metrics.cpu.iter().any(Option::is_some)
        {
            let mut own = Series {
                cpu: aligned(&metrics.cpu, metrics.last_step, last),
                memory: aligned(&metrics.memory, metrics.last_step, last),
            };
            let track = device
                .host
                .as_ref()
                .and_then(|host| capacity.track(&capacity::key(host)))
                .filter(|_| !short);
            if let Some(track) = track {
                // This app's steps end now; a service's at a whole step.
                let end = (u64::from(last) + 1) * kept.step() - 1;
                let sampled = Series::of(track, end, kept.step(), kept.steps());
                for (own, sampled) in [
                    (&mut own.cpu, sampled.cpu),
                    (&mut own.memory, sampled.memory),
                ] {
                    for (own, sampled) in own.iter_mut().zip(sampled) {
                        *own = own.or(sampled);
                    }
                }
            }
            row.series = own;
        }
    }
}

impl SheprdWindow {
    /// Reads the history again once a minute, when devices come or go, or
    /// when `force`d by a change of view. Without a store, in tests and
    /// fixtures, the rows stay as they are.
    pub(crate) fn poll_machines(&mut self, force: bool) {
        let now = SystemTime::now();
        let minute = now
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs() / 60);
        let prepared = &self.machines;
        if !force && prepared.minute == minute && prepared.devices == self.endpoints.len() {
            return;
        }
        let devices = self.overview_devices();
        let shown = self.machines.view;
        let slot = capacity::slot(now);
        // A change of view is kept even when another window changed the
        // saved one in the meantime.
        let fleet = &self.devices_overview.fleet;
        let read = capacity::read(|store| {
            let view = if force { shown } else { store.view() };
            let last = fleet::step(view.shown(), now);
            (view, gather(store, fleet, &devices, view, slot, last))
        });
        let prepared = &mut self.machines;
        prepared.minute = minute;
        prepared.devices = self.endpoints.len();
        if let Some((view, (rows, totals, last))) = read {
            prepared.view = view;
            prepared.rows = rows;
            prepared.totals = totals;
            prepared.last = last;
        }
    }

    pub(crate) fn set_machines_view(&mut self, view: View, cx: &mut Context<Self>) {
        if self.machines.view.shown() != view.shown() {
            self.devices_overview.fleet.hovered = None;
        }
        self.machines.view = view;
        capacity::set_view(view);
        if view.page == capacity::Page::Machines {
            self.read_fleet_metrics(view.shown(), false, cx);
        }
        self.poll_machines(true);
        self.ensure_usage_devices(cx);
        cx.notify();
    }
}

/// The layout switch, beside the history's heading.
fn layouts(look: &Look, view: View, cx: &mut Context<SheprdWindow>) -> Div {
    let layouts = Layout::ALL.map(|layout| {
        let (name, label) = match layout {
            Layout::Table => ("table", fl!("usage-machines-layout-table")),
            Layout::Lines => ("lines", fl!("usage-machines-layout-lines")),
            Layout::Heatmap => ("heatmap", fl!("usage-machines-layout-heatmap")),
        };
        segment(
            look,
            format!("usage-machines-{name}"),
            label,
            layout == view.layout,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.set_machines_view(View { layout, ..view }, cx);
        }))
    });
    switch(look).children(layouts)
}

/// The range switch, for the section's header: the whole page follows it.
pub(super) fn ranges(look: &Look, view: View, cx: &mut Context<SheprdWindow>) -> Div {
    let ranges = MetricsRange::ALL.map(|range| {
        let label = match range {
            MetricsRange::Hour => fl!("usage-machines-range-hour"),
            MetricsRange::SixHours => fl!("usage-machines-range-six-hours"),
            MetricsRange::Day => fl!("usage-machines-range-day"),
            MetricsRange::Week => fl!("usage-machines-range-week"),
            MetricsRange::Month => fl!("usage-machines-range-month"),
            MetricsRange::Quarter => fl!("usage-machines-range-quarter"),
        };
        let selector = format!("usage-machines-range-{}", range.name());
        segment(look, selector, label, range == view.shown()).on_click(cx.listener(
            move |this, _: &ClickEvent, _, cx| {
                this.set_machines_view(view.showing(range), cx);
            },
        ))
    });
    switch(look).children(ranges)
}

impl SheprdWindow {
    /// The Devices overview, with each machine's longer history under its
    /// devices.
    pub(super) fn render_usage_machines(&self, look: &Look, cx: &mut Context<Self>) -> Div {
        let heading = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("usage-machines-history")),
            )
            .child(div().flex_1())
            .child(layouts(look, self.machines.view, cx));
        let history = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading)
            .child(self.machines_body(look, cx));
        match self.devices_overview.page(Place::Usage) {
            Some(page) => {
                let parts = Parts {
                    activity: self.fleet_activity(look, cx),
                    history,
                };
                self.overview_content(look, page, Slot::BODY, Place::Usage, Some(parts), cx)
            }
            // Until the tick after a launch that restored this page.
            None => history,
        }
    }

    /// Whether the page's Overview shows, which the range switch is for.
    pub(super) fn machines_ranged(&self) -> bool {
        self.devices_overview
            .page(Place::Usage)
            .is_none_or(|page| page.network.section == Section::Overview)
    }

    /// Asks every device again now, as the Refresh button does.
    pub(super) fn refresh_machines(&mut self, cx: &mut Context<Self>) {
        self.read_fleet_metrics(self.machines.view.shown(), true, cx);
        self.poll_machines(true);
    }

    fn machines_body(&self, look: &Look, cx: &mut Context<Self>) -> Div {
        let empty = Default::default();
        let charted = self
            .devices_overview
            .page(Place::Usage)
            .map_or(&empty, |page| &page.charted);
        body(
            look,
            &self.machines,
            charted,
            (
                self.config.record_capacity,
                self.devices_overview
                    .fleet
                    .reading(self.machines.view.shown()),
            ),
            cx,
        )
    }
}

/// What a step covers, a note when nothing is recorded, and the rows.
fn body(
    look: &Look,
    prepared: &Prepared,
    charted: &HashSet<String>,
    (recording, reading): (bool, bool),
    cx: &mut Context<SheprdWindow>,
) -> Div {
    let theme = look.theme;
    let view = prepared.view;
    let range = view.shown();
    let rows: Vec<&Row> = prepared.rows.iter().collect();
    let recorded = rows.iter().any(|row| {
        row.series
            .cpu
            .iter()
            .chain(&row.series.memory)
            .any(Option::is_some)
    });
    let own = rows.iter().any(|row| row.agents.is_some());
    let note = if own {
        None
    } else if reading && !recorded {
        Some(fl!("usage-machines-reading"))
    } else if !recording {
        Some(fl!("usage-machines-off"))
    } else if !recorded {
        Some(fl!("usage-machines-empty"))
    } else {
        None
    };
    let layout = match view.layout {
        Layout::Table => draw::table(look, prepared, charted, cx),
        Layout::Lines => draw::lines(look, &rows, range),
        Layout::Heatmap => draw::heatmap(look, &rows, range),
    };
    div()
        .debug_selector(|| "usage-machines".into())
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .text_size(look.small())
                .text_color(rgb(theme.subtext()))
                .child(step_text(range)),
        )
        .children(note.map(|note| {
            div()
                .text_size(look.small())
                .text_color(rgb(theme.subtext()))
                .child(note)
        }))
        .when(!rows.is_empty(), |page| page.child(layout))
}

/// A row of segments, such as the page, layout, or range picker.
pub(super) fn switch(look: &Look) -> Div {
    div()
        .flex()
        .flex_none()
        .p(px(2.))
        .gap(px(2.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(look.theme.active))
}

pub(super) fn segment(look: &Look, selector: String, label: String, on: bool) -> Stateful<Div> {
    let theme = look.theme;
    let hover = theme.active;
    let id = selector.clone();
    div()
        .id(SharedString::from(id))
        .debug_selector(move || selector.clone())
        .px_2()
        .rounded(px(corners::SMALL))
        .text_size(look.small())
        .cursor_pointer()
        .when(on, |el| {
            el.bg(rgb(theme.active)).text_color(rgb(theme.foreground))
        })
        .when(!on, |el| {
            el.text_color(rgb(theme.subtext()))
                .hover(move |style| style.bg(rgb(hover)))
        })
        .child(label)
}

/// What one step of `range` covers.
fn step_text(range: MetricsRange) -> String {
    let minutes = u64::from(range.step());
    if minutes == 1 {
        return fl!("usage-machines-step-minute");
    }
    let (unit, count) = match minutes {
        m if m < 60 => ("minutes", m),
        m if m < 24 * 60 => ("hours", m / 60),
        m => ("days", m / (24 * 60)),
    };
    fl!("usage-machines-step", unit = unit, count = count)
}

fn axis_start(range: MetricsRange) -> String {
    let range = match range {
        MetricsRange::Hour => return fl!("usage-machines-axis-hour"),
        MetricsRange::SixHours => return fl!("usage-machines-axis-six-hours"),
        MetricsRange::Day => "day",
        MetricsRange::Week => "week",
        MetricsRange::Month => "month",
        MetricsRange::Quarter => "quarter",
    };
    fl!("usage-machines-axis-start", range = range)
}

fn reason_text(reason: Reason) -> String {
    let name = |metric| match metric {
        capacity::Metric::Cpu => "cpu",
        capacity::Metric::Memory => "memory",
    };
    match reason {
        Reason::Collecting { days } => fl!("usage-machines-reason-collecting", days = days),
        Reason::Full { metric, days, of } => fl!(
            "usage-machines-reason-full",
            metric = name(metric),
            days = days,
            of = of
        ),
        Reason::Filling { metric, months } => fl!(
            "usage-machines-reason-filling",
            metric = name(metric),
            months = months
        ),
        Reason::Steady { metric } => fl!("usage-machines-reason-steady", metric = name(metric)),
        Reason::Room => fl!("usage-machines-reason-room"),
    }
}
