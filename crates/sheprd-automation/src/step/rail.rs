//! Parsing and token expansion for `rail_panel` and `rail_remove` automation
//! steps, converting bounded Luau tables directly into `sheprd_chat_protocol::RailPanel`.

use crate::{
    Problem,
    args::{Site, Text},
    step::{Call, Step, options},
};
use mlua::{Table, Value};
use serde_json::{Map, Number, Value as JsonValue};
use sheprd_chat_protocol::{
    RailAction, RailBadge, RailButton, RailCell, RailCheckItem, RailComponent, RailKvRow,
    RailListItem, RailLogLine, RailMetric, RailPanel, RailProgress, RailSegment, RailStat,
    RailWhen,
};

/// Maximum nesting depth accepted when converting a Luau table into JSON.
const MAX_DEPTH: usize = 8;
/// Maximum total JSON nodes converted for one `rail_panel` call.
const MAX_NODES: usize = 1024;

/// Parses `rail_panel { id = ..., title = ..., cwd?, below_header?, body = { ... }, ... }`.
pub(super) fn read_rail_panel(site: Site, table: &Table) -> mlua::Result<Step> {
    let cwd = site.optional_text(table, Text::body("cwd", 4_096))?;
    let mut map = Map::new();
    let mut nodes = 0usize;
    for pair in table.pairs::<Value, Value>() {
        let (key, value) = pair?;
        let Value::String(name) = key else {
            return Err(site.refuse(Problem::Type {
                field: "panel",
                expected: "a table with string keys",
            }));
        };
        let key = name.to_str()?.to_owned();
        if matches!(key.as_str(), "cwd" | "check" | "timeout") {
            continue;
        }
        let json_val = lua_to_json(site, value, 0, &mut nodes)?;
        map.insert(key, json_val);
    }
    let panel = checked(site, JsonValue::Object(map))?;
    Ok(Step::RailPanel {
        cwd,
        panel: Box::new(panel),
    })
}

/// The valid panel a script returned as `table`.
pub(crate) fn panel(site: Site, table: &Table) -> mlua::Result<RailPanel> {
    checked(site, table_to_json(site, table, 0, &mut 0)?)
}

fn checked(site: Site, json: JsonValue) -> mlua::Result<RailPanel> {
    let panel: RailPanel = serde_json::from_value(json)
        .map_err(|error| site.refuse(Problem::RailPanel(error.to_string())))?;
    panel
        .validate()
        .map_err(|error| site.refuse(Problem::RailPanel(error.to_string())))?;
    Ok(panel)
}

/// Parses either `rail_remove("id", { cwd?, check?, timeout? })` or
/// `rail_remove { id = "id", cwd?, check?, timeout? }`.
pub(super) fn read_rail_remove(site: Site, first: Value, second: Value) -> mlua::Result<Call> {
    match first {
        Value::Table(table) => {
            if !matches!(second, Value::Nil) {
                return Err(site.refuse(Problem::Type {
                    field: "options",
                    expected: "no second argument when passing a table",
                }));
            }
            site.only(&table, &["id", "cwd", "check", "timeout"])?;
            let id = site.required_text(&table, Text::name("id"))?;
            if !sheprd_chat_protocol::rail::valid_id(&id) {
                return Err(site.refuse(Problem::Shape {
                    field: "id",
                    rule: "1..=64 ASCII letters, digits, `-`, or `_`",
                }));
            }
            let cwd = site.optional_text(&table, Text::body("cwd", 4_096))?;
            let (check, timeout) = options(site, &table)?;
            Ok(Call {
                step: Step::RailRemove { id, cwd },
                check,
                timeout,
            })
        }
        other => {
            let id = site.text(other, Text::name("id"))?;
            if !sheprd_chat_protocol::rail::valid_id(&id) {
                return Err(site.refuse(Problem::Shape {
                    field: "id",
                    rule: "1..=64 ASCII letters, digits, `-`, or `_`",
                }));
            }
            let (cwd, check, timeout) = match second {
                Value::Nil => (None, true, None),
                Value::Table(table) => {
                    site.only(&table, &["cwd", "check", "timeout"])?;
                    let cwd = site.optional_text(&table, Text::body("cwd", 4_096))?;
                    let (check, timeout) = options(site, &table)?;
                    (cwd, check, timeout)
                }
                _ => {
                    return Err(site.refuse(Problem::Type {
                        field: "options",
                        expected: "a table such as { cwd = fire.space.path, check = false }",
                    }));
                }
            };
            Ok(Call {
                step: Step::RailRemove { id, cwd },
                check,
                timeout,
            })
        }
    }
}

