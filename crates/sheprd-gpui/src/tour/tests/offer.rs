use super::*;

#[test]
fn everyone_who_has_not_seen_the_tour_is_offered_it_once() {
    let dir = tempfile::tempdir().unwrap();
    // A new install.
    assert!(Offer::at(dir.path()).pending());
    // Someone updating from a version without the tour, with saved windows.
    std::fs::write(dir.path().join("window-state.json"), "[]").unwrap();
    assert!(Offer::at(dir.path()).pending());
    // Once seen, never again on its own.
    std::fs::write(dir.path().join("tour.json"), r#"{"offered":true}"#).unwrap();
    assert!(!Offer::at(dir.path()).pending());
}

#[test]
fn an_unreadable_record_counts_as_seen() {
    let dir = tempfile::tempdir().unwrap();
    // Larger than any record the app writes: refused, not offered again.
    std::fs::write(dir.path().join("tour.json"), vec![b' '; 8192]).unwrap();
    assert!(!Offer::at(dir.path()).pending());
}
