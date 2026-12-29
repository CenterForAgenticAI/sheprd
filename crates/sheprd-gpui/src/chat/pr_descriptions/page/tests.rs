use super::*;

#[test]
fn numbers_that_stand_alone_become_links() {
    let mut parts = Vec::new();
    let text = "Follow-up to #2838, (#12). Not a#1, #12b, x/y#3, or # 4.";
    split_numbers(text, &Style::default(), "acme/app", &mut parts);
    let mut all = String::new();
    let mut links = Vec::new();
    for part in parts {
        let Inline::Text(text, style) = part else {
            panic!("only text");
        };
        all.push_str(&text);
        links.extend(style.link);
    }
    assert_eq!(all, text);
    assert_eq!(
        links,
        [
            "https://github.com/acme/app/pull/2838",
            "https://github.com/acme/app/pull/12"
        ]
    );
}
