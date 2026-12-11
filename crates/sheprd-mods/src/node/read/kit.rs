//! Reads the larger elements (`node::kit`).

use super::*;

const MAX_COLUMNS: usize = 8;
const MAX_ROWS: usize = 64;
const MAX_POINTS: usize = 48;
const MAX_OPTIONS: usize = 12;
const MAX_CODE: usize = 8 * 1024;
const MAX_DIAGRAM: usize = 16 * 1024;
const MAX_INPUT: usize = 2 * 1024;
const LANGUAGES: &[&str] = &["mermaid", "dot"];

impl Reader {
    pub(super) fn card(&mut self, props: &mut Props, depth: usize) -> Found<Card> {
        let icon = match props.text("icon", MAX_LABEL)? {
            None => None,
            Some(name) => {
                crate::manifest::identifier(&name)
                    .map_err(|problem| (props.at("icon"), problem))?;
                Some(IconSource::App(name))
            }
        };
        let footer = props.list("footer", MAX_ROWS)?;
        Ok(Card {
            title: props.text("title", MAX_LABEL)?,
            icon,
            look: props.named("look", Look::parse, Look::NAMES)?,
            children: self.children(props, depth)?,
            footer: self.nodes(&footer, &props.at("footer"), depth)?,
        })
    }

    pub(super) fn table(&mut self, props: &mut Props, depth: usize) -> Found<Table> {
        let at = props.at("columns");
        let columns = props
            .list("columns", MAX_COLUMNS)?
            .iter()
            .enumerate()
            .map(|(index, value)| column(value, &format!("{at}[{}]", index + 1)))
            .collect::<Found<Vec<_>>>()?;
        if columns.is_empty() {
            return Err((at, Problem::Missing));
        }
        let at = props.at("rows");
        let rows = props
            .list("rows", MAX_ROWS)?
            .iter()
            .enumerate()
            .map(|(index, value)| {
                let at = format!("{at}[{}]", index + 1);
                let mut row = item(value, &at, "a list of cells")?;
                let cells = std::mem::take(&mut row.children);
                if cells.len() != columns.len() {
                    return Err((
                        at,
                        Problem::Expected {
                            expected: "as many cells as there are columns",
                        },
                    ));
                }
                let read = TableRow {
                    cells: self.nodes(&cells, &at, depth)?,
                    msg: row.data("msg")?,
                    selected: row.bool("selected")?,
                };
                row.finish()?;
                Ok(read)
            })
            .collect::<Found<_>>()?;
        Ok(Table { columns, rows })
    }

    fn nodes(&mut self, values: &[Value], at: &str, depth: usize) -> Found<Vec<Node>> {
        values
            .iter()
            .enumerate()
            .map(|(index, value)| self.node(value, &format!("{at}[{}]", index + 1), depth + 1))
            .collect()
    }
}

/// A plain table inside an element, such as a row or a point.
fn item(value: &Value, at: &str, expected: &'static str) -> Found<Props> {
    match value {
        Value::Table(table) => Props::new(table, at),
        _ => Err((at.to_owned(), Problem::Expected { expected })),
    }
}

/// A column: its title, or a table with its `title`, `align`, and `width`.
fn column(value: &Value, at: &str) -> Found<Column> {
    if let Value::String(title) = value {
        return Ok(Column {
            title: data::string(title, at, MAX_LABEL)?,
            align: Align::Start,
            width: 1.,
        });
    }
    let mut props = item(value, at, "a title, or a table with a `title`")?;
    let column = Column {
        title: props.text("title", MAX_LABEL)?.unwrap_or_default(),
        align: props
            .named("align", Align::parse, Align::NAMES)?
            .unwrap_or(Align::Start),
        width: match props.number("width")? {
            None => 1.,
            Some(width) if (0.1..=10.).contains(&width) => width,
            Some(_) => return Err(props.expected("width", "a share from 0.1 to 10")),
        },
    };
    props.finish()?;
    Ok(column)
}

impl Props {
    pub(super) fn chart(&mut self) -> Found<Chart> {
        let at = self.at("points");
        let points = self
            .list("points", MAX_POINTS)?
            .iter()
            .enumerate()
            .map(|(index, value)| {
                let at = format!("{at}[{}]", index + 1);
                let mut props = item(value, &at, "a table with a `label` and a `value`")?;
                let value = props
                    .number("value")?
                    .ok_or_else(|| (props.at("value"), Problem::Missing))?;
                if value < 0. {
                    return Err(props.expected("value", "zero or more"));
                }
                let point = Point {
                    label: props.required_text("label", MAX_LABEL)?,
                    value,
                    tone: props.named("tone", Tone::parse, Tone::NAMES)?,
                };
                props.finish()?;
                Ok(point)
            })
            .collect::<Found<Vec<_>>>()?;
        if points.is_empty() {
            return Err((at, Problem::Missing));
        }
        Ok(Chart {
            kind: self
                .named("kind", ChartKind::parse, ChartKind::NAMES)?
                .unwrap_or(ChartKind::Bar),
            label: self.text("label", MAX_LABEL)?,
            points,
            unit: self.text("unit", 16)?,
            tone: self
                .named("tone", Tone::parse, Tone::NAMES)?
                .unwrap_or(Tone::Accent),
        })
    }

