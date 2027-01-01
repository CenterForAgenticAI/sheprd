use super::*;
use sheprd_chat_protocol::{EntryKind, outline};

fn rows<'a>(
    older: impl Iterator<Item = &'a OutlineTurn>,
    entries: &[Entry],
    gap: Option<OutlineGap>,
) -> (Vec<Turn>, usize) {
    let loaded = outline::turns(entries);
    let mut all: Vec<_> = older.collect();
    all.extend(&loaded);
    super::turns(all.into_iter(), entries, gap, true)
}

/// The turns of a conversation loaded whole.
fn turns(entries: &[Entry]) -> Vec<Turn> {
    rows(std::iter::empty(), entries, None).0
}

fn user(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            guest: None,
            text: text.into(),
            files: 0,
            note: None,
        },
    }
}

fn agent(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Agent { text: text.into() },
    }
}

fn entries() -> Vec<Entry> {
    vec![
        agent(0, "Hello."),
        user(1, "first\nsecond line"),
        agent(2, "The   first\nreply."),
        agent(3, "More."),
        user(4, "again"),
    ]
}

#[test]
fn each_prompt_is_a_turn() {
    let turns = turns(&entries());
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].entry, EntryId(1));
    assert_eq!(turns[0].index, Some(1));
    assert_eq!(turns[0].label, "first second line");
    assert_eq!(turns[1].index, Some(4));
}

#[test]
fn a_long_prompt_is_cut_and_its_attachments_left_out() {
    let long = "word ".repeat(400);
    let files = Entry {
        id: EntryId(9),
        kind: EntryKind::User {
            guest: None,
            text: format!("look\n{}a.png", sheprd_chat_protocol::ATTACHED),
            files: 1,
            note: None,
        },
    };
    let turns = turns(&[user(1, &long), files]);
    assert!(turns[0].label.chars().count() <= MAX_CHARS);
    assert!(turns[0].label.ends_with("word…"), "{}", turns[0].label);
    assert_eq!(turns[1].label, "look");
}

#[test]
fn wide_characters_stay_under_the_timeline_s_limit() {
    let prompt = OutlineTurn {
        personal: Some(true),
        id: EntryId(1),
        label: "\u{1F600}".repeat(400),
        summary: String::new(),
    };
    let (turns, _) = rows([&prompt].into_iter(), &[], None);
    let label = &turns[0].label;
    assert!(label.len() <= MAX_BYTES, "{}", label.len());
    assert!(label.ends_with("\u{1F600}…"), "{label}");
    // Exactly what fits is whole.
    assert_eq!(line(&"a".repeat(MAX_CHARS)), "a".repeat(MAX_CHARS));
    let cut = line(&"a".repeat(MAX_CHARS + 1));
    assert_eq!(cut, format!("{}…", "a".repeat(MAX_CHARS - 1)));
}

#[test]
fn a_prompt_of_attachments_alone_is_named_by_them() {
    let files = Entry {
        id: EntryId(1),
        kind: EntryKind::User {
            guest: None,
            text: format!("{}a.png", sheprd_chat_protocol::ATTACHED),
            files: 1,
            note: None,
        },
    };
    assert!(turns(&[files])[0].label.ends_with("a.png"));
}

#[test]
fn the_turn_read_is_the_last_prompt_at_or_above_the_top() {
    let turns = turns(&entries());
    assert_eq!(reading(&turns, 0, false).unwrap().index, Some(1));
    assert_eq!(reading(&turns, 3, false).unwrap().index, Some(1));
    assert_eq!(reading(&turns, 4, false).unwrap().index, Some(4));
    // Following the end: the latest, wherever the top is.
    assert_eq!(reading(&turns, 0, true).unwrap().index, Some(4));
    assert!(reading(&[], 0, false).is_none());
}

#[test]
fn the_ticks_stack_tightly_in_the_gutter_s_middle() {
    let placed = |count, height| {
        let stack = stack(count, height);
        (stack.top, stack.height, stack.spacing)
    };
    // Ten ticks: 10 x 14 + 40 points, centered in 600.
    assert_eq!(placed(10, 600.), (210., 180., 14.));
    // Three would leave no room for a card: as tall as one needs.
    assert_eq!(placed(3, 600.), (252., 96., 14.));
    // More sit closer together: 40 x 8 + 40 points.
    assert_eq!(placed(40, 600.), (120., 360., 8.));
    // More than fit at the closest: the rest scrolls, the gutter never full.
    assert_eq!(placed(1000, 600.), (120., 360., MIN_SPACING));
    // A gutter shorter than a card is all there is.
    assert_eq!(placed(40, 60.), (0., 60., MIN_SPACING));
}

