//! The panel's three layouts. Bars, lines and cells paint on canvases, so
//! 48 steps of many devices stay a handful of elements.

use super::{Prepared, Row, agents, axis_start, reason_text};
use crate::SheprdWindow;
use crate::capacity::{FULL, TIGHT, Verdict, busy};
use crate::config::{Theme, corners, mix};
use crate::devices_overview::Look;
use crate::devices_overview::{Place, fleet::Fault};
use crate::i18n::fl;
use gpui::{prelude::*, *};
use sheprd_client::link::ops::MetricsRange;
use std::collections::HashSet;

const NAME_WIDTH: f32 = 190.;
const VERDICT_WIDTH: f32 = 190.;
const TAG_WIDTH: f32 = 34.;
/// The dashed mark on the line charts.
const MARK: f32 = 80.;

/// Green under [`TIGHT`], yellow to [`FULL`], red above.
fn level(theme: &Theme, value: u8) -> u32 {
    let slot = if value >= FULL {
        1
    } else if value >= TIGHT {
        3
    } else {
        2
    };
    theme.ink(theme.palette[slot])
}

fn verdict_color(look: &Look, verdict: Verdict) -> u32 {
    let theme = look.theme;
    match verdict {
        Verdict::Collecting => theme.muted,
        Verdict::Headroom => theme.ink(theme.palette[2]),
        Verdict::Tight => theme.ink(theme.palette[3]),
        Verdict::Upgrade => theme.ink(theme.palette[1]),
    }
}

fn verdict_label(verdict: Verdict) -> String {
    match verdict {
        Verdict::Collecting => fl!("usage-machines-verdict-collecting"),
        Verdict::Headroom => fl!("usage-machines-verdict-headroom"),
        Verdict::Tight => fl!("usage-machines-verdict-tight"),
        Verdict::Upgrade => fl!("usage-machines-verdict-upgrade"),
    }
}

fn chip(look: &Look, verdict: Verdict) -> Div {
    let color = verdict_color(look, verdict);
    div()
        .flex_none()
        .px_2()
        .rounded(px(corners::CONTROL))
        .bg(rgb(mix(look.theme.surface, color, 22)))
        .text_color(rgb(color))
        .text_size(look.small())
        .font_weight(FontWeight::MEDIUM)
        .child(verdict_label(verdict))
}

fn tiny(look: &Look) -> Pixels {
    px(look.ui.size - 2.)
}

/// Steps as bars, each colored by how full it was; the latest is brightest.
fn bars(theme: &Theme, values: &[Option<u8>], height: f32) -> AnyElement {
    let values = values.to_vec();
    let colors: Vec<u32> = values
        .iter()
        .map(|v| level(theme, v.unwrap_or(0)))
        .collect();
    let (surface, baseline) = (theme.surface, theme.active);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            window.paint_quad(fill(
                Bounds::new(
                    point(bounds.origin.x, bounds.bottom() - px(1.)),
                    size(bounds.size.width, px(1.)),
                ),
                rgb(baseline),
            ));
            let width = f32::from(bounds.size.width) / values.len().max(1) as f32;
            let gap = if width > 3. { 1. } else { 0. };
            let h = f32::from(bounds.size.height);
            for (index, value) in values.iter().enumerate() {
                let Some(value) = value else { continue };
                let tall = (h * f32::from(*value) / 100.).max(1.);
                let color = if index + 1 == values.len() {
                    colors[index]
                } else {
                    mix(surface, colors[index], 75)
                };
                window.paint_quad(fill(
                    Bounds::new(
                        point(
                            bounds.origin.x + px(index as f32 * width),
                            bounds.bottom() - px(tall),
                        ),
                        size(px((width - gap).max(0.5)), px(tall)),
                    ),
                    rgb(color),
                ));
            }
        },
    )
    .w_full()
    .h(px(height))
    .into_any_element()
}

fn percent(look: &Look, value: Option<u8>) -> Div {
    let text = value.map_or_else(|| "–".to_owned(), |value| format!("{value}%"));
    look.mono(text).w(px(40.)).flex_none().text_color(rgb(
        value.map_or(look.theme.muted, |value| level(look.theme, value))
    ))
}