fn lua_to_json(
    site: Site,
    value: Value,
    depth: usize,
    nodes: &mut usize,
) -> mlua::Result<JsonValue> {
    if depth > MAX_DEPTH {
        return Err(site.refuse(Problem::RailPanel(
            "panel nesting exceeds maximum depth".to_owned(),
        )));
    }
    *nodes += 1;
    if *nodes > MAX_NODES {
        return Err(site.refuse(Problem::RailPanel(
            "panel contains too many nested fields or items".to_owned(),
        )));
    }
    match value {
        Value::Nil => Ok(JsonValue::Null),
        Value::Boolean(b) => Ok(JsonValue::Bool(b)),
        Value::Integer(n) => Ok(JsonValue::Number(Number::from(n))),
        Value::Number(n) => {
            if !n.is_finite() {
                return Err(site.refuse(Problem::RailPanel(
                    "numbers in a rail panel must be finite".to_owned(),
                )));
            }
            if n.fract() == 0.0 && n >= i64::MIN as f64 && n <= i64::MAX as f64 {
                Ok(JsonValue::Number(Number::from(n as i64)))
            } else {
                Number::from_f64(n)
                    .map(JsonValue::Number)
                    .ok_or_else(|| site.refuse(Problem::RailPanel("invalid number".to_owned())))
            }
        }
        Value::String(s) => {
            let text = s.to_str()?.to_owned();
            if text.chars().any(is_invisible_format) {
                return Err(site.refuse(Problem::Format("panel")));
            }
            Ok(JsonValue::String(text))
        }
        Value::Table(table) => table_to_json(site, &table, depth + 1, nodes),
        other => Err(site.refuse(Problem::RailPanel(format!(
            "unsupported value type `{}` in rail panel",
            other.type_name()
        )))),
    }
}

fn table_to_json(
    site: Site,
    table: &Table,
    depth: usize,
    nodes: &mut usize,
) -> mlua::Result<JsonValue> {
    let mut string_entries = Vec::new();
    let mut int_entries: Vec<(i64, Value)> = Vec::new();
    for pair in table.pairs::<Value, Value>() {
        let (key, val) = pair?;
        match key {
            Value::String(s) => string_entries.push((s.to_str()?.to_owned(), val)),
            Value::Integer(i) if i >= 1 => int_entries.push((i, val)),
            Value::Number(n) if n.fract() == 0.0 && n >= 1.0 && n <= i64::MAX as f64 => {
                int_entries.push((n as i64, val));
            }
            _ => {
                return Err(site.refuse(Problem::RailPanel(
                    "table keys must be strings or 1-based list indices".to_owned(),
                )));
            }
        }
    }
    if !string_entries.is_empty() && !int_entries.is_empty() {
        return Err(site.refuse(Problem::RailPanel(
            "cannot mix list items and named fields in the same table".to_owned(),
        )));
    }
    if string_entries.is_empty() {
        int_entries.sort_by_key(|(idx, _)| *idx);
        let mut array = Vec::with_capacity(int_entries.len());
        for (expected, (actual, val)) in int_entries.into_iter().enumerate() {
            if actual != (expected as i64) + 1 {
                return Err(site.refuse(Problem::RailPanel(
                    "list tables must use sequential 1-based indices".to_owned(),
                )));
            }
            array.push(lua_to_json(site, val, depth, nodes)?);
        }
        return Ok(JsonValue::Array(array));
    }
    let mut map = Map::with_capacity(string_entries.len());
    for (k, val) in string_entries {
        map.insert(k, lua_to_json(site, val, depth, nodes)?);
    }
    Ok(JsonValue::Object(map))
}

