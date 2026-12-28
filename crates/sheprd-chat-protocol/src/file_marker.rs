//! Where a prompt's text names one of its files: `[shot.png]`, put there by
//! dropping the file between two words. Every file of a prompt has its own
//! marker, told by the order of the list alone, so the app that writes it
//! and the program that reads the prompt agree without sending more.

use std::collections::HashSet;

/// Each file's marker, from the files' names in the order they go out. Every
/// one is different, and none is found inside another: a name already taken
/// is numbered, as in `[shot.png 2]`, and brackets in a name are rounded.
pub fn file_markers<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut taken = HashSet::new();
    names
        .into_iter()
        .map(|name| {
            let shown: String = name
                .chars()
                .map(|ch| match ch {
                    '[' => '(',
                    ']' => ')',
                    // A marker stays on its line, whatever the file is called.
                    ch if ch.is_control() => ' ',
                    ch => ch,
                })
                .collect();
            let mut marker = format!("[{shown}]");
            let mut count = 1;
            while !taken.insert(marker.clone()) {
                count += 1;
                marker = format!("[{shown} {count}]");
            }
            marker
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

    #[test]
    fn no_two_files_share_a_marker() {
        // The third file's own name is what the second was numbered as.
        assert_eq!(
            file_markers(["a.txt", "a.txt", "a.txt 2", "a.txt"]),
            ["[a.txt]", "[a.txt 2]", "[a.txt 2 2]", "[a.txt 3]"]
        );
        assert_eq!(
            file_markers(["a\nb.txt", "a b.txt"]),
            ["[a b.txt]", "[a b.txt 2]"]
        );
    }

    #[test]
    fn no_marker_is_found_inside_another() {
        assert_eq!(
            file_markers(["a.png", "a.png]x.png", "x[a.png"]),
            ["[a.png]", "[a.png)x.png]", "[x(a.png]"]
        );
    }
}
