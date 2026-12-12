//! Finding titles read as text, without the markup review services add.

use crate::model::title_from_body;

#[test]
fn greptile_badges_and_emphasis_leave_the_title() {
    let body = "<a href=\"\"><img alt=\"P1\" src=\"https://greptile-static-assets.s3.amazonaws.com/badges/p1.svg?v=9\" align=\"top\"></a> **Secondary tag changes survive**\n\nChanging a device's group still saves.";
    assert_eq!(title_from_body(body), "Secondary tag changes survive");
}

#[test]
fn a_badge_on_its_own_line_is_skipped() {
    let body = "<img alt=\"P0\" src=\"https://example.com/p0.svg\"/>\n## Leaks the token";
    assert_eq!(title_from_body(body), "Leaks the token");
}

#[test]
fn angle_brackets_that_are_not_markup_stay() {
    assert_eq!(
        title_from_body("Return `Vec<String>` when a < b"),
        "Return `Vec<String>` when a < b"
    );
    assert_eq!(
        title_from_body("<b>Bold</b> <unknown> tag"),
        "Bold <unknown> tag"
    );
}