fn is_invisible_format(c: char) -> bool {
    use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};
    c.general_category() == GeneralCategory::Format
}

/// Expands automation tokens (`{date}`, `{space_branch}`, `{log_tail:1}`, etc.)
/// across every display text field of `panel`.
pub(crate) fn expand_panel(panel: &RailPanel, fill: &dyn Fn(&str) -> String) -> RailPanel {
    let opt = |s: &Option<String>| s.as_deref().map(fill);
    RailPanel {
        id: panel.id.clone(),
        title: fill(&panel.title),
        icon: panel.icon.clone(),
        badge: panel.badge.as_ref().map(|b| expand_badge(b, fill)),
        pinned: panel.pinned,
        below_header: panel
            .below_header
            .as_ref()
            .map(|p| expand_progress(p, fill)),
        body: panel
            .body
            .iter()
            .map(|comp| expand_component(comp, fill, &opt))
            .collect(),
    }
}

fn expand_badge(badge: &RailBadge, fill: &dyn Fn(&str) -> String) -> RailBadge {
    RailBadge {
        text: fill(&badge.text),
        tone: badge.tone,
    }
}

fn expand_progress(progress: &RailProgress, fill: &dyn Fn(&str) -> String) -> RailProgress {
    RailProgress {
        id: progress.id.clone(),
        label: progress.label.as_deref().map(fill),
        value: progress.value,
        max: progress.max,
        caption: progress.caption.as_deref().map(fill),
        tone: progress.tone,
        segments: progress
            .segments
            .iter()
            .map(|seg| RailSegment {
                label: fill(&seg.label),
                value: seg.value,
                tone: seg.tone,
            })
            .collect(),
        indeterminate: progress.indeterminate,
    }
}

fn expand_action(action: &RailAction, fill: &dyn Fn(&str) -> String) -> RailAction {
    match action {
        RailAction::Draft { prompt } => RailAction::Draft {
            prompt: fill(prompt),
        },
        RailAction::Send { prompt } => RailAction::Send {
            prompt: fill(prompt),
        },
        RailAction::OpenUrl { url } => RailAction::OpenUrl { url: fill(url) },
        RailAction::Copy { text } => RailAction::Copy { text: fill(text) },
        RailAction::MergePullRequest { url } => RailAction::MergePullRequest { url: fill(url) },
    }
}

fn expand_when(when: &RailWhen, fill: &dyn Fn(&str) -> String) -> RailWhen {
    match when {
        RailWhen::PrReady { url } => RailWhen::PrReady { url: fill(url) },
        RailWhen::PrConflicts { url } => RailWhen::PrConflicts { url: fill(url) },
        RailWhen::ChecksFailed { url } => RailWhen::ChecksFailed { url: fill(url) },
        RailWhen::GreptileBelow { url, score } => RailWhen::GreptileBelow {
            url: fill(url),
            score: *score,
        },
    }
}

fn expand_check_item(item: &RailCheckItem, fill: &dyn Fn(&str) -> String) -> RailCheckItem {
    RailCheckItem {
        id: item.id.clone(),
        label: fill(&item.label),
        detail: item.detail.as_deref().map(fill),
        checked: item.checked,
        interactive: item.interactive,
        badge: item.badge.as_ref().map(|b| expand_badge(b, fill)),
    }
}

fn expand_metric(metric: &RailMetric, fill: &dyn Fn(&str) -> String) -> RailMetric {
    RailMetric {
        label: fill(&metric.label),
        value: fill(&metric.value),
        delta: metric.delta.as_deref().map(fill),
        tone: metric.tone,
    }
}

