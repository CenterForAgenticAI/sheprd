use super::*;

#[test]
fn each_tone_takes_its_own_palette_color() {
    let theme = crate::config::Theme::default();
    for (tone, expected) in [
        (Tone::Attention, theme.palette[1]),
        (Tone::Held, theme.palette[208]),
        (Tone::Merged, theme.palette[5]),
        (Tone::Muted, theme.muted),
        (Tone::Queued, theme.palette[136]),
        (Tone::Ready, theme.palette[2]),
        (Tone::Waiting, theme.palette[3]),
    ] {
        assert_eq!(tone_color(tone, &theme), theme.ink(expected), "{tone:?}");
    }
}

#[test]
fn a_badge_is_colored_by_its_tone() -> anyhow::Result<()> {
    let theme = crate::config::Theme::default();
    let mut pr = fixture()?;
    pr.state = State::Merged;
    assert_eq!(color(&pr, &theme), theme.ink(theme.palette[5]));
    Ok(())
}

#[test]
fn checkout_status_prefers_unopened_commits_past_a_merged_pr() -> anyhow::Result<()> {
    let mut cache = Cache::default();
    let now = std::time::Instant::now();
    let view = View::default();
    let input = Input {
        checkout: None,
        repo_key: Some("/repo/.git".into()),
        branch: "feature".into(),
    };
    let mut pr = fixture()?;
    pr.state = State::Merged;
    pr.head_ref_oid = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into();
    cache.seed(input.clone(), pr, now);

    let at_merged = sheprd_vcs::git::Ahead {
        commits: 2,
        head: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
    };
    assert!(matches!(
        checkout_status(&cache, &view, &input, Some(&at_merged)),
        Some(CheckoutStatus::PullRequest(found)) if found.state == State::Merged
    ));

    let past_merged = sheprd_vcs::git::Ahead {
        commits: 3,
        head: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into(),
    };
    assert!(matches!(
        checkout_status(&cache, &view, &input, Some(&past_merged)),
        Some(CheckoutStatus::Unopened(3))
    ));
    Ok(())
}

#[test]
fn a_search_names_a_pull_request_by_its_number_alone() {
    for query in ["2206", "#2206", "PR 2206", "pr#2206", " Pr #2206 "] {
        assert_eq!(number_query(query), Some("2206"), "{query}");
    }
    for query in [
        "", "#", "pr", "v2206", "22 06", "print", "2206 fix", "é2206",
    ] {
        assert_eq!(number_query(query), None, "{query}");
    }
}
