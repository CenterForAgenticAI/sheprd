//! The Usage section's Machines page: each device's CPU and memory over the
//! range picked, drawn as a table, lines, or a heatmap, with whether it
//! needs replacing. The rows are prepared on the tick, at most once a
//! minute or when the view changes, so drawing only reads them.

use crate::capacity::{self, Capacity, Judgement, Layout, Range, Reason, Series, View};
use crate::devices_overview::{Device, Look};
use crate::i18n::fl;
use crate::{SheprdWindow, config::corners};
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

/// What the page draws, prepared on the tick.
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
        let read = capacity::read(|store| {
            let view = if force { shown } else { store.view() };
            (view, prepare(store, &devices, view.range, slot))
        });
        let prepared = &mut self.machines;
        prepared.minute = minute;
        prepared.devices = self.endpoints.len();
        if let Some((view, rows)) = read {
            prepared.view = view;
            prepared.rows = rows;
        }
    }

    pub(crate) fn set_machines_view(&mut self, view: View, cx: &mut Context<Self>) {
        self.machines.view = view;
        capacity::set_view(view);
        self.poll_machines(true);
        cx.notify();
    }
}

/// The layout and range switches, for the section's header.
pub(super) fn controls(look: &Look, view: View, cx: &mut Context<SheprdWindow>) -> Div {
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
    let ranges = Range::ALL.map(|range| {
        let label = match range {
            Range::Day => fl!("usage-machines-range-day"),
            Range::Week => fl!("usage-machines-range-week"),
            Range::Month => fl!("usage-machines-range-month"),
            Range::Quarter => fl!("usage-machines-range-quarter"),
        };
        let selector = format!("usage-machines-range-{}", range.name());
        segment(look, selector, label, range == view.range).on_click(cx.listener(
            move |this, _: &ClickEvent, _, cx| {
                this.set_machines_view(View { range, ..view }, cx);
            },
        ))
    });
    div()
        .flex()
        .flex_wrap()
        .gap_3()
        .child(switch(look).children(layouts))
        .child(switch(look).children(ranges))
}

/// What a step covers, a note when nothing is recorded, and the rows.
pub(super) fn body(look: &Look, prepared: &Prepared, recording: bool) -> Div {
    let theme = look.theme;
    let view = prepared.view;
    let rows: Vec<&Row> = prepared.rows.iter().collect();
    let recorded = rows.iter().any(|row| {
        row.series
            .cpu
            .iter()
            .chain(&row.series.memory)
            .any(Option::is_some)
    });
    let note = if !recording {
        Some(fl!("usage-machines-off"))
    } else if !recorded {
        Some(fl!("usage-machines-empty"))
    } else {
        None
    };
    let layout = match view.layout {
        Layout::Table => draw::table(look, &rows),
        Layout::Lines => draw::lines(look, &rows, view.range),
        Layout::Heatmap => draw::heatmap(look, &rows, view.range),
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
                .child(step_text(view.range)),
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
fn step_text(range: Range) -> String {
    let minutes = range.step_seconds() / 60;
    let (unit, count) = match minutes {
        m if m < 60 => ("minutes", m),
        m if m < 24 * 60 => ("hours", m / 60),
        m => ("days", m / (24 * 60)),
    };
    fl!("usage-machines-step", unit = unit, count = count)
}

fn axis_start(range: Range) -> String {
    let range = match range {
        Range::Day => "day",
        Range::Week => "week",
        Range::Month => "month",
        Range::Quarter => "quarter",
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
