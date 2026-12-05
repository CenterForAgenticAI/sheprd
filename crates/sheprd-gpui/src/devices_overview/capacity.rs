//! The Capacity panel: each device's CPU and memory over the range picked,
//! drawn as a table, lines, or a heatmap, with whether it needs replacing.
//! The rows are prepared on the tick, at most once a minute or when the
//! view changes, so drawing only reads them.

use super::{Device, view::Look};
use crate::capacity::{self, Capacity, Judgement, Layout, Range, Reason, Series, View};
use crate::i18n::fl;
use crate::{SheprdWindow, browser::Slot, config::corners};
use gpui::{prelude::*, *};
use std::time::{SystemTime, UNIX_EPOCH};

mod draw;

/// One device's history over the range shown, and its verdict.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub id: String,
    pub label: String,
    pub address: String,
    pub series: Series,
    pub judgement: Judgement,
}

/// What the panel draws, prepared on the tick.
#[derive(Default)]
pub(crate) struct Prepared {
    pub view: View,
    pub rows: Vec<Row>,
    /// When the rows were read, in minutes, and for how many devices.
    minute: u64,
    devices: usize,
}

/// The rows of every device with a host to sample, at `now` (a half-hour
/// slot).
pub(crate) fn prepare(capacity: &Capacity, devices: &[Device], range: Range, now: u64) -> Vec<Row> {
    devices
        .iter()
        .filter_map(|device| {
            let key = capacity::key(device.host.as_ref()?);
            let empty = capacity::Track::default();
            let track = capacity.track(&key).unwrap_or(&empty);
            Some(Row {
                id: device.id.clone(),
                label: device.label.clone(),
                address: device.address.clone(),
                series: Series::of(track, now, range.step(), range.steps()),
                judgement: capacity::judge(track, now),
            })
        })
        .collect()
}

impl SheprdWindow {
    /// Reads the history again once a minute, when devices come or go, or
    /// when `force`d by a change of view. Without a store, in tests and
    /// fixtures, the rows stay as they are.
    pub(super) fn poll_capacity(&mut self, force: bool) {
        let now = SystemTime::now();
        let minute = now
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs() / 60);
        let prepared = &self.devices_overview.capacity;
        if !force && prepared.minute == minute && prepared.devices == self.endpoints.len() {
            return;
        }
        let devices = self.overview_devices();
        let shown = self.devices_overview.capacity.view;
        let slot = capacity::slot(now);
        // A change of view is kept even when another window changed the
        // saved one in the meantime.
        let read = capacity::read(|store| {
            let view = if force { shown } else { store.view() };
            (view, prepare(store, &devices, view.range, slot))
        });
        let prepared = &mut self.devices_overview.capacity;
        prepared.minute = minute;
        prepared.devices = self.endpoints.len();
        if let Some((view, rows)) = read {
            prepared.view = view;
            prepared.rows = rows;
        }
    }

    fn set_capacity_view(&mut self, view: View, cx: &mut Context<Self>) {
        self.devices_overview.capacity.view = view;
        capacity::set_view(view);
        self.poll_capacity(true);
        cx.notify();
    }
}

