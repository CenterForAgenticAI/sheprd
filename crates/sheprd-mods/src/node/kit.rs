//! The larger elements a view composes: framed cards, tables, charts,
//! diagrams, code, and controls that carry a value. A control with a value
//! names itself with `id` and sends `update` the message
//! `{ id = id, value = value }`, so one branch can handle them all.

use super::{Align, IconSource, Node, Tone};
use crate::{Data, names::named};

named! {
    /// How a card and everything in it is drawn.
    pub enum Look {
        /// No frame: hairlines and type, as part of the reply around it.
        Quiet = "quiet",
        /// One bordered card with a title bar and a footer.
        Card = "card",
        /// Filled tiles, with large numbers.
        Tiles = "tiles",
        /// A dense square grid in the terminal font.
        Instrument = "instrument",
    }
}

named! {
    pub enum ChartKind {
        /// Horizontal bars, a label and a value on each.
        Bar = "bar",
        /// Vertical bars over their labels.
        Column = "column",
        /// A line through the points in order.
        Line = "line",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub title: Option<String>,
    pub icon: Option<IconSource>,
    /// `None` takes the app's default look.
    pub look: Option<Look>,
    pub children: Vec<Node>,
    /// Drawn apart, at the foot: where a view's actions go.
    pub footer: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub columns: Vec<Column>,
    pub rows: Vec<TableRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub title: String,
    pub align: Align,
    /// Its share of the width beside the other columns.
    pub width: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableRow {
    /// One for each column.
    pub cells: Vec<Node>,
    /// Sent to `update` when the row is clicked.
    pub msg: Option<Data>,
    /// Whether the row is picked; `None` draws no check box.
    pub selected: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub kind: ChartKind,
    pub label: Option<String>,
    pub points: Vec<Point>,
    /// Written after each value, such as `min`.
    pub unit: Option<String>,
    pub tone: Tone,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub label: String,
    /// Zero or more.
    pub value: f64,
    /// In place of the chart's own, to set one point apart.
    pub tone: Option<Tone>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub text: String,
    pub language: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagram {
    pub source: String,
    /// `mermaid` or `dot`.
    pub language: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub id: String,
    pub label: Option<String>,
    /// What the field shows; without one it keeps what is typed.
    pub value: Option<String>,
    pub placeholder: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metric {
    pub value: String,
    pub label: String,
    pub tone: Tone,
}

/// One of a few options: a `select` or `tabs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: Option<String>,
    /// One of `options`.
    pub value: String,
    pub options: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Slider {
    pub id: String,
    pub label: Option<String>,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

/// The message a control with a value sends `update`.
pub fn changed(id: &str, value: Data) -> Data {
    Data::Map(
        [
            ("id".to_owned(), Data::from(id)),
            ("value".to_owned(), value),
        ]
        .into(),
    )
}

impl Node {
    /// A message each control under this node can send, for trying a view
    /// out before anyone clicks it.
    pub(crate) fn messages(&self) -> Vec<Data> {
        let mut found = Vec::new();
        self.gather(&mut found);
        found
    }

    fn gather(&self, found: &mut Vec<Data>) {
        use super::Action;
        match self {
            Self::Button(button) if !button.disabled => {
                if let Action::Message(msg) = &button.action {
                    found.push(msg.clone());
                }
            }
            Self::Row(container) | Self::Column(container) => {
                if let Some(Action::Message(msg)) = &container.action {
                    found.push(msg.clone());
                }
            }
            Self::Toggle(toggle) => found.push(toggle.msg.clone()),
            Self::Table(table) => {
                found.extend(table.rows.iter().filter_map(|row| row.msg.clone()));
            }
            Self::Input(input) => found.push(changed(&input.id, Data::from("text"))),
            Self::Select(choice) | Self::Tabs(choice) => found.extend(
                choice
                    .options
                    .iter()
                    .map(|option| changed(&choice.id, Data::from(option.as_str()))),
            ),
            Self::Slider(slider) => {
                found.push(changed(&slider.id, Data::Number(slider.max)));
            }
            _ => {}
        }
        for child in self.children() {
            child.gather(found);
        }
    }
}