fn expand_component(
    component: &RailComponent,
    fill: &dyn Fn(&str) -> String,
    opt: &dyn Fn(&Option<String>) -> Option<String>,
) -> RailComponent {
    match component {
        RailComponent::Text {
            text,
            tone,
            bold,
            mono,
        } => RailComponent::Text {
            text: fill(text),
            tone: *tone,
            bold: *bold,
            mono: *mono,
        },
        RailComponent::Progress(p) => RailComponent::Progress(expand_progress(p, fill)),
        RailComponent::Score {
            id,
            label,
            value,
            max,
            tone,
            hint,
        } => RailComponent::Score {
            id: id.clone(),
            label: opt(label),
            value: *value,
            max: *max,
            tone: *tone,
            hint: opt(hint),
        },
        RailComponent::StatStrip { items } => RailComponent::StatStrip {
            items: items
                .iter()
                .map(|stat| RailStat {
                    icon: stat.icon.clone(),
                    label: fill(&stat.label),
                    tone: stat.tone,
                })
                .collect(),
        },
        RailComponent::Checklist { id, items } => RailComponent::Checklist {
            id: id.clone(),
            items: items.iter().map(|i| expand_check_item(i, fill)).collect(),
        },
        RailComponent::List { id, items } => RailComponent::List {
            id: id.clone(),
            items: items
                .iter()
                .map(|item| RailListItem {
                    title: fill(&item.title),
                    subtitle: opt(&item.subtitle),
                    dot: item.dot,
                    value: opt(&item.value),
                    spark: item.spark,
                    badge: item.badge.as_ref().map(|b| expand_badge(b, fill)),
                    action: item.action.as_ref().map(|a| expand_action(a, fill)),
                    mono: item.mono,
                })
                .collect(),
        },
        RailComponent::Grid { cols, items } => RailComponent::Grid {
            cols: *cols,
            items: items.iter().map(|m| expand_metric(m, fill)).collect(),
        },
        RailComponent::Metric(m) => RailComponent::Metric(expand_metric(m, fill)),
        RailComponent::Kv { rows } => RailComponent::Kv {
            rows: rows
                .iter()
                .map(|row| RailKvRow {
                    key: fill(&row.key),
                    value: fill(&row.value),
                    mono: row.mono,
                    copy: row.copy,
                    url: opt(&row.url),
                    badge: row.badge.as_ref().map(|b| expand_badge(b, fill)),
                })
                .collect(),
        },
        RailComponent::Callout { tone, title, text } => RailComponent::Callout {
            tone: *tone,
            title: opt(title),
            text: fill(text),
        },
        RailComponent::Group {
            id,
            title,
            badge,
            open,
            items,
        } => RailComponent::Group {
            id: id.clone(),
            title: fill(title),
            badge: badge.as_ref().map(|b| expand_badge(b, fill)),
            open: *open,
            items: items.iter().map(|i| expand_check_item(i, fill)).collect(),
        },
        RailComponent::Choice { id, options, value } => RailComponent::Choice {
            id: id.clone(),
            options: options.iter().map(|o| fill(o)).collect(),
            value: opt(value),
        },
        RailComponent::Toggle { id, label, value } => RailComponent::Toggle {
            id: id.clone(),
            label: fill(label),
            value: *value,
        },
        RailComponent::Actions { buttons } => RailComponent::Actions {
            buttons: buttons
                .iter()
                .map(|btn| RailButton {
                    label: fill(&btn.label),
                    tone: btn.tone,
                    action: expand_action(&btn.action, fill),
                    when: btn
                        .when
                        .iter()
                        .map(|when| expand_when(when, fill))
                        .collect(),
                })
                .collect(),
        },
        RailComponent::Table { columns, rows } => RailComponent::Table {
            columns: columns.iter().map(|c| fill(c)).collect(),
            rows: rows
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|cell| match cell {
                            RailCell::Text(t) => RailCell::Text(fill(t)),
                            RailCell::Badge(b) => RailCell::Badge(expand_badge(b, fill)),
                        })
                        .collect()
                })
                .collect(),
        },
        RailComponent::Log { lines } => RailComponent::Log {
            lines: lines
                .iter()
                .map(|line| RailLogLine {
                    text: fill(&line.text),
                    tone: line.tone,
                })
                .collect(),
        },
        RailComponent::Divider => RailComponent::Divider,
    }
}
