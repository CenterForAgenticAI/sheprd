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
use std::rc::Rc;
use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
};

/// Fields kept at once; one past it drops another.
const MAX_FIELDS: usize = 64;
/// Values typed but not yet drawn back by the component.
const MAX_PENDING: usize = 64;
/// Parsed diagrams kept; they are all forgotten past it.
#[cfg(feature = "diagram")]
const MAX_CHARTS: usize = 32;

#[derive(Default)]
pub(crate) struct Kit {
    fields: BTreeMap<String, Field>,
    /// The select whose list shows.
    pub(super) open: Option<String>,
    #[cfg(feature = "diagram")]
    charts: RefCell<(usize, Charts)>,
}

pub(super) struct Field {
    pub(super) entity: Entity<SearchInput>,
    /// The chat the field is in, if any.
    pub(super) pane: Option<String>,
    echo: RefCell<Echo>,
    pub(super) _changed: Subscription,
}

impl Field {
    pub(super) fn new(
        entity: Entity<SearchInput>,
        pane: Option<String>,
        value: &str,
        changed: Subscription,
    ) -> Self {
        Self {
            entity,
            pane,
            echo: RefCell::new(Echo::new(value)),
            _changed: changed,
        }
    }

    pub(super) fn typed(&self, value: &str) {
        self.echo.borrow_mut().typed(value);
    }

    /// The text to set when the component drew `value` of its own accord.
    pub(super) fn drawn(&self, value: &str) -> bool {
        self.echo.borrow_mut().drawn(value)
    }
}

/// Tells a value the component drew back late from one it chose itself: a
/// field shows what is typed at once, while the component hears of it and
/// draws a moment later.
struct Echo {
    seen: String,
    pending: VecDeque<String>,
}

impl Echo {
    fn new(value: &str) -> Self {
        Self {
            seen: value.to_owned(),
            pending: VecDeque::new(),
        }
    }

    fn typed(&mut self, value: &str) {
        if self.pending.len() == MAX_PENDING {
            self.pending.pop_front();
        }
        self.pending.push_back(value.to_owned());
    }

    /// Whether `value` is new and was not typed, so the field takes it.
    fn drawn(&mut self, value: &str) -> bool {
        if self.seen == value {
            return false;
        }
        value.clone_into(&mut self.seen);
        match self.pending.iter().position(|typed| typed == value) {
            Some(index) => {
                self.pending.drain(..=index);
                false
            }
            None => {
                self.pending.clear();
                true
            }
        }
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

    /// `source` parsed once, or `None` when it is no diagram.
    #[cfg(feature = "diagram")]
    pub(super) fn chart(&self, language: &str, source: &str) -> Option<Rc<Chart>> {
        let (kept, charts) = &mut *self.charts.borrow_mut();
        let id = VisualId::of(("component-diagram", language, source));
        if *kept >= MAX_CHARTS {
            *charts = Charts::default();
            *kept = 0;
        }
        let (chart, parsed) = charts.chart_counted(id, language, source)?;
        *kept += usize::from(parsed);
        Some(chart)
    }
}

#[cfg(test)]
mod tests {
    use super::Echo;

    #[test]
    fn a_field_keeps_what_is_typed_over_late_echoes() {
        let mut echo = Echo::new("");
        for typed in ["a", "ab", "abc"] {
            echo.typed(typed);
        }
        assert!(!echo.drawn("ab"));
        assert!(!echo.drawn("abc"));
        // The component cleared the field itself.
        assert!(echo.drawn(""));
        assert!(!echo.drawn(""));
    }
}