#[test]
fn the_box_fits_a_whole_card_without_moving_the_ticks() {
    // Three ticks in 600: the stack's 96 points grow to the card's 178.
    assert_eq!(card_box(stack(3, 600.), 600.), (211., 178., 61.));
    // Tall enough already.
    assert_eq!(card_box(stack(40, 600.), 600.), (120., 360., 20.));
    // No taller than the gutter.
    assert_eq!(card_box(stack(3, 100.), 100.), (0., 100., 22.));
    for height in [60., 333.3, 777.5] {
        for count in 1..200 {
            let stack = stack(count, height);
            let (top, tall, inset) = card_box(stack, height);
            assert!(top >= 0. && top + tall <= height + 1.);
            // As many ticks fit as in the stack alone.
            assert_eq!(tall - 2. * inset, stack.height.floor() - MARGINS);
        }
    }
}

#[test]
fn packing_ticks_closer_hides_none_until_the_closest() {
    for height in [400., 777.5, 1000.] {
        let mut last = SPACING;
        for count in 1..200 {
            let stack = stack(count, height);
            assert!(stack.height <= (height * MAX_SHARE).max(MIN_HEIGHT));
            assert!(stack.spacing <= last, "{count} in {height}");
            last = stack.spacing;
            // As both the turns mod and the ruler count what fits.
            let fit = ((stack.height.floor() - MARGINS) / stack.spacing).floor() as usize;
            assert!(
                fit >= count || stack.spacing == MIN_SPACING,
                "{fit} of {count} in {height}"
            );
        }
    }
}

#[test]
fn the_gutter_is_what_the_column_leaves_on_its_left() {
    assert_eq!(gutter(1200., 800), 200.);
    // Too little room, or no limit: the column narrows to leave the ruler.
    assert_eq!(gutter(850., 800), MIN_GUTTER);
    assert_eq!(gutter(600., 800), MIN_GUTTER);
    assert_eq!(gutter(1200., 0), MIN_GUTTER);
}

#[test]
fn prompts_not_loaded_come_first_and_count() {
    let older = [1, 5].map(|id| OutlineTurn {
        personal: Some(true),
        id: EntryId(id),
        label: format!("old {id}"),
        summary: "Done.".into(),
    });
    let (turns, total) = rows(older.iter(), &[agent(8, "tail"), user(9, "new")], None);
    assert_eq!(total, 3);
    assert_eq!(
        turns
            .iter()
            .map(|turn| (turn.number, turn.entry.0, turn.index))
            .collect::<Vec<_>>(),
        [(1, 1, None), (2, 5, None), (3, 9, Some(1))]
    );
    // The top row belongs to the last prompt not loaded.
    assert_eq!(reading(&turns, 0, false).unwrap().entry, EntryId(5));
    assert_eq!(reading(&turns, 1, false).unwrap().entry, EntryId(9));
}

#[test]
fn past_the_cap_a_marker_stands_for_those_between_the_first_and_the_newest() {
    let entries: Vec<Entry> = (1..=MAX_TURNS as u64 + 5).map(|id| user(id, "q")).collect();
    let (turns, total) = rows(std::iter::empty(), &entries, None);
    assert_eq!(total, MAX_TURNS + 5);
    assert_eq!(turns.len(), MAX_TURNS + 1);
    assert_eq!(
        turns[1].hidden,
        Some(Hidden {
            prompts: Some(5),
            deleted: false
        })
    );
    // It goes to the newest of them, and is marked while any is read.
    assert_eq!(turns[1].entry, EntryId(6));
    for row in 1..=5 {
        assert_eq!(reading(&turns, row, false), Some(&turns[1]));
    }
    assert_eq!(reading(&turns, 0, false), Some(&turns[0]));
    assert_eq!(reading(&turns, 6, false), Some(&turns[2]));
    assert_eq!((turns[0].number, turns[2].number), (1, 7));
    assert_eq!(turns.last().unwrap().number, total);
}

#[test]
fn deleted_prompts_count_in_the_numbers_and_show_as_a_marker() {
    let entries = [user(1, "first"), agent(2, "yes"), user(40, "later")];
    let gap = |deleted| {
        Some(OutlineGap {
            after: EntryId(1),
            deleted,
            unnamed: 0,
        })
    };
    let (turns, total) = rows(std::iter::empty(), &entries, gap(Some(7)));
    assert_eq!(total, 9);
    assert_eq!(
        turns.iter().map(|turn| turn.number).collect::<Vec<_>>(),
        [1, 0, 9]
    );
    assert_eq!(turns[1].hidden.unwrap().prompts, Some(7));
    // The first reply is the first prompt's, not the marker's.
    assert_eq!(reading(&turns, 1, false), Some(&turns[0]));
    // Not counted, by an older program.
    let (turns, _) = rows(std::iter::empty(), &entries, gap(None));
    assert_eq!(turns[1].hidden.unwrap().prompts, None);
}