/// The device's agents beside its CPU and memory, or why there are none.
fn agents_cell(look: &Look, row: &Row, peak: u32) -> Div {
    let cell = div().flex_1().min_w(px(120.));
    let Some(own) = &row.agents else {
        return cell
            .text_size(look.small())
            .text_color(rgb(look.theme.muted))
            .children(row.fault.map(fault_text));
    };
    cell.flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(tiny(look))
                .text_color(rgb(match row.fault {
                    Some(_) => look.theme.ink(look.theme.palette[3]),
                    None => look.theme.muted,
                }))
                .child(agents_caption(row.fault)),
        )
        .child(agents::steps(look, own, peak, 26.))
}

/// Above a device's agents, which stay as last read when a read fails.
fn agents_caption(fault: Option<Fault>) -> String {
    match fault {
        Some(_) => fl!("usage-machines-agents-stale"),
        None => fl!("usage-machines-agents"),
    }
}

fn fault_text(fault: Fault) -> String {
    match fault {
        Fault::Outdated => fl!("usage-machines-agents-outdated"),
        Fault::Unrecorded => fl!("usage-machines-agents-unrecorded"),
        Fault::Unidentified => fl!("usage-machines-agents-unidentified"),
        Fault::Failed => fl!("usage-machines-agents-failed"),
    }
}

/// A device's charts at full size, under its row.
fn charts(look: &Look, row: &Row, range: MetricsRange) -> Div {
    let panel = |label: String, chart: AnyElement| {
        div()
            .flex_1()
            .min_w(px(200.))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(look.small())
                    .text_color(rgb(look.theme.subtext()))
                    .child(label),
            )
            .child(chart)
            .child(axis(look, range))
    };
    let load = |values: &Vec<Option<u8>>| {
        line_chart(
            look.theme,
            vec![(values.clone(), line_color(look.theme, 0))],
            100.,
        )
    };
    div()
        .flex()
        .flex_wrap()
        .gap_4()
        .px_3()
        .pb_3()
        .children(row.agents.as_ref().map(|own| {
            let peak = own.peak();
            panel(
                fl!("usage-machines-agents-peak", peak = peak),
                agents::steps(look, own, peak, 100.),
            )
        }))
        .child(panel(fl!("usage-machines-cpu"), load(&row.series.cpu)))
        .child(panel(
            fl!("usage-machines-memory"),
            load(&row.series.memory),
        ))
}

fn metric(look: &Look, label: String, values: &[Option<u8>]) -> Div {
    div()
        .flex_1()
        .min_w(px(90.))
        .flex()
        .items_end()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(tiny(look))
                        .text_color(rgb(look.theme.muted))
                        .child(label),
                )
                .child(bars(look.theme, values, 26.)),
        )
        .child(percent(look, busy(values)))
}

fn name(look: &Look, row: &Row, width: f32) -> Div {
    div()
        .w(px(width))
        .flex_none()
        .min_w_0()
        .child(div().truncate().child(row.label.clone()))
        .child(
            div()
                .truncate()
                .text_size(look.small())
                .text_color(rgb(look.theme.muted))
                .child(row.address.clone()),
        )
}

pub(super) fn table(
    look: &Look,
    prepared: &Prepared,
    charted: &HashSet<String>,
    cx: &mut Context<SheprdWindow>,
) -> AnyElement {
    let theme = look.theme;
    let range = prepared.view.shown();
    // One scale, so the devices' agents compare.
    let peak = prepared
        .rows
        .iter()
        .filter_map(|row| row.agents.as_ref())
        .map(|own| own.peak())
        .max()
        .unwrap_or(0);
    let rows = prepared.rows.iter().enumerate().map(|(index, row)| {
        let id = row.id.clone();
        let selector = format!("usage-machines-row-{}", row.id);
        let open = charted.contains(&row.id);
        let line = div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector.clone())
            .cursor_pointer()
            .hover(|style| style.bg(rgb(theme.active)))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(page) = this.devices_overview.page_mut(Place::Usage) {
                    if !page.charted.remove(&id) {
                        page.charted.insert(id.clone());
                    }
                    cx.notify();
                }
            }))
            .flex()
            .flex_wrap()
            .items_center()
            .gap_4()
            .px_3()
            .py_2()
            .child(name(look, row, NAME_WIDTH))
            .child(agents_cell(look, row, peak))
            .child(metric(look, fl!("usage-machines-cpu"), &row.series.cpu))
            .child(metric(
                look,
                fl!("usage-machines-memory"),
                &row.series.memory,
            ))
            .child(
                div()
                    .w(px(VERDICT_WIDTH))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(2.))
                    .children(row.judgement.map(|judgement| chip(look, judgement.verdict)))
                    .children(row.judgement.map(|judgement| {
                        div()
                            .text_size(tiny(look))
                            .text_color(rgb(theme.subtext()))
                            .child(reason_text(judgement.reason))
                    })),
            );
        let selector = format!("usage-machines-charts-{}", row.id);
        div()
            .when(index > 0, |el| {
                el.border_t_1().border_color(rgb(theme.active))
            })
            .child(line)
            .when(open, |unit| {
                unit.child(charts(look, row, range).debug_selector(move || selector.clone()))
            })
    });
    look.panel().children(rows).into_any_element()
}

