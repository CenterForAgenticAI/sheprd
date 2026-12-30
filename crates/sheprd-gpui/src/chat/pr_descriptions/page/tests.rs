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

#[test]
fn a_picture_the_disk_let_go_shows_once_it_is_read_again() {
    const SRC: &str = "https://github.com/user-attachments/assets/1-2";
    let saved = Saved {
        height: 2,
        media_id: "a".into(),
        width: 3,
    };
    let kept = Kept {
        body: format!("![a]({SRC})").into(),
        pictures: [(SRC.to_owned(), saved.clone())].into(),
        read_at: 0,
        updated_at: String::new(),
        url: "https://github.com/acme/app/pull/7".into(),
        lead: None,
    };
    let page = Page::new(&kept, None, &mut Vec::new());
    assert_eq!(page.undecoded().len(), 1);
    page.lost(SRC);
    assert!(page.undecoded().is_empty(), "nothing to decode meanwhile");
    page.found(SRC, Some(saved.clone()));
    assert_eq!(page.undecoded(), [(SRC.to_owned(), saved.clone())]);
    // One that is no picture after all stays a link.
    assert!(page.decoded(SRC, None).is_none());
    page.found(SRC, Some(saved));
    assert!(page.undecoded().is_empty());
}
