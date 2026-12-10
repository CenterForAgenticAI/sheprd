use super::*;

#[test]
fn a_copy_outlives_its_file_and_a_purge_keeps_the_item() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = open(dir.path());
    let source = dir.path().join("report.pdf");
    std::fs::write(&source, b"numbers").unwrap();
    let chat = Chat {
        session: "t".into(),
        ..Chat::default()
    };
    let file = chat
        .file(Author::Agent, &source, Some("Latency report"), 1, 100)
        .unwrap();
    assert_eq!(file.kind, Kind::File);
    let id = library.record(&host("a"), file).unwrap();
    std::fs::remove_file(&source).unwrap();
    let (item, copy) = library.file(id).unwrap();
    assert_eq!(std::fs::read(copy).unwrap(), b"numbers");
    assert_eq!(item.name.as_deref(), Some("report.pdf"));
    let named = library.named_file(id).unwrap();
    assert_eq!(named.file_name().unwrap(), "report.pdf");
    std::fs::write(&named, b"edited").unwrap();
    assert_eq!(library.stored().unwrap().bytes, 7);
    let kept = library.file(id).unwrap().1;
    assert_eq!(std::fs::read(kept).unwrap(), b"numbers");
    assert_eq!(library.stored().unwrap().bytes, 7);

    assert_eq!(library.purge(100).unwrap().files, 0, "nothing is older");
    assert_eq!(library.purgeable(101).unwrap().files, 1);
    let before = library.sequence().unwrap();
    let purged = library.purge(101).unwrap();
    assert_eq!((purged.files, purged.bytes), (1, 7));
    assert!(library.sequence().unwrap() > before);
    assert!(matches!(library.file(id), Err(Error::Gone)));
    assert!(!named.exists());
    let item = library.get(id).unwrap().unwrap();
    assert!(!item.kept);
    assert_eq!(item.label(), "Latency report");
    assert_eq!(library.stored().unwrap().files, 0);
}

#[test]
fn a_copy_a_newer_item_shares_survives_a_purge() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = open(dir.path());
    let old = new(Kind::Mockup, 10, Content::Bytes(b"<p>".to_vec()));
    let mut recent = new(Kind::Mockup, 90, Content::Bytes(b"<p>".to_vec()));
    recent.source.session = "another".into();
    library.record(&host("a"), old).unwrap();
    let recent = library.record(&host("a"), recent).unwrap();
    assert_eq!(library.stored().unwrap().files, 1, "one file for both");
    assert_eq!(library.purge(50).unwrap().files, 0);
    assert!(library.file(recent).is_ok());
}

#[test]
fn a_file_too_large_to_copy_is_served_only_while_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = open(dir.path());
    let source = dir.path().join("Sheprd.ipa");
    std::fs::File::create(&source)
        .unwrap()
        .set_len(crate::MAX_COPY + 1)
        .unwrap();
    let chat = Chat::default();
    let file = chat.file(Author::Agent, &source, None, 1, 100).unwrap();
    let id = library.record(&host("a"), file).unwrap();
    assert_eq!(library.stored().unwrap().files, 0);
    assert_eq!(library.file(id).unwrap().1, source);
    std::fs::write(&source, b"something private").unwrap();
    assert!(matches!(library.file(id), Err(Error::Gone)));
}

#[test]
fn eviction_counts_a_shared_copy_once_and_by_its_newest_item() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = open(dir.path());
    let mut send = |session: &str, at, byte: u8| {
        let mut item = new(Kind::Mockup, at, Content::Bytes(vec![byte; 100]));
        item.source.session = session.into();
        library.record(&host("a"), item).unwrap()
    };
    // Sent in three old chats and once lately: one file, still in use.
    for (at, session) in [(1, "a"), (2, "b"), (3, "c"), (90, "d")] {
        send(session, at, 1);
    }
    let old = send("a", 10, 2);
    let recent = send("a", 80, 3);
    library.evict_to(250);
    assert!(library.stored().unwrap().bytes <= 250);
    assert!(matches!(library.file(old), Err(Error::Gone)));
    assert!(library.file(recent).is_ok());
}

#[test]
fn opened_copies_stay_within_their_own_bound() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = open(dir.path());
    let mut opened = Vec::new();
    for byte in 1..=3_u8 {
        let item = new(Kind::Mockup, byte.into(), Content::Bytes(vec![byte; 100]));
        let id = library.record(&host("a"), item).unwrap();
        let sha = library.get(id).unwrap().unwrap().sha.unwrap();
        opened.push((sha, library.named_file(id).unwrap()));
    }
    library.bound_opened_to(&opened[2].0, 100);
    let left = opened.iter().filter(|(_, path)| path.exists()).count();
    assert_eq!(left, 2, "the one being opened, and one more that fits");
    assert!(opened[2].1.exists());
}

#[test]
fn the_oldest_copies_go_when_there_are_too_many() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = open(dir.path());
    let ids: Vec<_> = (0..4)
        .map(|number: u8| {
            let content = Content::Bytes(vec![number; 100]);
            library
                .record(&host("a"), new(Kind::Mockup, i64::from(number), content))
                .unwrap()
        })
        .collect();
    library.evict_to(300);
    assert!(matches!(library.file(ids[0]), Err(Error::Gone)));
    assert!(matches!(library.file(ids[1]), Err(Error::Gone)));
    assert!(library.file(ids[2]).is_ok());
    assert!(library.file(ids[3]).is_ok());
}
