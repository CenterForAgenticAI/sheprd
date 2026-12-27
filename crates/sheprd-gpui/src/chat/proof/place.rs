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
        let full = folder.starts_with(['/', '~']);
        if full {
            *self = Self {
                base: Base::Full,
                folders: Vec::new(),
            };
        }
        let folders: Vec<&str> = folder
            .split('/')
            .filter(|name| !name.is_empty() && *name != ".")
            .collect();
        // Told again to go where it is, a shell was put back in between.
        let here = self.folders.iter().rev().map(String::as_str);
        if !full
            && !folders.is_empty()
            && !folders.contains(&"..")
            && here.take(folders.len()).eq(folders.iter().rev().copied())
        {
            return;
        }
        for name in folders {
            let up = name == ".." && self.folders.last().is_some_and(|last| last != "..");
            if up {
                self.folders.pop();
            } else {
                self.folders.push(name.to_owned());
            }
        }
    }
}
