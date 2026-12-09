use super::*;
use crate::worktree_rail::{
    Error as StoreError, fingerprint_in, list_in, prune_runs_in, remove_in, resolve_worktree_root,
    upsert_in,
};
use std::fs;
use tempfile::TempDir;

fn entry(id: &str, title: &str, source: RailSource) -> WorktreeRailPanel {
    WorktreeRailPanel {
        panel: RailPanel {
            id: id.to_owned(),
            title: title.to_owned(),
            icon: None,
            badge: Some(RailBadge {
                text: "active".to_owned(),
                tone: RailTone::Accent,
            }),
            pinned: false,
            below_header: Some(RailProgress {
                label: Some("Scanning".to_owned()),
                value: Some(1),
                max: 3,
                tone: RailTone::Accent,
                ..RailProgress::default()
            }),
            body: vec![RailComponent::Text {
                text: "Worktree check".to_owned(),
                tone: RailTone::Normal,
                bold: false,
                mono: false,
            }],
        },
        source,
        owner: Some("security-check".to_owned()),
        run_id: Some(42),
        updated_at: Some(1_700_000_000),
    }
}

#[test]
fn resolve_worktree_root_finds_git_dir_and_linked_worktree_file() {
    let dir = TempDir::new().unwrap();
    let repo = dir.path().join("repo");
    let nested = repo.join("crates").join("app");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::create_dir_all(&nested).unwrap();

    let expected = fs::canonicalize(&repo).unwrap();
    assert_eq!(resolve_worktree_root(&repo), expected);
    assert_eq!(resolve_worktree_root(&nested), expected);

    let wt = dir.path().join("wt-1");
    let wt_sub = wt.join("src");
    fs::create_dir_all(&wt_sub).unwrap();
    fs::write(wt.join(".git"), "gitdir: ../repo/.git/worktrees/wt-1\n").unwrap();

    let expected_wt = fs::canonicalize(&wt).unwrap();
    assert_eq!(resolve_worktree_root(&wt_sub), expected_wt);
}

#[test]
fn worktree_store_upserts_lists_detects_changes_and_removes() {
    let dir = TempDir::new().unwrap();
    let base = dir.path().join("store");
    let wt = dir.path().join("wt");
    fs::create_dir_all(&wt).unwrap();

    assert!(list_in(&base, &wt).unwrap().is_empty());
    let fp0 = fingerprint_in(&base, &wt);

    let findings = entry("findings", "Findings", RailSource::Agent);
    let mut progress = entry("progress", "Security Check", RailSource::Automation);
    progress.panel.pinned = true;

    upsert_in(&base, &wt, &findings).unwrap();
    let fp1 = fingerprint_in(&base, &wt);
    assert_ne!(fp0, fp1);

    upsert_in(&base, &wt, &progress).unwrap();
    let fp2 = fingerprint_in(&base, &wt);
    assert_ne!(fp1, fp2);

    // Pinned automation panel sorts before unpinned agent panel.
    let listed = list_in(&base, &wt).unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].panel.id, "progress");
    assert_eq!(listed[1].panel.id, "findings");

    // Replacing a panel with the same serialized byte length still changes fingerprint.
    let mut updated = progress.clone();
    updated.panel.below_header.as_mut().unwrap().value = Some(2);
    upsert_in(&base, &wt, &updated).unwrap();
    let fp3 = fingerprint_in(&base, &wt);
    assert_ne!(fp2, fp3);
    assert_eq!(
        list_in(&base, &wt).unwrap()[0]
            .panel
            .below_header
            .as_ref()
            .unwrap()
            .value,
        Some(2)
    );

    assert!(remove_in(&base, &wt, "progress").unwrap());
    assert!(!remove_in(&base, &wt, "progress").unwrap());
    assert_eq!(list_in(&base, &wt).unwrap().len(), 1);
}

#[test]
fn worktree_store_enforces_limit_and_prunes_interrupted_runs() {
    let dir = TempDir::new().unwrap();
    let base = dir.path().join("store");
    let wt = dir.path().join("wt");
    fs::create_dir_all(&wt).unwrap();

    for idx in 0..MAX_WORKTREE_RAIL_PANELS {
        let mut panel = entry(
            &format!("automation-run-{idx}"),
            &format!("Run {idx}"),
            RailSource::Automation,
        );
        panel.run_id = Some(idx as i64);
        upsert_in(&base, &wt, &panel).unwrap();
    }
    let overflow = entry("extra", "Extra", RailSource::Agent);
    assert!(matches!(
        upsert_in(&base, &wt, &overflow),
        Err(StoreError::Limit)
    ));

    // Pruning run_id 0 and 1 removes only matching prefixed panels.
    prune_runs_in(&base, &[0, 1], "automation-run-");
    let remaining: Vec<String> = list_in(&base, &wt)
        .unwrap()
        .into_iter()
        .map(|entry| entry.panel.id)
        .collect();
    assert_eq!(remaining.len(), MAX_WORKTREE_RAIL_PANELS - 2);
    assert!(!remaining.contains(&"automation-run-0".to_owned()));
    assert!(!remaining.contains(&"automation-run-1".to_owned()));
}

#[test]
fn transcript_applies_worktree_rail_panels_change_and_rejects_overflow() {
    let mut transcript = Transcript::new("Claude");
    let panels = vec![entry("sec", "Security", RailSource::Automation)];
    transcript
        .apply(&Change::WorktreeRailPanels {
            panels: panels.clone(),
        })
        .unwrap();
    assert_eq!(transcript.worktree_rail_panels, panels);

    let too_many: Vec<_> = (0..=MAX_WORKTREE_RAIL_PANELS)
        .map(|idx| entry(&format!("p-{idx}"), "P", RailSource::Agent))
        .collect();
    let err = transcript.apply(&Change::WorktreeRailPanels { panels: too_many });
    assert!(matches!(err, Err(Error::RailPanelLimit)));

    let cmd = Command::UpsertWorktreeRailPanel {
        panel: Box::new(entry("sec", "Security", RailSource::Agent)),
    };
    let json = serde_json::to_string(&cmd).unwrap();
    let decoded: Command = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, cmd);
}

#[test]
fn concurrent_upserts_enforce_max_worktree_panel_limit() {
    let dir = TempDir::new().unwrap();
    let base = dir.path().join("store");
    let wt = dir.path().join("wt");
    fs::create_dir_all(&wt).unwrap();

    for idx in 0..(MAX_WORKTREE_RAIL_PANELS - 1) {
        let panel = entry(&format!("base-{idx}"), "Base", RailSource::Agent);
        upsert_in(&base, &wt, &panel).unwrap();
    }

    let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
    let mut handles = Vec::new();
    for idx in 0..4 {
        let base = base.clone();
        let wt = wt.clone();
        let barrier = std::sync::Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            let panel = entry(&format!("racer-{idx}"), "Racer", RailSource::Agent);
            barrier.wait();
            upsert_in(&base, &wt, &panel)
        }));
    }

    let mut ok_count = 0usize;
    let mut limit_count = 0usize;
    for handle in handles {
        match handle.join().unwrap() {
            Ok(()) => ok_count += 1,
            Err(StoreError::Limit) => limit_count += 1,
            Err(other) => panic!("unexpected upsert error: {other}"),
        }
    }
    assert_eq!(ok_count, 1);
    assert_eq!(limit_count, 3);
    assert_eq!(list_in(&base, &wt).unwrap().len(), MAX_WORKTREE_RAIL_PANELS);
}