#[test]
fn non_personal_prompts_after_the_first_are_hidden_while_the_first_stays() {
    let update = format!(
        "{}\n\nacme/app#7 (https://github.com/acme/app/pull/7):\n- A check passed.",
        sheprd_chat_protocol::Automatic::PullRequests.header()
    );
    let entries = [
        user(1, "first"),
        user(2, &update),
        agent(3, "Automatic reply"),
        user(4, "again"),
        user(5, &update),
    ];
    for split in [0, 3] {
        let older = outline::turns(&entries[..split]);
        let (rows, total) = rows(older.iter(), &entries[split..], None);
        assert_eq!((rows.len(), total), (2, 2));
        assert_eq!(rows[0].entry, EntryId(1));
        assert!(rows[0].personal);
        assert_eq!((rows[1].entry, rows[1].number), (EntryId(4), 2));
        assert!(rows[1].personal);
        assert_eq!(reading(&rows, 0, true), Some(&rows[1]));
    }
    // When the conversation itself starts with an automated prompt, keep it at
    // the top as a non-personal tick and keep personal numbering separate.
    let (only_auto, total) = rows(std::iter::empty(), &entries[1..3], None);
    assert_eq!((only_auto.len(), total), (1, 0));
    assert_eq!(only_auto[0].entry, EntryId(2));
    assert!(!only_auto[0].personal);
    assert_eq!(only_auto[0].number, 0);

    let (auto_then_me, total) = rows(std::iter::empty(), &entries[1..], None);
    assert_eq!((auto_then_me.len(), total), (2, 1));
    assert_eq!(
        (
            auto_then_me[0].entry,
            auto_then_me[0].personal,
            auto_then_me[0].number
        ),
        (EntryId(2), false, 0)
    );
    assert_eq!(
        (
            auto_then_me[1].entry,
            auto_then_me[1].personal,
            auto_then_me[1].number
        ),
        (EntryId(4), true, 1)
    );
}

#[test]
fn a_non_personal_first_prompt_stays_above_the_gap_marker() {
    let first = OutlineTurn {
        id: EntryId(1),
        label: "guest".into(),
        summary: String::new(),
        personal: Some(false),
    };
    let gap = Some(OutlineGap {
        after: first.id,
        deleted: Some(2),
        unnamed: 3,
    });
    let (ticks, total) = rows([&first].into_iter(), &[user(20, "mine")], gap);
    assert_eq!(total, 6);
    assert_eq!(ticks.len(), 3);
    assert_eq!(
        (ticks[0].entry, ticks[0].personal, ticks[0].number),
        (EntryId(1), false, 0)
    );
    assert_eq!(ticks[1].entry, EntryId(2));
    assert_eq!(ticks[1].hidden.unwrap().prompts, Some(5));
    assert_eq!(
        (ticks[2].entry, ticks[2].personal, ticks[2].number),
        (EntryId(20), true, 6)
    );
    let (ticks, total) = rows([&first].into_iter(), &[], gap);
    assert_eq!((ticks.len(), total), (2, 5));
    assert_eq!((ticks[0].entry, ticks[0].personal), (EntryId(1), false));
    assert!(ticks[1].hidden.is_some());
}

#[test]
fn a_plain_parent_brief_stays_marked_non_personal_when_paged_back() {
    use crate::chat::outline::Outline;
    use sheprd_chat_protocol::{Brief, Transcript};
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![user(1, "Review this"), agent(2, "Done"), user(3, "Thanks")];
    transcript.briefs.push(Brief {
        entry: EntryId(1),
        from: None,
    });
    let mut history = Outline::default();
    for paged in [false, true] {
        if paged {
            history.keep(&transcript, EntryId(3));
            assert!(
                !history
                    .before(Some(EntryId(3)))
                    .next()
                    .unwrap()
                    .is_personal()
            );
            transcript.briefs.clear();
        }
        let loaded = history.loaded(&transcript, &transcript.entries);
        let (ticks, total) = super::turns(loaded.iter(), &transcript.entries, None, true);
        assert_eq!((ticks.len(), total), (2, 1));
        assert_eq!(
            (ticks[0].entry, ticks[0].personal, ticks[0].number),
            (EntryId(1), false, 0)
        );
        assert_eq!(
            (ticks[1].entry, ticks[1].personal, ticks[1].number),
            (EntryId(3), true, 1)
        );
    }
}

#[test]
fn a_later_automatic_update_is_not_treated_as_first_while_history_is_unknown() {
    let update = format!(
        "{}\n\nacme/app#7 (https://github.com/acme/app/pull/7):\n- A check passed.",
        sheprd_chat_protocol::Automatic::PullRequests.header()
    );
    let entries = [user(100, &update), agent(101, "Reply"), user(102, "mine")];
    let loaded = outline::turns(&entries);
    let (ticks, total) = super::turns(loaded.iter(), &entries, None, false);
    assert_eq!((ticks.len(), total), (1, 1));
    assert_eq!(
        (ticks[0].entry, ticks[0].personal, ticks[0].number),
        (EntryId(102), true, 1)
    );
    let (only_update, total) = super::turns(loaded[..1].iter(), &entries[..2], None, false);
    assert_eq!((only_update.len(), total), (0, 0));
}
