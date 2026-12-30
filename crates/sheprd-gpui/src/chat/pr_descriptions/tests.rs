use super::{fetch, reading::Candidate, *};
use crate::chat::visual::media_cache::MediaCache;

const URL: &str = "https://github.com/acme/app/pull/7";

fn found(body: &str, updated_at: &str) -> Option<Description> {
    Some(Description {
        body: body.into(),
        updated_at: updated_at.into(),
    })
}

fn candidate(url: &str, updated_at: &str) -> Candidate {
    Candidate {
        account: "mona".into(),
        stretch: 1.,
        updated_at: updated_at.into(),
        url: url.into(),
    }
}

fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    image::DynamicImage::new_rgb8(4, 2)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}

#[test]
fn a_description_and_its_pictures_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let src = "https://github.com/acme/app/raw/abc/a.png";
    let mut store = Descriptions::at(dir.path().to_owned());
    let body = format!("The first words.\n\n![shot]({src})");
    assert!(store.take(URL, found(&body, "2026-12-29T10:00:00Z"), Instant::now()));
    let cache = store.cache.clone().unwrap();
    let saved = fetch::keep(&png(), &cache).unwrap();
    assert_eq!(saved.size(), (4., 2.));
    store.take_picture(URL, src, Ok(saved.clone()), Instant::now());
    store.writer.take().unwrap().finish();

    let mut store = Descriptions::at(dir.path().to_owned());
    let kept = &store.kept[&key(URL)];
    assert_eq!(&*kept.body, body);
    assert_eq!(kept.lead.as_deref(), Some("The first words."));
    assert_eq!(kept.pictures[src], saved);
    assert!(cache.get(&saved.media_id).is_some());
    // Known and unchanged, it is not read again, and it lays out at once.
    let same = [candidate(URL, "2026-12-29T10:00:00Z")];
    assert!(store.next(&same, Instant::now()).is_empty());
    assert!(store.lay_out(URL).is_some());
}

#[test]
fn a_damaged_file_starts_empty() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE), b"{\"descriptions\": [{").unwrap();
    assert!(Descriptions::at(dir.path().to_owned()).kept.is_empty());
}

#[test]
fn only_changed_descriptions_are_read_a_few_of_one_owner_at_a_time() {
    let mut store = Descriptions::default();
    let now = Instant::now();
    let url = |owner: &str, number: u32| format!("https://github.com/{owner}/app/pull/{number}");
    let mut all: Vec<_> = (1..=6)
        .map(|n| candidate(&url("acme", n), "2026-12-29T10:00:00Z"))
        .collect();
    all.insert(1, candidate(&url("other", 1), "2026-12-29T10:00:00Z"));
    // On screen and among the open ones, it takes one place.
    all.insert(1, candidate(&url("Acme", 1), "2026-12-29T10:00:00Z"));
    let expected: Vec<_> = (1..=4).map(|n| url("acme", n)).collect();
    assert_eq!(store.next(&all, now), expected);

    for read in &expected {
        store.take(read, found("text", "2026-12-29T10:00:00Z"), now);
    }
    assert_eq!(store.next(&all, now), [url("other", 1)]);

    // A change is read, though not again for each comment that follows.
    let changed = [candidate(&url("acme", 1), "2026-12-29T10:00:30Z")];
    assert!(store.next(&changed, now).is_empty());
    assert_eq!(store.next(&changed, now + reading::AGAIN).len(), 1);
    // Longer still while its account's allowance runs short.
    let mut slow = candidate(&url("acme", 1), "2026-12-29T10:00:30Z");
    slow.stretch = 3.;
    assert!(store.next(&[slow], now + reading::AGAIN).is_empty());
    // One only another device reported, without a time, is read once.
    let reported = [candidate(&url("acme", 1), "")];
    assert!(store.next(&reported, now + reading::AGAIN).is_empty());
}

#[test]
fn a_failed_read_keeps_the_text_waits_longer_and_goes_alone() {
    let mut store = Descriptions::default();
    let now = Instant::now();
    store.take(URL, found("kept", "2026-12-29T10:00:00Z"), now);
    let other = "https://github.com/acme/app/pull/8";
    let all = [
        candidate(URL, "2026-12-29T11:00:00Z"),
        candidate(other, "2026-12-29T11:00:00Z"),
    ];
    store.take(URL, None, now);
    store.take(URL, None, now);
    assert_eq!(&*store.kept[&key(URL)].body, "kept");
    assert_eq!(store.next(&all, now + reading::RETRY), [other]);
    assert_eq!(store.next(&all, now + reading::RETRY * 2), [URL]);
}

