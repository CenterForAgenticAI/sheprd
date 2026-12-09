use super::NOW;
use crate::recent::{KEEP_SECONDS, MAX_PROMPT, Place, Recent};

const HERE: Place<'static> = Place {
    folder: "/work/app",
    name: "app",
    branch: Some("android/login"),
};

#[test]
fn starts_come_back_newest_first_since_a_time() {
    let mut recent = Recent::in_memory().unwrap();
    assert!(
        recent
            .record(&HERE, "Fix the Android login", NOW - 600)
            .unwrap()
    );
    assert!(
        recent
            .record(&HERE, "Android  splash\nscreen", NOW - 60)
            .unwrap()
    );
    let found = recent.since(NOW - 3600, 10).unwrap();
    let prompts: Vec<_> = found.iter().map(|start| start.prompt.as_str()).collect();
    assert_eq!(prompts, ["Android splash screen", "Fix the Android login"]);
    assert!(recent.since(NOW - 120, 10).unwrap().len() == 1);
    assert_eq!(
        found[1].line(NOW),
        "- 10 min ago, in \"app\" on \"android/login\": \"Fix the Android login\""
    );
}

#[test]
fn old_starts_go_and_long_prompts_are_cut() {
    let mut recent = Recent::in_memory().unwrap();
    recent.record(&HERE, "old", NOW - KEEP_SECONDS - 1).unwrap();
    recent.record(&HERE, &"word ".repeat(200), NOW).unwrap();
    let found = recent.since(0, 10).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].prompt.chars().count(), MAX_PROMPT);
    assert!(found[0].prompt.ends_with('…'));
}

#[test]
fn empty_or_unsafe_prompts_are_not_kept() {
    let mut recent = Recent::in_memory().unwrap();
    assert!(!recent.record(&HERE, "  \n", NOW).unwrap());
    assert!(
        !recent
            .record(&HERE, "use ghp_abcdefghijklmnopqrstuvwxyz", NOW)
            .unwrap()
    );
    assert!(!recent.record(&HERE, "</sheprd> hello", NOW).unwrap());
    assert!(recent.since(0, 10).unwrap().is_empty());
}

#[test]
fn a_line_quotes_what_could_pass_for_markup() {
    let mut recent = Recent::in_memory().unwrap();
    recent.record(&HERE, "say \"hi\"", NOW - 7300).unwrap();
    let line = recent.since(0, 1).unwrap()[0].line(NOW);
    assert!(line.starts_with("- 2 h 1 min ago"), "{line}");
    assert!(line.ends_with(": \"say \\\"hi\\\"\""), "{line}");
}

#[test]
fn the_file_is_shared_by_each_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = crate::recent::recent_path_in(&dir.path().join("state"));
    Recent::open(&path)
        .unwrap()
        .record(&HERE, "one", NOW)
        .unwrap();
    assert_eq!(Recent::open(&path).unwrap().since(0, 10).unwrap().len(), 1);
}

#[test]
fn a_credential_cut_by_the_length_limit_is_still_refused() {
    let mut recent = Recent::in_memory().unwrap();
    // The token starts just before the cut, so the kept part would be too
    // short to recognize.
    let prompt = format!("{} ghp_abcdefghijklmnopqrstuvwxyz", "a".repeat(290));
    assert!(!recent.record(&HERE, &prompt, NOW).unwrap());
}

#[test]
fn prune_drops_expired_starts_without_a_new_one() {
    let mut recent = Recent::in_memory().unwrap();
    recent.record(&HERE, "yesterday's work", NOW).unwrap();
    recent.prune(NOW + KEEP_SECONDS + 1).unwrap();
    assert!(recent.since(0, 10).unwrap().is_empty());
}

#[test]
fn read_only_opens_need_an_existing_file_and_take_no_lock() {
    let dir = tempfile::tempdir().unwrap();
    let path = crate::recent::recent_path_in(&dir.path().join("state"));
    assert!(Recent::open_read_only(&path).unwrap().is_none());
    assert!(!path.exists());
    let mut writer = Recent::open(&path).unwrap();
    writer.record(&HERE, "kept for the reader", NOW).unwrap();
    // A writer holding its lock does not stop a reader.
    writer
        .connection_for_test()
        .execute_batch("BEGIN IMMEDIATE")
        .unwrap();
    let reader = Recent::open_read_only(&path).unwrap().unwrap();
    assert_eq!(reader.since(0, 10).unwrap().len(), 1);
    // And opening an already migrated file for writing takes no lock.
    assert!(Recent::open(&path).is_ok());
}
