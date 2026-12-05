//! The two cards as SVG, 1200 × 630, in the shared viewer's dark colors.
//! Every string from a transcript passes through [`escape`] and is wrapped
//! to its box before it gets here.

use super::{
    Data, HEIGHT, Item, Role, WIDTH,
    text::{Face, escape, plain, wrap},
};
use sheprd_chat_protocol::ToolStatus;
use std::fmt::Write;

const CANVAS: &str = "#101419";
const SURFACE: &str = "#171b22";
const ELEVATED: &str = "#232630";
const CODE: &str = "#141820";
const HAIRLINE: &str = "#262a33";
const INK: &str = "#dce2ec";
const SOFT: &str = "#b7c0d0";
const MUTED: &str = "#82889b";
const ACCENT: &str = "#9b7ee8";
const ACCENT_SOFT: &str = "#2b2840";
const GREEN: &str = "#8fd179";
const RED: &str = "#f08a8a";
const YELLOW: &str = "#f0c674";
const AGENT: &str = "#e8a46c";

fn open(out: &mut String) {
    let _ = write!(
        out,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" viewBox="0 0 {WIDTH} {HEIGHT}" font-family="sans-serif">
<defs>
<radialGradient id="glow" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#6859ac" stop-opacity="0.55"/><stop offset="1" stop-color="#6859ac" stop-opacity="0"/></radialGradient>
<linearGradient id="fade" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{CANVAS}" stop-opacity="1"/><stop offset="1" stop-color="{CANVAS}" stop-opacity="0"/></linearGradient>
</defs>
<rect width="{WIDTH}" height="{HEIGHT}" fill="{CANVAS}"/>
"##
    );
}

/// Sheprd's mark, eight spokes around `(x, y)`.
fn mark(out: &mut String, x: f32, y: f32, r: f32, color: &str, stroke: f32) {
    let d = r * std::f32::consts::FRAC_1_SQRT_2;
    let _ = write!(
        out,
        r#"<g stroke="{color}" stroke-width="{stroke}" stroke-linecap="round"><line x1="{x}" y1="{}" x2="{x}" y2="{}"/><line x1="{}" y1="{y}" x2="{}" y2="{y}"/><line x1="{}" y1="{}" x2="{}" y2="{}"/><line x1="{}" y1="{}" x2="{}" y2="{}"/></g>"#,
        y - r,
        y + r,
        x - r,
        x + r,
        x - d,
        y - d,
        x + d,
        y + d,
        x - d,
        y + d,
        x + d,
        y - d,
    );
}

fn brand(out: &mut String, x: f32, baseline: f32, size: f32) {
    mark(
        out,
        x + size * 0.36,
        baseline - size * 0.36,
        size * 0.36,
        ACCENT,
        size * 0.09,
    );
    let _ = write!(
        out,
        r#"<text x="{}" y="{baseline}" font-size="{size}" font-weight="700" fill="{INK}">sheprd</text>"#,
        x + size * 0.92
    );
}

fn text(out: &mut String, x: f32, y: f32, face: Face, color: &str, content: &str) {
    let family = if face.mono {
        r#" font-family="monospace""#
    } else {
        ""
    };
    let weight = if face.bold { 700 } else { 400 };
    let _ = write!(
        out,
        r#"<text x="{x}" y="{y}" font-size="{}" font-weight="{weight}" fill="{color}"{family}>{}</text>"#,
        face.size,
        escape(content)
    );
}

/// A rounded chip with `label`, its right edge at `right`.
fn chip(out: &mut String, right: f32, top: f32, label: &str, dot: Option<&str>) {
    let face = Face::bold(24.0);
    let inset = if dot.is_some() { 46.0 } else { 22.0 };
    let width = inset + face.width(label) + 22.0;
    let x = right - width;
    let (fill, color) = match dot {
        Some(_) => ("#1f2b20", GREEN),
        None => (ELEVATED, SOFT),
    };
    let _ = write!(
        out,
        r#"<rect x="{x}" y="{top}" width="{width}" height="52" rx="16" fill="{fill}"/>"#
    );
    if let Some(color) = dot {
        let _ = write!(
            out,
            r#"<circle cx="{}" cy="{}" r="7" fill="{color}"/>"#,
            x + 26.0,
            top + 26.0
        );
    }
    text(out, x + inset, top + 35.0, face, color, label);
}