#[test]
fn a_rate_limit_pauses_its_account_alone_and_blames_no_read() {
    let mut store = Descriptions::default();
    let now = Instant::now();
    let all = [candidate(URL, "2026-12-29T10:00:00Z")];
    let pause = std::time::Duration::from_secs(600);
    store.answered(&[URL.to_owned()], "mona", None, Some(pause), now);
    assert!(store.next(&all, now).is_empty());
    let mut other = candidate(URL, "2026-12-29T10:00:00Z");
    other.account = "hubot".into();
    assert_eq!(store.next(&[other], now), [URL], "another account reads on");
    assert_eq!(store.next(&all, now + pause), [URL]);
    // Without a pause it was this request that failed.
    store.answered(&[URL.to_owned()], "mona", None, None, now);
    assert!(store.next(&all, now).is_empty());
}

#[test]
fn the_store_and_the_pages_are_bounded() {
    let mut store = Descriptions::default();
    for n in 0..MAX_KEPT + 5 {
        let url = format!("https://github.com/acme/app/pull/{n}");
        store.take(&url, found("text", "2026-12-29T10:00:00Z"), Instant::now());
        store.lay_out(&url).unwrap();
    }
    assert_eq!(store.kept.len(), MAX_KEPT);
    assert_eq!(store.pages.len(), MAX_PAGES);
}

#[test]
fn an_edit_lays_out_again_and_the_same_text_does_not() {
    let mut store = Descriptions::default();
    store.take(URL, found("one", "2026-12-29T10:00:00Z"), Instant::now());
    let first = store.lay_out(URL).unwrap().0;
    store.take(URL, found("one", "2026-12-29T10:05:00Z"), Instant::now());
    assert!(Rc::ptr_eq(&first, &store.lay_out(URL).unwrap().0));
    store.take(URL, found("two", "2026-12-29T10:10:00Z"), Instant::now());
    assert!(!Rc::ptr_eq(&first, &store.lay_out(URL).unwrap().0));
}

#[test]
fn another_hosts_picture_stays_a_link() {
    let mut store = Descriptions::default();
    let body = "![pixel](https://tracker.example/p.png)\n\n![own](https://github.com/acme/app/raw/a/b.png)";
    store.take(URL, found(body, "2026-12-29T10:00:00Z"), Instant::now());
    let missing = store.missing(&store.kept[&key(URL)], Instant::now());
    assert_eq!(missing.len(), 1, "only GitHub is asked");
    let page = store.lay_out(URL).unwrap().0;
    let shot = |src: &str| Shot {
        alt: String::new(),
        src: src.into(),
        width: None,
    };
    let picture = page.picture(&shot("https://tracker.example/p.png"));
    assert!(matches!(picture, Picture::Link));
    let own = shot("https://github.com/acme/app/raw/a/b.png");
    assert!(matches!(page.picture(&own), Picture::Waiting(None)));
    // One that cannot be read gives way to its link.
    store.take_picture(
        URL,
        &own.src,
        Err(fetch::Error::NotAPicture),
        Instant::now(),
    );
    assert!(matches!(page.picture(&own), Picture::Link));
    assert!(
        store
            .missing(&store.kept[&key(URL)], Instant::now())
            .is_empty()
    );
}

#[test]
fn a_picture_that_is_none_is_not_kept() {
    let dir = tempfile::tempdir().unwrap();
    let cache = MediaCache::new(dir.path().join("media"), 1024 * 1024);
    assert!(fetch::keep(b"<html>sign in</html>", &cache).is_err());
}

#[test]
fn a_picture_the_network_failed_is_asked_for_again_and_one_gone_is_not() {
    const SRC: &str = "https://github.com/user-attachments/assets/1-2";
    let mut store = Descriptions::default();
    let now = Instant::now();
    store.take(
        URL,
        found(&format!("![a]({SRC})"), "2026-12-29T10:00:00Z"),
        now,
    );
    let missing = |store: &Descriptions, at| store.missing(&store.kept[&key(URL)], at).len();
    assert_eq!(missing(&store, now), 1);

    let page = store.lay_out(URL).unwrap().0;
    let shot = Shot {
        alt: String::new(),
        src: SRC.into(),
        width: None,
    };
    store.take_picture(URL, SRC, Err(fetch::Error::Status(503)), now);
    assert_eq!(missing(&store, now), 0);
    assert_eq!(missing(&store, now + reading::PICTURE_RETRY), 1);
    assert!(matches!(page.picture(&shot), Picture::Waiting(None)));

    store.take_picture(URL, SRC, Err(fetch::Error::Status(404)), now);
    assert_eq!(missing(&store, now + reading::PICTURE_RETRY), 0);
    assert!(matches!(page.picture(&shot), Picture::Link));
    // Laid out anew, it does not wait for what never comes.
    store.pages.clear();
    let page = store.lay_out(URL).unwrap().0;
    assert!(matches!(page.picture(&shot), Picture::Link));
}
