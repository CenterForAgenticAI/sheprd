//! What the app keeps for the controls and diagrams in mods' and chat
//! components' trees, which are plain data drawn anew each time: the text
//! fields being typed in, the open select, and parsed diagrams.

#[cfg(feature = "diagram")]
use crate::chat::{
    diagram::{Chart, Charts},
    visual::VisualId,
};
use crate::search_input::SearchInput;
use gpui::{App, Entity, Subscription, Window};
#[cfg(feature = "diagram")]
use std::collections::VecDeque;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

/// Fields kept at once; one past it drops another.
const MAX_FIELDS: usize = 64;
/// Parsed diagrams kept; one past it drops the one drawn longest ago.
#[cfg(feature = "diagram")]
const MAX_CHARTS: usize = 128;

#[derive(Default)]
pub(crate) struct Kit {
    fields: BTreeMap<String, Field>,
    /// The select whose list shows.
    pub(super) open: Option<String>,
    #[cfg(feature = "diagram")]
    charts: RefCell<Parsed>,
}

pub(super) struct Field {
    pub(super) entity: Entity<SearchInput>,
    /// The chat the field is in, if any.
    pub(super) pane: Option<String>,
    /// The text its component last heard or drew.
    pub(super) heard: Rc<RefCell<String>>,
    pub(super) _typed: Subscription,
}

impl Field {
    /// Shows the `value` the component drew. A field shows what is typed at
    /// once while the component hears of it and draws a moment later, so
    /// this only runs once every message was answered: then a value other
    /// than what was typed is the component's own choice, as when it
    /// refuses an edit.
    pub(super) fn settle(&self, value: &str, cx: &mut App) {
        let entity = self.entity.read(cx);
        // A field is one line, so it shows a value without its line breaks.
        let shown = value.chars().filter(|c| !matches!(c, '\r' | '\n'));
        if entity.is_composing() || shown.eq(entity.text().chars()) {
            return;
        }
        self.entity.update(cx, |entity, cx| {
            entity.set_text_quiet(value, cx);
            entity.text().clone_into(&mut self.heard.borrow_mut());
        });
    }
}

/// Diagrams by their text, the one drawn longest ago first.
#[cfg(feature = "diagram")]
#[derive(Default)]
struct Parsed {
    charts: Charts,
    drawn: VecDeque<VisualId>,
}

#[cfg(feature = "diagram")]
impl Parsed {
    fn chart(&mut self, language: &str, source: &str) -> Option<Rc<Chart>> {
        let id = VisualId::of(("component-diagram", language, source));
        let chart = self.charts.chart(id, language, source)?;
        if let Some(index) = self.drawn.iter().position(|drawn| *drawn == id) {
            self.drawn.remove(index);
        } else if self.drawn.len() >= MAX_CHARTS
            && let Some(oldest) = self.drawn.pop_front()
        {
            self.charts.forget(&oldest);
        }
        self.drawn.push_back(id);
        Some(chart)
    }
}

impl Kit {
    pub(super) fn field(&self, key: &str) -> Option<&Field> {
        self.fields.get(key)
    }

    pub(super) fn keep(&mut self, key: String, field: Field) {
        if self.fields.len() >= MAX_FIELDS {
            self.fields.pop_first();
        }
        self.fields.insert(key, field);
    }

    /// Whether a field in the chat in `pane` has the keyboard.
    pub(crate) fn focused(&self, pane: &str, window: &Window, cx: &App) -> bool {
        self.fields.values().any(|field| {
            field.pane.as_deref() == Some(pane) && field.entity.read(cx).focus.is_focused(window)
        })
    }

    /// The field with this `id`, for tests.
    #[cfg(test)]
    pub(crate) fn entity(&self, id: &str) -> Option<Entity<SearchInput>> {
        let mut fields = self.fields.iter();
        let found = fields.find(|(key, _)| key.rsplit('\0').next() == Some(id));
        found.map(|(_, field)| field.entity.clone())
    }

    /// What the field with this `id` shows, for tests.
    #[cfg(test)]
    pub(crate) fn text(&self, id: &str, cx: &App) -> Option<String> {
        let field = self.entity(id)?;
        Some(field.read(cx).text().to_owned())
    }

    /// `source` parsed once, or `None` when it is no diagram.
    #[cfg(feature = "diagram")]
    pub(super) fn chart(&self, language: &str, source: &str) -> Option<Rc<Chart>> {
        self.charts.borrow_mut().chart(language, source)
    }
}

#[cfg(all(test, feature = "diagram"))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_full_diagram_cache_drops_only_the_one_drawn_longest_ago() {
        let kit = Kit::default();
        let draw = |index: usize| {
            let source = format!("flowchart LR\n  a{index} --> b{index}");
            kit.chart("mermaid", &source).unwrap()
        };
        let all: Vec<_> = (0..MAX_CHARTS).map(draw).collect();
        // Full, and every one of them is still there at the next redraw.
        for (index, chart) in all.iter().enumerate() {
            assert!(Rc::ptr_eq(chart, &draw(index)), "{index} was parsed again");
        }
        draw(0);
        draw(MAX_CHARTS);
        assert!(Rc::ptr_eq(&all[0], &draw(0)), "just drawn, so kept");
        assert!(Rc::ptr_eq(&all[2], &draw(2)), "only one made room");
        assert!(!Rc::ptr_eq(&all[1], &draw(1)), "drawn longest ago");
    }
}
