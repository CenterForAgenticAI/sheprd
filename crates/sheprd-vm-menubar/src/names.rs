//! Names for machines and images, checked as the person types them.

use crate::model::THIS_COMPUTER;

/// The longest name the broker takes.
const MAX_BYTES: usize = 64;

/// Why `name` cannot be used, or `None` when it can. An empty name is only
/// unfinished, so it has no message.
pub fn problem<'a>(name: &str, taken: impl IntoIterator<Item = &'a str>) -> Option<&'static str> {
    if name.is_empty() {
        return None;
    }
    if !name.starts_with(|first: char| first.is_ascii_alphanumeric()) {
        return Some("Start with a letter or a digit.");
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Some("Use letters, digits, - and _ only.");
    }
    if name.len() > MAX_BYTES {
        return Some("That name is too long.");
    }
    // Names are folders, on a disk that ignores case.
    taken
        .into_iter()
        .any(|other| other.eq_ignore_ascii_case(name))
        .then_some("That name is taken.")
}

/// `base` when nothing has it, else `base-2`, `base-3`, and on.
pub fn free(base: &str, taken: &[&str]) -> String {
    let is_free = |name: &str| problem(name, taken.iter().copied()).is_none();
    if is_free(base) {
        return base.to_owned();
    }
    // `dev-2` leads to `dev-3`, not `dev-2-2`.
    let stem = match base.rsplit_once('-') {
        Some((stem, number))
            if !stem.is_empty() && number.len() < 3 && number.parse::<u8>().is_ok() =>
        {
            stem
        }
        _ => base,
    };
    (2..=taken.len() + 2)
        .map(|number| format!("{stem}-{number}"))
        .find(|name| is_free(name))
        .unwrap_or_else(|| base.to_owned())
}

/// `a`, `a and b`, or `a, b, and 3 more`.
pub fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} and {second}"),
        [first, second, more @ ..] => format!("{first}, {second}, and {} more", more.len()),
    }
}

/// What quitting asks about: the machines called `names`, which run, and
/// which it always shuts down if they `end` with the app, and otherwise puts
/// away or leaves running. `suspends` is whether putting away suspends them.
pub fn running(names: &[String], end: bool, suspends: bool) -> String {
    let (which, are) = match names {
        [only] => (only.clone(), "is"),
        [first, second] => (format!("{first} and {second}"), "are"),
        more => (format!("{} machines", more.len()), "are"),
    };
    if end {
        let them = if names.len() == 1 { "it" } else { "them" };
        return format!("{which} {are} running. Quitting shuts {them} down first.");
    }
    if !suspends {
        return format!(
            "{which} {are} running. Machines left running keep using {THIS_COMPUTER}’s memory."
        );
    }
    format!(
        "{which} {are} running. Suspended machines carry on where they were once you resume them. Machines left running keep using {THIS_COMPUTER}’s memory."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sheprd_machine_host::Name;

    #[test]
    fn a_name_without_a_problem_is_one_the_broker_takes() {
        let long = "a".repeat(MAX_BYTES + 1);
        for name in ["dev", "Dev_2", "7-up", "-dev", "my mac", "é", "a/b", &long] {
            assert_eq!(
                problem(name, []).is_none(),
                Name::try_from(name.to_owned()).is_ok(),
                "{name}"
            );
        }
        assert_eq!(problem("", []), None);
        assert_eq!(problem("DEV", ["dev"]), Some("That name is taken."));
    }

    #[test]
    fn quitting_names_the_machines_it_asks_about() {
        let names = |names: &[&str]| {
            running(
                &names.iter().map(|n| (*n).into()).collect::<Vec<_>>(),
                false,
                true,
            )
        };
        assert!(names(&["dev"]).starts_with("dev is running."));
        assert!(names(&["dev", "qa"]).starts_with("dev and qa are running."));
        assert!(names(&["a", "b", "c"]).starts_with("3 machines are running."));
        assert_eq!(
            running(&["dev".to_owned()], true, false),
            "dev is running. Quitting shuts it down first."
        );
        let left = running(&["dev".to_owned()], false, false);
        assert!(!left.contains("uspend") && left.contains("left running"));
    }

    #[test]
    fn a_suggested_name_counts_on() {
        assert_eq!(free("dev", &[]), "dev");
        assert_eq!(free("dev", &["dev", "dev-2"]), "dev-3");
        assert_eq!(free("dev-2", &["dev", "dev-2"]), "dev-3");
        assert_eq!(free("xcode-2027", &["xcode-2027"]), "xcode-2027-2");
    }
}
