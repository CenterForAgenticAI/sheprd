//! Where a prompt's text names one of its files: `[shot.png]`, put there by
//! dropping the file between two words. Every file of a prompt has its own
//! marker, told by the order of the list alone, so the app that writes it
//! and the program that reads the prompt agree without sending more.

use std::collections::HashMap;

/// Each file's marker, from the files' names in the order they go out. A
/// name met again is numbered, as in `[shot.png 2]`.
pub fn file_markers<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut met: HashMap<&str, usize> = HashMap::new();
    names
        .into_iter()
        .map(|name| {
            let count = met.entry(name).or_default();
            *count += 1;
            // A marker stays on its line, whatever the file is called.
            let shown: String = name
                .chars()
                .map(|ch| if ch.is_control() { ' ' } else { ch })
                .collect();
            match *count {
                1 => format!("[{shown}]"),
                count => format!("[{shown} {count}]"),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_of_one_name_are_numbered_in_order() {
        assert_eq!(
            file_markers(["shot.png", "notes.md", "shot.png", "shot.png"]),
            ["[shot.png]", "[notes.md]", "[shot.png 2]", "[shot.png 3]"]
        );
    }

    #[test]
    fn a_marker_stays_on_one_line() {
        assert_eq!(file_markers(["a\nb.png"]), ["[a b.png]"]);
    }
}
