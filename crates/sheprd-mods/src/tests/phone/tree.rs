//! The desktop's tree as the phones' kit writes it, with the defaults each
//! leaves to its app filled in, so the two can be told apart by what they
//! draw. Every field is named, so a new one cannot be left out unseen.

use super::{json as read, plain};
use crate::{
    Action, Badge, Button, Card, Chart, Choice, Code, Column, Container, Diagram, Icon, IconSource,
    Input, Link, List, Look, Meter, Metric, Node, Point, Progress, Slider, Table, TableRow, Text,
    Toggle, Tooltip,
};
use mlua::Value;
use serde_json::{Value as Json, json};

pub(super) fn drawn(node: &Node) -> Json {
    let (kind, props) = match node {
        Node::Badge(Badge { text, tone }) => {
            ("badge", json!({ "text": text, "tone": tone.name() }))
        }
        Node::Button(Button {
            label,
            icon,
            tone,
            action,
            disabled,
            filled,
            id,
            aria_label,
        }) => (
            "button",
            acting(
                Some(action),
                json!({
                    "label": label, "icon": icon.as_ref().map(name), "tone": tone.name(),
                    "disabled": disabled, "filled": filled, "id": id, "spoken": aria_label,
                }),
            ),
        ),
        Node::Card(Card {
            title,
            icon,
            look,
            children,
            footer,
        }) => (
            "card",
            json!({
                "title": title, "icon": icon.as_ref().map(name),
                "look": look.unwrap_or(Look::Card).name(),
                "children": all(children), "footer": all(footer),
            }),
        ),
        Node::Chart(Chart {
            kind,
            label,
            points,
            unit,
            tone,
        }) => {
            let points = points.iter().map(|point| {
                let Point {
                    label,
                    value,
                    tone: own,
                } = point;
                json!({ "label": label, "value": number(*value), "tone": own.unwrap_or(*tone).name() })
            });
            (
                "chart",
                json!({
                    "kind": kind.name(), "label": label, "unit": unit, "tone": tone.name(),
                    "points": points.collect::<Vec<_>>(),
                }),
            )
        }
        Node::Code(Code { text, language }) => {
            ("code", json!({ "text": text, "language": language }))
        }
        Node::Column(column) => ("column", container(column)),
        Node::Diagram(Diagram { source, language }) => {
            ("diagram", json!({ "source": source, "language": language }))
        }
        Node::Divider => ("divider", json!({})),
        Node::Icon(Icon { source, tone }) => {
            ("icon", json!({ "name": name(source), "tone": tone.name() }))
        }
        Node::Input(Input {
            id,
            label,
            value,
            placeholder,
        }) => (
            "input",
            json!({ "id": id, "label": label, "value": value, "placeholder": placeholder }),
        ),
        Node::Link(Link { label, url, id }) => {
            ("link", json!({ "label": label, "url": url, "id": id }))
        }
        Node::List(List { items }) => ("list", json!({ "children": all(items) })),
        Node::Meter(Meter { value, label, tone }) => (
            "meter",
            json!({ "value": number(*value), "label": label, "tone": tone.name() }),
        ),
        Node::Metric(Metric { value, label, tone }) => (
            "metric",
            json!({ "value": value, "label": label, "tone": tone.name() }),
        ),
        Node::Progress(Progress { value, tone }) => (
            "progress",
            json!({ "value": value.map(number), "tone": tone.name() }),
        ),
        Node::Row(row) => ("row", container(row)),
        Node::Select(select) => ("select", choice(select)),
        Node::Slider(Slider {
            id,
            label,
            value,
            min,
            max,
            step,
        }) => (
            "slider",
            json!({
                "id": id, "label": label, "value": number(*value),
                "min": number(*min), "max": number(*max), "step": number(*step),
            }),
        ),
        Node::Spacer => ("spacer", json!({})),
        Node::Table(Table { columns, rows }) => {
            let columns = columns.iter().map(|column| {
                let Column {
                    title,
                    align,
                    width,
                } = column;
                json!({ "title": title, "align": align.name(), "width": number(*width) })
            });
            let rows = rows.iter().map(|row| {
                let TableRow {
                    cells,
                    msg,
                    selected,
                } = row;
                present(json!({
                    "cells": all(cells), "msg": msg.as_ref().map(plain), "selected": selected,
                }))
            });
            (
                "table",
                json!({ "columns": columns.collect::<Vec<_>>(), "rows": rows.collect::<Vec<_>>() }),
            )
        }
        Node::Tabs(tabs) => ("tabs", choice(tabs)),
        Node::Text(Text {
            text,
            tone,
            size,
            weight,
            truncate,
            strike,
        }) => (
            "text",
            json!({
                "text": text, "tone": tone.name(), "size": size.name(),
                "weight": weight.name(), "truncate": truncate, "strike": strike,
            }),
        ),
        Node::Toggle(Toggle { label, on, msg, id }) => (
            "toggle",
            json!({ "label": label, "on": on, "msg": plain(msg), "id": id }),
        ),
        Node::Tooltip(Tooltip { text, child }) => (
            "tooltip",
            json!({ "text": text, "children": [drawn(child)] }),
        ),
    };
    let mut props = present(props);
    props["type"] = json!(kind);
    props
}

fn all(nodes: &[Node]) -> Json {
    nodes.iter().map(drawn).collect()
}

fn container(container: &Container) -> Json {
    let Container {
        gap,
        align,
        id,
        action,
        expanded,
        aria_label,
        children,
    } = container;
    acting(
        action.as_ref(),
        json!({
            "gap": gap.name(), "align": align.name(), "id": id, "expanded": expanded,
            "label": aria_label, "children": all(children),
        }),
    )
}

fn choice(choice: &Choice) -> Json {
    let Choice {
        id,
        label,
        value,
        options,
    } = choice;
    json!({ "id": id, "label": label, "value": value, "options": options })
}

/// `props` with what a tap does.
fn acting(action: Option<&Action>, mut props: Json) -> Json {
    match action {
        None => {}
        Some(Action::Message(msg)) => props["msg"] = plain(msg),
        Some(Action::OpenUrl(url)) => props["url"] = json!(url),
        Some(Action::Shell(line)) => props["shell"] = json!(line),
        Some(other) => panic!("no component has {other:?}"),
    }
    props
}

fn name(icon: &IconSource) -> &str {
    match icon {
        IconSource::App(name) => name,
        IconSource::File(file) => panic!("no component has the file {file}"),
    }
}

/// As the kit's own numbers are read.
fn number(value: f64) -> Json {
    read(&Value::Number(value))
}

/// `props` without what is not set, as Luau has no null.
fn present(mut props: Json) -> Json {
    if let Some(fields) = props.as_object_mut() {
        fields.retain(|_, value| !value.is_null());
    }
    props
}
