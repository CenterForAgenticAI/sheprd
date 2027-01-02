#![allow(clippy::expect_used)]

use super::*;

#[test]
fn stat_fields_follow_the_last_parenthesis() {
    let fields = (4..=22)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    let stat = format!("123 (agent with ) parens) S {fields}\n");
    assert_eq!(
        parse_stat(&stat),
        Some(ProcessIdentity {
            parent: 4,
            group: 5,
            started: 22,
        })
    );
    assert_eq!(parse_stat("123 (truncated"), None);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn this_process_is_read_and_stable() {
    let pid = std::process::id();
    let first = local_identity(pid).expect("this process");
    assert_eq!(local_identity(pid), Some(first));
    assert!(first.started > 0);
}

#[test]
fn the_terminals_foreground_group_is_the_eighth_stat_field() {
    let stat = "123 (zsh) S 1 123 123 34816 4567 4194304 0 0 0 0\n";
    assert_eq!(parse_foreground_group(stat), Some(4567));
    // No controlling terminal.
    let stat = "123 (daemon) S 1 123 123 0 -1 4194304 0 0 0 0\n";
    assert_eq!(parse_foreground_group(stat), None);
    assert_eq!(parse_foreground_group("123 (cut"), None);
}

#[test]
fn ancestry_is_followed_past_a_parent_that_just_ended() {
    use std::cell::Cell;
    let tree = |pid| match pid {
        5 => Some(4),
        4 => Some(3),
        3 | 9 => Some(1),
        1 => Some(0),
        _ => None,
    };
    assert_eq!(descends(5, 3, tree), Some(true));
    assert_eq!(descends(9, 3, tree), Some(false));
    assert_eq!(descends(3, 3, tree), Some(false), "not its own child");
    assert_eq!(descends(7, 3, tree), None);
    // 8's parent 6 ends between the two looks, and 3 takes 8 in.
    let looks = Cell::new(0);
    let moving = |pid| match pid {
        8 => Some(if looks.replace(looks.get() + 1) == 0 {
            6
        } else {
            3
        }),
        pid => tree(pid),
    };
    assert_eq!(descends(8, 3, moving), Some(true));
    // Circles, which no kernel reports, end too.
    assert_eq!(descends(20, 3, |_| Some(20)), Some(false));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn this_process_is_listed_under_its_parent() {
    let pid = std::process::id();
    let all = local_processes();
    let (_, own) = all.iter().find(|(known, _)| *known == pid).expect("listed");
    assert_eq!(Some(*own), local_identity(pid));
    assert_eq!(descends_from(pid, own.parent), Some(true));
}
