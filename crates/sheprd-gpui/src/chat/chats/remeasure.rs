//! Invalidating and remeasuring chat entry lists when display settings change.

use super::Chats;

impl Chats {
    /// Measures every list's rows again once the layout they are drawn in
    /// changed, since each layout gives a row its own height. Says whether
    /// it did.
    pub(crate) fn relayout(&mut self, layout: crate::config::ChatLayoutMode) -> bool {
        if self.measured == layout {
            return false;
        }
        self.measured = layout;
        for pane in &self.panes {
            pane.list.remeasure();
        }
        true
    }

    /// Measures every list's rows again once a code default that changes
    /// their height changed, and prepares their text again once the rule
    /// for showing a long message as a file did. Says whether it did.
    pub(crate) fn recode(&mut self, chat: &crate::config::chat::ChatConfig) -> bool {
        let mut changed = false;
        let rule = chat.long_message();
        for pane in &mut self.panes {
            if pane.prepared.set_long_message(rule) {
                pane.refresh_text();
                pane.list.remeasure();
                changed = true;
            }
        }
        let code = (
            chat.wrap_code,
            chat.code_line_numbers,
            chat.render_html,
            chat.component_look,
        );
        if self.measured_code == code {
            return changed;
        }
        self.measured_code = code;
        for pane in &self.panes {
            pane.list.remeasure();
        }
        true
    }

    /// Prepares every pane's text again once the shown language changed:
    /// labels such as a question's heading or a cut answer's note are
    /// written into the prepared bodies and their selectable text. Says
    /// whether it did.
    pub(crate) fn relocale(&mut self, locale: Option<sheprd_i18n::Locale>) -> bool {
        if self.measured_locale == locale {
            return false;
        }
        // The first locale seen prepared nothing yet in another language.
        let first = self.measured_locale.is_none();
        self.measured_locale = locale;
        if first {
            return false;
        }
        for pane in &mut self.panes {
            pane.prepared.forget_text();
            pane.refresh_text();
            pane.list.remeasure();
        }
        true
    }

    pub(crate) fn rewidth(&mut self, width: (u16, bool)) -> bool {
        if self.measured_width == width {
            return false;
        }
        self.measured_width = width;
        for pane in &self.panes {
            pane.list.remeasure();
        }
        true
    }
}
