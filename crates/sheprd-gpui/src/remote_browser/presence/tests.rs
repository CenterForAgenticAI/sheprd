use super::*;

fn labels(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

const NOW: u64 = 1_800_000_000;

#[test]
fn every_window_serves_when_none_was_used_lately() {
    assert!(elected("sheprd-viewer-a", &labels(&[]), NOW));
    let stale = (NOW - FRESH.as_secs() - 1).to_string();
    let other = labels(&[("sheprd-viewer-b", &stale), ("herdr-gpui-1", "open")]);
    assert!(elected("sheprd-viewer-a", &other, NOW));
}

#[test]
fn only_the_freshest_window_serves() {
    let earlier = (NOW - 60).to_string();
    let later = (NOW - 5).to_string();
    let both = labels(&[("sheprd-viewer-a", &earlier), ("sheprd-viewer-b", &later)]);
    assert!(!elected("sheprd-viewer-a", &both, NOW));
    assert!(elected("sheprd-viewer-b", &both, NOW));
    // A window that never labelled the terminal leaves it to the one that did.
    assert!(!elected("sheprd-viewer-c", &both, NOW));
}

#[test]
fn a_tie_has_one_winner_and_bad_values_never_win() {
    let at = NOW.to_string();
    let tie = labels(&[("sheprd-viewer-a", &at), ("sheprd-viewer-b", &at)]);
    assert!(elected("sheprd-viewer-a", &tie, NOW));
    assert!(!elected("sheprd-viewer-b", &tie, NOW));
    let junk = labels(&[("sheprd-viewer-b", "soon"), ("sheprd-viewer-a", &at)]);
    assert!(elected("sheprd-viewer-a", &junk, NOW));
    // A clock a little ahead still counts as fresh.
    let ahead = labels(&[("sheprd-viewer-b", &(NOW + 30).to_string())]);
    assert!(!elected("sheprd-viewer-a", &ahead, NOW));
}

#[test]
fn routes_to_where_the_person_was_last() {
    let start = Instant::now();
    let later = start + Duration::from_secs(5);
    // Nothing here shows the terminal: only a window elsewhere can.
    assert_eq!(route(false, None, None, true), Route::Forward);
    assert_eq!(route(false, Some(later), None, true), Route::Forward);
    // Nor anywhere else, as far as anyone said: here, as before.
    assert_eq!(route(false, None, None, false), Route::Here);
    // No window elsewhere was seen in use: here, as before.
    assert_eq!(route(true, None, None, true), Route::Here);
    assert_eq!(route(true, Some(start), None, true), Route::Here);
    // Used elsewhere, never here.
    assert_eq!(route(true, None, Some(start), true), Route::Forward);
    // Whichever was used last.
    assert_eq!(route(true, Some(start), Some(later), true), Route::Forward);
    assert_eq!(route(true, Some(later), Some(start), true), Route::Here);
}

#[test]
fn seen_times_only_changes_after_the_first_listing() {
    let start = Instant::now();
    let mut seen = Seen::default();
    let first = labels(&[("sheprd-viewer-b", "100"), ("herdr-gpui-1", "open")]);
    seen.observe([("t1", &first)], start);
    // Already there: possibly stale, so no time.
    assert_eq!(seen.latest("t1"), None);
    let same = start + Duration::from_secs(1);
    seen.observe([("t1", &first)], same);
    assert_eq!(seen.latest("t1"), None);
    let changed = start + Duration::from_secs(2);
    let second = labels(&[("sheprd-viewer-b", "160")]);
    seen.observe([("t1", &second)], changed);
    assert_eq!(seen.latest("t1"), Some(changed));
    // Unchanged since keeps the time it changed.
    seen.observe([("t1", &second)], changed + Duration::from_secs(9));
    assert_eq!(seen.latest("t1"), Some(changed));
    // A window appearing after the first listing counts at once.
    let appeared = changed + Duration::from_secs(10);
    let third = labels(&[("sheprd-viewer-b", "160"), ("sheprd-viewer-c", "170")]);
    seen.observe([("t1", &third)], appeared);
    assert_eq!(seen.latest("t1"), Some(appeared));
    assert_eq!(seen.latest("t2"), None);
    // The same listing is taken once.
    seen.observe([], appeared);
    assert_eq!(seen.latest("t1"), Some(appeared));
    // A terminal no longer listed is forgotten.
    seen.observe([], appeared + Duration::from_secs(1));
    assert_eq!(seen.latest("t1"), None);
}

#[test]
fn seen_stays_bounded() {
    let many: BTreeMap<String, String> = (0..MAX_SEEN + 50)
        .map(|index| (format!("{PREFIX}{index}"), "1".to_owned()))
        .collect();
    let mut seen = Seen::default();
    seen.observe([("t1", &many), ("t2", &many)], Instant::now());
    assert_eq!(seen.labels.len(), MAX_SEEN);
}

#[test]
fn announces_input_in_the_active_window_at_most_every_refresh() {
    let start = Instant::now();
    let mut viewer = Viewer::with_id("abc");
    assert_eq!(viewer.label(), "sheprd-viewer-abc");
    assert!(!viewer.due(true, start));
    viewer.touch(start);
    assert!(!viewer.due(false, start));
    assert!(viewer.due(true, start));
    viewer.announced(start);
    assert!(!viewer.due(true, start + REFRESH));
    let typed = start + Duration::from_secs(1);
    viewer.touch(typed);
    assert!(!viewer.due(true, typed));
    assert!(viewer.due(true, start + REFRESH));
}

#[test]
fn windows_get_distinct_ids() {
    let a = Viewer::default();
    let b = Viewer::default();
    assert_ne!(a.label(), b.label());
    assert!(a.label().len() <= 32);
}
