//! Where a command ran, as far as telling two runs in one folder from runs in
//! two.
// i18n: migrated

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Base {
    /// Where the agent's shell was at first.
    #[default]
    Start,
    /// A full path, or one from the home folder.
    Full,
    /// Somewhere its commands do not say, by which move led there.
    Lost(usize),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Place {
    base: Base,
    folders: Vec<String>,
}

impl Place {
    /// Follows `cd folder`, the `nth` move seen.
    pub(super) fn go(&mut self, folder: Option<&str>, nth: usize) {
        let Some(folder) = folder else {
            *self = Self {
                base: Base::Lost(nth),
                folders: Vec::new(),
            };
            return;
        };
        if folder.starts_with(['/', '~']) {
            *self = Self {
                base: Base::Full,
                folders: Vec::new(),
            };
        }
        for name in folder
            .split('/')
            .filter(|name| !name.is_empty() && *name != ".")
        {
            let up = name == ".." && self.folders.last().is_some_and(|last| last != "..");
            if up {
                self.folders.pop();
            } else {
                self.folders.push(name.to_owned());
            }
        }
    }
}
