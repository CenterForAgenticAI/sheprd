//! The daemon's messages: the app's own notification messages, embedded
//! from the app's catalog, in the language the user chose there.

use sheprd_i18n::{Catalog, File, FluentArgs, Language};
use sheprd_notify::text::Localize;

/// The app's files the daemon's notifications are written with.
const FILES: &[File] = &[
    File {
        language: "en-US",
        feature: "core-notifications",
        source: include_str!("../../sheprd-gpui/locales/en-US/core-notifications.ftl"),
    },
    File {
        language: "ko",
        feature: "core-notifications",
        source: include_str!("../../sheprd-gpui/locales/ko/core-notifications.ftl"),
    },
];

/// Messages in one language.
pub struct Messages(Option<Catalog>);

impl Messages {
    /// The language `language` resolves to against the system's, as the
    /// app resolves it; English when the catalog cannot load.
    pub fn new(language: &Language) -> Self {
        let system = sheprd_i18n::system_languages();
        let locale = language.resolve(&Catalog::available(FILES), &system);
        let catalog = Catalog::new(FILES, locale)
            .or_else(|_| Catalog::english(FILES))
            .map_err(|error| tracing::warn!(%error, "Cannot load the notification messages"))
            .ok();
        Self(catalog)
    }

    /// English, whatever the system's language, for tests.
    #[cfg(test)]
    pub fn english() -> Self {
        Self(Catalog::english(FILES).ok())
    }
}

impl Localize for Messages {
    fn message(&self, id: &str, args: &[(&str, &str)]) -> String {
        let Some(catalog) = &self.0 else {
            return id.to_owned();
        };
        let mut fluent = FluentArgs::new();
        for (name, value) in args {
            fluent.set(*name, *value);
        }
        catalog.text_with(id, &fluent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sheprd_notify::{News, text};

    #[test]
    fn writes_the_apps_own_titles() {
        let messages = Messages::english();
        assert_eq!(
            text::title(News::NeedsYou, "Claude", &messages),
            "Claude needs you"
        );
        assert_eq!(
            text::title(News::Finished, "Codex", &messages),
            "Codex finished"
        );
        assert_eq!(text::unnamed_agent(&messages), "Agent");
    }
}