fn status(data: &Data) -> (&'static str, &'static str) {
    if data.live {
        ("Live", GREEN)
    } else {
        ("Ended", MUTED)
    }
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The first shared prompt as a headline, with a strip of the session's
/// activity in order and its totals.
pub(super) fn activity(data: &Data) -> String {
    let mut out = String::new();
    open(&mut out);
    let _ = write!(
        out,
        r#"<circle cx="1080" cy="40" r="420" fill="url(#glow)"/>"#
    );
    brand(&mut out, 80.0, 130.0, 40.0);
    chip(&mut out, 1120.0, 92.0, &data.agent, None);

    let headline = data
        .prompt
        .clone()
        .unwrap_or_else(|| format!("A live session with {}", data.agent));
    // Two lines large, else three smaller, always clear of the bars.
    let (mut face, mut step) = (Face::bold(58.0), 68.0);
    let mut lines = wrap(&headline, face, 1020.0, 2);
    if lines.last().is_some_and(|line| line.ends_with('…')) {
        (face, step) = (Face::bold(46.0), 54.0);
        lines = wrap(&headline, face, 1020.0, 3);
    }
    let mut y = 262.0;
    for (index, line) in lines.iter().enumerate() {
        let line = if index == 0 && data.prompt.is_some() {
            format!("“{line}")
        } else {
            line.clone()
        };
        text(&mut out, 80.0, y, face, INK, &line);
        y += step;
    }
    let (state, color) = status(data);
    let _ = write!(
        out,
        r#"<circle cx="88" cy="{}" r="7" fill="{color}"/>"#,
        y - 8.0
    );
    let line = match &data.until {
        Some(until) if data.live => format!("{state} · link open until {until}"),
        _ => format!("{state} · shared with Sheprd"),
    };
    text(&mut out, 106.0, y, Face::sans(25.0), MUTED, &line);

    bars(&mut out, data);
    let mut legend = Vec::new();
    if data.edits > 0 {
        legend.push(count(data.edits, "edit", "edits"));
    }
    if data.commands > 0 {
        legend.push(count(data.commands, "command", "commands"));
    }
    legend.push(count(data.messages, "message", "messages"));
    if data.failed > 0 {
        legend.push(count(data.failed, "failed step", "failed steps"));
    }
    text(
        &mut out,
        80.0,
        586.0,
        Face::sans(24.0),
        SOFT,
        &legend.join("  ·  "),
    );
    out.push_str("</svg>");
    out
}

/// One bar per stretch of the shared entries, in order: taller for more
/// said, accent where files were edited or commands ran.
fn bars(out: &mut String, data: &Data) {
    const COUNT: usize = 40;
    const TOP: f32 = 440.0;
    const BOTTOM: f32 = 540.0;
    if data.items.is_empty() {
        let _ = write!(
            out,
            r#"<rect x="80" y="{}" width="1040" height="4" rx="2" fill="{ACCENT_SOFT}"/>"#,
            BOTTOM - 4.0
        );
        return;
    }
    let buckets = COUNT.min(data.items.len());
    let mut weights = vec![0.0f32; buckets];
    let mut kinds = vec![0u8; buckets];
    for (index, item) in data.items.iter().enumerate() {
        let bucket = index * buckets / data.items.len();
        weights[bucket] += match item.role {
            Role::User => 1.0,
            Role::Agent => 1.0 + (item.body.len() as f32 / 400.0).min(2.0),
            Role::Tool => 1.0,
        };
        kinds[bucket] = kinds[bucket].max(match item.role {
            _ if item.failed => 3,
            Role::Tool => 2,
            _ => 1,
        });
    }
    let most = weights.iter().copied().fold(1.0, f32::max);
    let gap = 6.0;
    // A short session keeps thin bars rather than a few wide blocks.
    let width = ((1040.0 - gap * (buckets as f32 - 1.0)) / buckets as f32).min(20.0);
    for (index, weight) in weights.iter().enumerate() {
        let height = 12.0 + (BOTTOM - TOP - 12.0) * weight / most;
        let fill = match kinds[index] {
            3 => RED,
            2 => ACCENT,
            _ => ACCENT_SOFT,
        };
        let _ = write!(
            out,
            r#"<rect x="{}" y="{}" width="{width}" height="{height}" rx="4" fill="{fill}"/>"#,
            80.0 + index as f32 * (width + gap),
            BOTTOM - height
        );
    }
}

/// The newest shared messages as the viewer draws them, beside the agent,
/// its state, and how much is shared.
pub(super) fn transcript(data: &Data) -> String {
    let mut out = String::new();
    open(&mut out);
    let _ = write!(
        out,
        r#"<rect x="820" y="0" width="380" height="{HEIGHT}" fill="{SURFACE}"/><rect x="820" y="0" width="1" height="{HEIGHT}" fill="{HAIRLINE}"/>"#
    );
    messages(&mut out, data);
    brand(&mut out, 868.0, 104.0, 36.0);
    let (state, color) = status(data);
    let mut rows = vec![
        ("AGENT", data.agent.clone(), INK),
        ("STATUS", state.to_owned(), color),
        ("SHARED", count(data.messages, "message", "messages"), INK),
    ];
    if let Some(until) = data.until.as_ref().filter(|_| data.live) {
        rows.push(("OPEN UNTIL", until.clone(), INK));
    }
    let step = if rows.len() > 3 { 88.0 } else { 104.0 };
    let mut y = 186.0;
    for (label, value, tint) in rows {
        text(&mut out, 868.0, y, Face::sans(18.0), MUTED, label);
        let face = if label == "OPEN UNTIL" {
            Face::bold(24.0)
        } else {
            Face::bold(30.0)
        };
        let value = wrap(&value, face, 290.0, 1).concat();
        text(&mut out, 868.0, y + 38.0, face, tint, &value);
        y += step;
    }
    for (index, line) in [
        "View only · end-to-end",
        "encrypted. Open the link",
        "to follow along.",
    ]
    .iter()
    .enumerate()
    {
        text(
            &mut out,
            868.0,
            546.0 + index as f32 * 26.0,
            Face::sans(18.0),
            MUTED,
            line,
        );
    }
    out.push_str("</svg>");
    out
}

/// The newest items that fit, laid out upward from the bottom so the
/// latest is always shown, with older ones fading out at the top.
fn messages(out: &mut String, data: &Data) {
    const LEFT: f32 = 64.0;
    const BODY: f32 = 640.0;
    if data.items.is_empty() {
        text(out, LEFT, 300.0, Face::bold(34.0), INK, "Shared from now");
        text(
            out,
            LEFT,
            346.0,
            Face::sans(25.0),
            MUTED,
            &format!("New messages from {} will appear here live.", data.agent),
        );
        return;
    }
    let mut blocks = Vec::new();
    let mut bottom = 600.0;
    for item in data.items.iter().rev() {
        let block = layout(item, &data.agent, BODY);
        if bottom - block.height < -40.0 {
            break;
        }
        bottom -= block.height + 26.0;
        blocks.push((bottom + 26.0, block));
        if bottom < 0.0 {
            break;
        }
    }
    for (top, block) in blocks.iter().rev() {
        let top = *top;
        let (glyph, fill, color) = match block.role {
            Role::User => ("O", ELEVATED, SOFT),
            Role::Agent => ("", "#2a2016", AGENT),
            Role::Tool => ("›", "#2a2016", AGENT),
        };
        let _ = write!(
            out,
            r#"<circle cx="{}" cy="{}" r="17" fill="{fill}"/>"#,
            LEFT + 17.0,
            top + 17.0
        );
        if glyph.is_empty() {
            mark(out, LEFT + 17.0, top + 17.0, 8.0, color, 2.2);
        } else {
            text(out, LEFT + 11.0, top + 24.0, Face::bold(19.0), color, glyph);
        }
        let x = LEFT + 52.0;
        match block.role {
            Role::Tool => {
                let _ = write!(
                    out,
                    r#"<rect x="{x}" y="{top}" width="{BODY}" height="{}" rx="14" fill="{CODE}" stroke="{HAIRLINE}"/>"#,
                    block.height
                );
                let mut y = top + 34.0;
                for (index, line) in block.lines.iter().enumerate() {
                    let color = if index == 0 { MUTED } else { SOFT };
                    text(out, x + 18.0, y, Face::mono(20.0), color, line);
                    y += 30.0;
                }
                // Only finished work is marked done.
                let (mark, color) = match block.status {
                    ToolStatus::Completed => ("✓", GREEN),
                    ToolStatus::Failed => ("✕", RED),
                    ToolStatus::InProgress => ("…", YELLOW),
                    ToolStatus::Pending => ("·", MUTED),
                };
                text(
                    out,
                    x + BODY - 34.0,
                    top + 34.0,
                    Face::bold(20.0),
                    color,
                    mark,
                );
            }
            Role::User | Role::Agent => {
                text(out, x, top + 22.0, Face::bold(22.0), INK, &block.name);
                let mut y = top + 60.0;
                for line in &block.lines {
                    text(out, x, y, Face::sans(25.0), SOFT, line);
                    y += 36.0;
                }
            }
        }
    }
    let _ = write!(
        out,
        r#"<rect x="0" y="0" width="820" height="150" fill="url(#fade)"/>"#
    );
}

struct Block {
    role: Role,
    name: String,
    lines: Vec<String>,
    status: ToolStatus,
    height: f32,
}

fn layout(item: &Item, agent: &str, width: f32) -> Block {
    match item.role {
        Role::Tool => {
            let face = Face::mono(20.0);
            let mut lines = wrap(&item.title, face, width - 80.0, 1);
            lines.extend(wrap(&plain(&item.body), face, width - 36.0, 1));
            Block {
                role: Role::Tool,
                name: String::new(),
                height: 20.0 + 30.0 * lines.len() as f32,
                lines,
                status: item.status,
            }
        }
        Role::User | Role::Agent => {
            let lines = wrap(&item.body, Face::sans(25.0), width, 4);
            Block {
                role: item.role,
                name: if item.role == Role::User {
                    "Owner".to_owned()
                } else {
                    agent.to_owned()
                },
                height: 36.0 + 36.0 * lines.len() as f32,
                lines,
                status: ToolStatus::Completed,
            }
        }
    }
}