    pub(super) fn code(&mut self) -> Found<Code> {
        Ok(Code {
            text: self.source("text", MAX_CODE)?,
            language: self.text("language", 40)?,
        })
    }

    pub(super) fn diagram(&mut self) -> Found<Diagram> {
        let language = self
            .text("language", 40)?
            .unwrap_or_else(|| "mermaid".to_owned());
        if !LANGUAGES.contains(&language.as_str()) {
            return Err((self.at("language"), Problem::OneOf(LANGUAGES)));
        }
        Ok(Diagram {
            source: self.source("source", MAX_DIAGRAM)?,
            language,
        })
    }

    pub(super) fn input(&mut self) -> Found<Input> {
        Ok(Input {
            id: self.control_id()?,
            label: self.text("label", MAX_LABEL)?,
            value: self.text("value", MAX_INPUT)?.unwrap_or_default(),
            placeholder: self.text("placeholder", MAX_LABEL)?.unwrap_or_default(),
        })
    }

    pub(super) fn metric(&mut self) -> Found<Metric> {
        let value = match self.take("value") {
            Some(Value::Integer(value)) => value.to_string(),
            Some(Value::Number(value)) if value.is_finite() => value.to_string(),
            Some(value @ Value::String(_)) => {
                self.keys.insert("value".to_owned(), value);
                self.required_text("value", MAX_LABEL)?
            }
            None => return Err((self.at("value"), Problem::Missing)),
            Some(_) => return Err(self.expected("value", "a string or a number")),
        };
        Ok(Metric {
            value,
            label: self.required_text("label", MAX_LABEL)?,
            tone: self.tone()?,
        })
    }

    pub(super) fn choice(&mut self) -> Found<Choice> {
        let at = self.at("options");
        let options = self
            .list("options", MAX_OPTIONS)?
            .iter()
            .map(|value| match value {
                Value::String(option) => data::string(option, &at, MAX_LABEL),
                _ => Err((
                    at.clone(),
                    Problem::Expected {
                        expected: "a list of strings",
                    },
                )),
            })
            .collect::<Found<Vec<_>>>()?;
        let Some(first) = options.first() else {
            return Err((at, Problem::Missing));
        };
        let value = self
            .text("value", MAX_LABEL)?
            .unwrap_or_else(|| first.clone());
        if !options.contains(&value) {
            return Err(self.expected("value", "one of `options`"));
        }
        Ok(Choice {
            id: self.control_id()?,
            label: self.text("label", MAX_LABEL)?,
            value,
            options,
        })
    }

    pub(super) fn slider(&mut self) -> Found<Slider> {
        let min = self.number("min")?.unwrap_or(0.);
        let max = self.number("max")?.unwrap_or(100.);
        if min >= max {
            return Err(self.expected("max", "more than `min`"));
        }
        let step = self.number("step")?.unwrap_or(1.);
        if step <= 0. || step > max - min {
            return Err(self.expected("step", "more than 0 and at most the whole range"));
        }
        Ok(Slider {
            id: self.control_id()?,
            label: self.text("label", MAX_LABEL)?,
            value: self.number("value")?.unwrap_or(min).clamp(min, max),
            min,
            max,
            step,
        })
    }

    /// The `id` a control with a value needs, as its messages carry it.
    fn control_id(&mut self) -> Found<String> {
        self.element_id()?
            .ok_or_else(|| (self.at("id"), Problem::Missing))
    }

    /// Text with lines and tabs, such as code.
    fn source(&mut self, key: &str, limit: usize) -> Found<String> {
        let Some(Value::String(text)) = self.take(key) else {
            return Err(self.expected(key, "a string"));
        };
        let text = data::string(&text, &self.at(key), limit)?.replace('\r', "");
        if text.trim().is_empty() {
            return Err((self.at(key), Problem::Empty));
        }
        if text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
        {
            return Err((self.at(key), Problem::Control));
        }
        Ok(text)
    }

    fn number(&mut self, key: &str) -> Found<Option<f64>> {
        match self.take(key) {
            None => Ok(None),
            Some(Value::Integer(value)) => Ok(Some(value as f64)),
            Some(Value::Number(value)) if value.is_finite() => Ok(Some(value)),
            Some(_) => Err(self.expected(key, "a number")),
        }
    }

    /// A plain list of at most `limit` values; empty when the key is left
    /// out.
    fn list(&mut self, key: &str, limit: usize) -> Found<Vec<Value>> {
        let Some(value) = self.take(key) else {
            return Ok(Vec::new());
        };
        let Value::Table(table) = value else {
            return Err(self.expected(key, "a list"));
        };
        if table.raw_len() > limit {
            return Err((self.at(key), Problem::Entries { limit }));
        }
        let props = Props::new(&table, &self.at(key))?;
        if !props.keys.is_empty() {
            return Err(self.expected(key, "a list"));
        }
        Ok(props.children)
    }
}