/// A line color per device. Red stays for warnings; past five devices the
/// colors repeat, as the legend shows.
fn line_color(theme: &Theme, index: usize) -> u32 {
    let slot = [4, 5, 6, 3, 2][index % 5];
    theme.ink(theme.palette[slot])
}

fn line_chart(theme: &Theme, series: Vec<(Vec<Option<u8>>, u32)>, height: f32) -> AnyElement {
    let grid = theme.active;
    let mark = mix(theme.surface, theme.ink(theme.palette[1]), 70);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let h = f32::from(bounds.size.height);
            let w = f32::from(bounds.size.width);
            let y = |value: f32| bounds.bottom() - px(h * value / 100.);
            for level in [0., 50., 100.] {
                window.paint_quad(fill(
                    Bounds::new(
                        point(bounds.origin.x, y(level)),
                        size(bounds.size.width, px(1.)),
                    ),
                    rgb(grid),
                ));
            }
            let mut dashed = PathBuilder::stroke(px(1.)).dash_array(&[px(4.), px(3.)]);
            dashed.move_to(point(bounds.origin.x, y(MARK)));
            dashed.line_to(point(bounds.right(), y(MARK)));
            if let Ok(path) = dashed.build() {
                window.paint_path(path, rgb(mark));
            }
            for (values, color) in &series {
                let step = w / (values.len().max(2) - 1) as f32;
                let mut builder = PathBuilder::stroke(px(1.5));
                let mut pen = false;
                let mut drawn = false;
                for (index, value) in values.iter().enumerate() {
                    let Some(value) = value else {
                        pen = false;
                        continue;
                    };
                    let at = point(
                        bounds.origin.x + px(index as f32 * step),
                        y(f32::from(*value)),
                    );
                    if pen {
                        builder.line_to(at);
                        drawn = true;
                    } else {
                        builder.move_to(at);
                        pen = true;
                    }
                    // A reading with no neighbor has no line: a dot shows it.
                    let next = values.get(index + 1).copied().flatten();
                    let previous = index.checked_sub(1).and_then(|i| values[i]);
                    if next.is_none() && previous.is_none() {
                        window.paint_quad(
                            fill(
                                Bounds::new(at - point(px(1.5), px(1.5)), size(px(3.), px(3.))),
                                rgb(*color),
                            )
                            .corner_radii(px(1.5)),
                        );
                    }
                }
                if drawn && let Ok(path) = builder.build() {
                    window.paint_path(path, rgb(*color));
                }
            }
        },
    )
    .w_full()
    .h(px(height))
    .into_any_element()
}

pub(super) fn axis(look: &Look, range: MetricsRange) -> Div {
    div()
        .flex()
        .justify_between()
        .child(look.mono(axis_start(range)))
        .child(look.mono(fl!("devices-overview-axis-now")))
}

pub(super) fn lines(look: &Look, rows: &[&Row], range: MetricsRange) -> AnyElement {
    let theme = look.theme;
    let chart = |label: String, pick: fn(&Row) -> &Vec<Option<u8>>| {
        let series = rows
            .iter()
            .enumerate()
            .map(|(index, row)| (pick(row).clone(), line_color(theme, index)))
            .collect();
        look.panel()
            .flex_1()
            .min_w(px(220.))
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_size(look.small())
                    .text_color(rgb(theme.subtext()))
                    .child(label)
                    .child(look.mono(format!("{MARK:.0}% ┄"))),
            )
            .child(line_chart(theme, series, 120.))
            .child(axis(look, range))
    };
    let legend = rows.iter().enumerate().map(|(index, row)| {
        let warned = row
            .judgement
            .map(|judgement| judgement.verdict)
            .filter(|verdict| matches!(verdict, Verdict::Tight | Verdict::Upgrade));
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .w(px(10.))
                    .h(px(3.))
                    .rounded_full()
                    .bg(rgb(line_color(theme, index))),
            )
            .child(row.label.clone())
            .children(warned.map(|verdict| {
                div()
                    .text_color(rgb(verdict_color(look, verdict)))
                    .child(format!("● {}", verdict_label(verdict)))
            }))
    });
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .child(chart(fl!("usage-machines-cpu"), |row| &row.series.cpu))
                .child(chart(fl!("usage-machines-memory"), |row| {
                    &row.series.memory
                })),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_x_4()
                .gap_y_1()
                .text_size(look.small())
                .text_color(rgb(theme.subtext()))
                .children(legend),
        )
        .into_any_element()
}

