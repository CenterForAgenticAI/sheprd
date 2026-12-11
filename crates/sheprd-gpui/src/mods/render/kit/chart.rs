//! Charts and diagrams.

use super::*;
use sheprd_mods::{Chart, ChartKind, Diagram, Point};

/// How tall column and line charts stand, without their labels.
const HEIGHT: f32 = 120.;
/// Labels under a line or columns; past this only the ends are named.
const MAX_LABELS: usize = 8;
/// The tallest a diagram stands; a taller one is shrunk to fit.
#[cfg(feature = "diagram")]
const DIAGRAM_HEIGHT: f32 = 420.;

impl Painter<'_> {
    pub(in crate::mods::render) fn chart(&self, chart: &Chart) -> AnyElement {
        let theme = self.theme;
        let peak = chart
            .points
            .iter()
            .map(|point| point.value)
            .fold(0., f64::max);
        // All zeros draw as empty bars, not as a division by zero.
        let peak = if peak > 0. { peak } else { 1. };
        let title = chart.label.clone().map(|label| {
            div()
                .text_size(px(self.text_size(Size::Small)))
                .text_color(rgb(theme.subtext()))
                .child(SharedString::from(label))
        });
        div()
            .debug_selector(|| "kit-chart".into())
            .flex()
            .flex_col()
            .w_full()
            .gap(px(8.))
            .children(title)
            .child(match chart.kind {
                ChartKind::Bar => self.bars(chart, peak),
                ChartKind::Column => self.columns(chart, peak),
                ChartKind::Line => self.trend(chart, peak),
            })
            .into_any_element()
    }

    fn bars(&self, chart: &Chart, peak: f64) -> Div {
        let theme = self.theme;
        let thick = px(if self.look == Look::Instrument {
            11.
        } else {
            6.
        });
        div()
            .flex()
            .flex_col()
            .gap(px(if self.look == Look::Instrument {
                3.
            } else {
                7.
            }))
            .children(chart.points.iter().map(|point| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .w(relative(0.3))
                            .flex_none()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(point.label.clone())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .h(thick)
                            .rounded(self.radius(3.))
                            .bg(wash(theme, 9))
                            .child(
                                div()
                                    .h_full()
                                    .w(relative((point.value / peak) as f32))
                                    .rounded(self.radius(3.))
                                    .bg(self.hue(chart, point)),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .min_w(px(self.size * 3.6))
                            .text_right()
                            .whitespace_nowrap()
                            .text_color(rgb(theme.subtext()))
                            .child(value(chart, point)),
                    )
            }))
    }

    fn columns(&self, chart: &Chart, peak: f64) -> Div {
        let theme = self.theme;
        let few = chart.points.len() <= MAX_LABELS;
        let bars = div()
            .flex()
            .items_end()
            .gap(px(if few { 10. } else { 2. }))
            .h(px(HEIGHT))
            .border_b_1()
            .border_color(line(theme))
            .children(chart.points.iter().map(|point| {
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .justify_end()
                    .items_center()
                    .when(few, |bar| {
                        bar.child(
                            div()
                                .text_size(px(self.text_size(Size::Small)))
                                .whitespace_nowrap()
                                .text_color(rgb(theme.subtext()))
                                .child(value(chart, point)),
                        )
                    })
                    .child(
                        div()
                            .w_full()
                            .max_w(px(56.))
                            // Leaves room for the value over the tallest.
                            .h(relative((point.value / peak) as f32 * 0.82))
                            .rounded_t(self.radius(3.))
                            .bg(self.hue(chart, point)),
                    )
            }));
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(bars)
            .child(self.names(chart, few))
    }

    fn trend(&self, chart: &Chart, peak: f64) -> Div {
        let theme = self.theme;
        let color = tone(theme, chart.tone);
        let shares: Vec<f32> = chart
            .points
            .iter()
            .map(|point| (point.value / peak) as f32)
            .collect();
        let plot = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let width = f32::from(bounds.size.width);
                let height = f32::from(bounds.size.height) - 6.;
                let slot = width / shares.len().max(1) as f32;
                let at = |index: usize, share: f32| {
                    point(
                        bounds.left() + px(slot * (index as f32 + 0.5)),
                        bounds.bottom() - px(3. + height * share),
                    )
                };
                let mut path = PathBuilder::stroke(px(2.));
                for (index, share) in shares.iter().enumerate() {
                    let at = at(index, *share);
                    if index == 0 {
                        path.move_to(at);
                    } else {
                        path.line_to(at);
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
                for (index, share) in shares.iter().enumerate() {
                    let center = at(index, *share);
                    let dot = Bounds::centered_at(center, size(px(5.), px(5.)));
                    window.paint_quad(fill(dot, color).corner_radii(px(2.5)));
                }
            },
        )
        .w_full()
        .h(px(HEIGHT));
        let highest = chart
            .points
            .iter()
            .max_by(|a, b| a.value.total_cmp(&b.value));
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(highest.map(|point| {
                div()
                    .text_size(px(self.text_size(Size::Small)))
                    .text_color(rgb(theme.subtext()))
                    .child(value(chart, point))
            }))
            .child(div().border_b_1().border_color(line(theme)).child(plot))
            .child(self.names(chart, chart.points.len() <= MAX_LABELS))
    }

    /// The points' labels under them, or only the first and last.
    fn names(&self, chart: &Chart, all: bool) -> Div {
        let name = |point: &Point| SharedString::from(point.label.clone());
        let row = div()
            .flex()
            .gap(px(10.))
            .text_size(px(self.text_size(Size::Small)))
            .text_color(rgb(self.theme.subtext()));
        if all {
            return row.children(chart.points.iter().map(|point| {
                div()
                    .flex_1()
                    .min_w_0()
                    .text_center()
                    .truncate()
                    .child(name(point))
            }));
        }
        row.justify_between()
            .children(chart.points.first().map(name))
            .children(chart.points.last().map(name))
    }

    fn hue(&self, chart: &Chart, point: &Point) -> Rgba {
        tone(self.theme, point.tone.unwrap_or(chart.tone))
    }

    pub(in crate::mods::render) fn diagram(
        &self,
        diagram: &Diagram,
        id: &str,
        cx: &mut Context<SheprdWindow>,
    ) -> AnyElement {
        #[cfg(feature = "diagram")]
        if let Some(chart) = self
            .view
            .mods
            .kit
            .chart(&diagram.language, &diagram.source)
            .filter(|chart| !chart.failed())
        {
            use crate::chat::view::diagram::picture;
            let mut palette = picture::Palette::of(self.theme, &self.view.config.ui);
            // Edge labels are backed by what the diagram sits on.
            if self.look != Look::Tiles {
                palette.canvas = self.theme.background;
            }
            return div()
                .debug_selector(|| "kit-diagram".into())
                .w_full()
                .child(picture::picture(chart, palette, DIAGRAM_HEIGHT))
                .into_any_element();
        }
        // What does not parse is still worth reading.
        let code = Code {
            text: diagram.source.clone(),
            language: Some(diagram.language.clone()),
        };
        self.code(&code, id, cx)
    }
}

/// A point's value as written, at most two decimals, with the chart's unit.
fn value(chart: &Chart, point: &Point) -> SharedString {
    let number = (point.value * 100.).round() / 100.;
    match chart.unit.as_deref() {
        None => number.to_string(),
        Some(unit) if unit.starts_with(char::is_alphabetic) => format!("{number} {unit}"),
        Some(unit) => format!("{number}{unit}"),
    }
    .into()
}
