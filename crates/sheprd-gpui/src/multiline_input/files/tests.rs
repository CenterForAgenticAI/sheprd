use super::*;

#[test]
fn markers_keep_a_space_from_the_words_they_land_between() {
    let one = ["[a.png]".to_owned()];
    assert_eq!(spaced("", 0, &one), "[a.png] ");
    assert_eq!(spaced("sunrise by day", 7, &one), " [a.png]");
    assert_eq!(spaced("sunrise by day", 8, &one), "[a.png] ");
    assert_eq!(spaced("sunrise", 3, &one), " [a.png] ");
    assert_eq!(spaced("one\ntwo", 4, &one), "[a.png] ");
    assert_eq!(spaced("one\ntwo", 3, &one), " [a.png] ");
    let two = ["[a.png]".to_owned(), "[b.png]".to_owned()];
    assert_eq!(spaced("see", 3, &two), " [a.png] [b.png] ");
    assert_eq!(spaced("see", 1, &[]), "");
}