fn strip(theme: &Theme, values: &[Option<u8>]) -> AnyElement {
    let cells: Vec<Option<u32>> = values
        .iter()
        .map(|value| {
            value.map(|value| {
                let strength = (25 + u32::from(value) * 3 / 4).clamp(25, 100);
                mix(theme.surface, level(theme, value), strength)
            })
        })
        .collect();
    let empty = theme.background;
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let width = f32::from(bounds.size.width) / cells.len().max(1) as f32;
            let gap = if width > 8. { 2. } else { 1. };
            for (index, cell) in cells.iter().enumerate() {
                window.paint_quad(
                    fill(
                        Bounds::new(
                            point(bounds.origin.x + px(index as f32 * width), bounds.origin.y),
                            size(px((width - gap).max(1.)), bounds.size.height),
                        ),
                        rgb(cell.unwrap_or(empty)),
                    )
                    .corner_radii(px(2.)),
                );
            }
        },
    )
    .flex_1()
    .h(px(11.))
    .into_any_element()
}

pub(super) fn heatmap(look: &Look, rows: &[&Row], range: MetricsRange) -> AnyElement {
    let theme = look.theme;
    let tag = |label: String| {
        div()
            .w(px(TAG_WIDTH))
            .flex_none()
            .text_size(px(look.ui.size - 3.))
            .text_color(rgb(theme.muted))
            .child(label)
    };
    let lines = rows.iter().map(|row| {
        div()
            .flex()
            .items_center()
            .gap_3()
            .py_1()
            .child(
                div()
                    .w(px(150.))
                    .flex_none()
                    .truncate()
                    .text_size(look.small())
                    .child(row.label.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .child(tag(fl!("usage-machines-cpu-short")))
                            .child(strip(theme, &row.series.cpu)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .child(tag(fl!("usage-machines-memory-short")))
                            .child(strip(theme, &row.series.memory)),
                    ),
            )
            .child(
                div()
                    .w(px(VERDICT_WIDTH))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(look.small())
                    .children(row.judgement.map(|judgement| {
                        div()
                            .flex_none()
                            .size(px(7.))
                            .rounded_full()
                            .bg(rgb(verdict_color(look, judgement.verdict)))
                    }))
                    .children(row.judgement.map(|judgement| {
                        div()
                            .truncate()
                            .text_color(rgb(theme.subtext()))
                            .child(reason_text(judgement.reason))
                    })),
            )
    });
    let key = |color: u32, label: String| {
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .size(px(9.))
                    .rounded(px(2.))
                    .border_1()
                    .border_color(rgb(theme.active))
                    .bg(rgb(color)),
            )
            .child(label)
    };
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            look.panel().px_3().py_2().children(lines).child(
                div()
                    .flex()
                    .gap_3()
                    .child(div().w(px(150.)).flex_none())
                    .child(div().flex_1().pl(px(TAG_WIDTH)).child(axis(look, range)))
                    .child(div().w(px(VERDICT_WIDTH)).flex_none()),
            ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_4()
                .text_size(tiny(look))
                .text_color(rgb(theme.subtext()))
                .child(key(level(theme, 0), fl!("usage-machines-legend-low")))
                .child(key(level(theme, TIGHT), fl!("usage-machines-legend-mid")))
                .child(key(level(theme, FULL), fl!("usage-machines-legend-high")))
                .child(key(theme.background, fl!("usage-machines-legend-none"))),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Fault, agents_caption};

    #[test]
    fn a_chart_whose_last_read_failed_says_so() {
        assert_eq!(agents_caption(None), "Agents");
        assert_eq!(agents_caption(Some(Fault::Failed)), "Agents · not updated");
    }
}