/// The panel: its title, what a step covers, the layout and range
/// switches, and the rows of the devices `shown`.
pub(super) fn panel(
    look: &Look,
    prepared: &Prepared,
    shown: &[&Device],
    recording: bool,
    slot: Slot,
    cx: &mut Context<SheprdWindow>,
) -> Div {
    let theme = look.theme;
    let view = prepared.view;
    let rows: Vec<&Row> = prepared
        .rows
        .iter()
        .filter(|row| shown.iter().any(|device| device.id == row.id))
        .collect();
    let layouts = Layout::ALL.map(|layout| {
        let name = match layout {
            Layout::Table => "table",
            Layout::Lines => "lines",
            Layout::Heatmap => "heatmap",
        };
        let label = match layout {
            Layout::Table => fl!("devices-capacity-layout-table"),
            Layout::Lines => fl!("devices-capacity-layout-lines"),
            Layout::Heatmap => fl!("devices-capacity-layout-heatmap"),
        };
        segment(
            look,
            slot.selector(&format!("devices-capacity-{name}")),
            label,
            layout == view.layout,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.set_capacity_view(View { layout, ..view }, cx);
        }))
    });
    let ranges = Range::ALL.map(|range| {
        let label = match range {
            Range::Day => fl!("devices-capacity-range-day"),
            Range::Week => fl!("devices-capacity-range-week"),
            Range::Month => fl!("devices-capacity-range-month"),
            Range::Quarter => fl!("devices-capacity-range-quarter"),
        };
        let selector = slot.selector(&format!("devices-capacity-range-{}", range.name()));
        segment(look, selector, label, range == view.range).on_click(cx.listener(
            move |this, _: &ClickEvent, _, cx| {
                this.set_capacity_view(View { range, ..view }, cx);
            },
        ))
    });
    let header = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_3()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(fl!("devices-capacity-title")),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(120.))
                .truncate()
                .text_size(look.small())
                .text_color(rgb(theme.subtext()))
                .child(step_text(view.range)),
        )
        .child(switch(look).children(layouts))
        .child(switch(look).children(ranges));
    let recorded = rows.iter().any(|row| {
        row.series
            .cpu
            .iter()
            .chain(&row.series.memory)
            .any(Option::is_some)
    });
    let note = if !recording {
        Some(fl!("devices-capacity-off"))
    } else if !recorded {
        Some(fl!("devices-capacity-empty"))
    } else {
        None
    };
    let body = match view.layout {
        Layout::Table => draw::table(look, &rows),
        Layout::Lines => draw::lines(look, &rows, view.range),
        Layout::Heatmap => draw::heatmap(look, &rows, view.range),
    };
    div()
        .debug_selector(move || slot.selector("devices-capacity"))
        .flex()
        .flex_col()
        .gap_2()
        .child(header)
        .children(note.map(|note| {
            div()
                .text_size(look.small())
                .text_color(rgb(theme.subtext()))
                .child(note)
        }))
        .when(!rows.is_empty(), |panel| panel.child(body))
}

fn switch(look: &Look) -> Div {
    div()
        .flex()
        .flex_none()
        .p(px(2.))
        .gap(px(2.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(look.theme.active))
}

fn segment(look: &Look, selector: String, label: String, on: bool) -> Stateful<Div> {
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
fn step_text(range: Range) -> String {
    let minutes = range.step_seconds() / 60;
    let (unit, count) = match minutes {
        m if m < 60 => ("minutes", m),
        m if m < 24 * 60 => ("hours", m / 60),
        m => ("days", m / (24 * 60)),
    };
    fl!("devices-capacity-step", unit = unit, count = count)
}

pub(super) fn axis_start(range: Range) -> String {
    let range = match range {
        Range::Day => "day",
        Range::Week => "week",
        Range::Month => "month",
        Range::Quarter => "quarter",
    };
    fl!("devices-capacity-axis-start", range = range)
}

pub(super) fn reason_text(reason: Reason) -> String {
    let name = |metric| match metric {
        capacity::Metric::Cpu => "cpu",
        capacity::Metric::Memory => "memory",
    };
    match reason {
        Reason::Collecting { days } => fl!("devices-capacity-reason-collecting", days = days),
        Reason::Full { metric, days, of } => {
            fl!(
                "devices-capacity-reason-full",
                metric = name(metric),
                days = days,
                of = of
            )
        }
        Reason::Filling { metric, months } => {
            fl!(
                "devices-capacity-reason-filling",
                metric = name(metric),
                months = months
            )
        }
        Reason::Steady { metric } => fl!("devices-capacity-reason-steady", metric = name(metric)),
        Reason::Room => fl!("devices-capacity-reason-room"),
    }
}
