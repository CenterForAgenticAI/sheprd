//! Finds the checks in a shell command, as a tool call's title quotes it.
// i18n: migrated

use super::Check;

/// A check in a command line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) check: Check,
    /// Whether the line can only succeed when the check does: no pipe, `;`,
    /// or `||` after it swallows its exit status.
    pub(super) decides: bool,
    /// Whether nothing runs after it, so the line's failure is its own.
    pub(super) last: bool,
}

/// What stands between two commands of a line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Then {
    And,
    End,
    Or,
    Pipe,
    Sequence,
}

/// The checks `title` runs, in order. It quotes its command's first line in
/// backticks, then says how many more there are.
pub(super) fn checks(title: &str) -> Vec<Found> {
    let title = title.trim();
    let (line, cut) = match title.strip_prefix('`').and_then(|t| t.rsplit_once('`')) {
        Some((line, rest)) => (line, !rest.trim().is_empty()),
        None => (title, false),
    };
    let parts = split(line);
    let pipefail = parts.iter().any(|(part, _)| part.contains("pipefail"));
    parts
        .iter()
        .enumerate()
        .filter_map(|(index, (part, _))| {
            let words: Vec<&str> = part.split_whitespace().collect();
            let check = classify(&words)?;
            let decides = !cut
                && parts[index..].iter().all(|(_, then)| match then {
                    Then::And | Then::End => true,
                    Then::Pipe => pipefail,
                    Then::Or | Then::Sequence => false,
                });
            Some(Found {
                check,
                decides,
                last: !cut && index + 1 == parts.len(),
            })
        })
        .collect()
}

/// `line`'s commands, each with what follows it. Quoted separators are text.
fn split(line: &str) -> Vec<(String, Then)> {
    let mut parts = Vec::new();
    let mut part = String::new();
    let mut quote = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(open) = quote {
            if c == open {
                quote = None;
            }
            part.push(c);
            continue;
        }
        let then = match c {
            '\'' | '"' => {
                quote = Some(c);
                part.push(c);
                continue;
            }
            '&' if chars.next_if_eq(&'&').is_some() => Then::And,
            '|' if chars.next_if_eq(&'|').is_some() => Then::Or,
            '|' => Then::Pipe,
            ';' => Then::Sequence,
            _ => {
                part.push(c);
                continue;
            }
        };
        parts.push((std::mem::take(&mut part), then));
    }
    // A trailing separator, as in `cargo test;`, is followed by nothing.
    if part.trim().is_empty() {
        if let Some((_, then)) = parts.last_mut() {
            *then = Then::End;
        }
        return parts;
    }
    parts.push((part, Then::End));
    parts
}

/// What `words` checks, looking through what only wraps the command.
fn classify(words: &[&str]) -> Option<Check> {
    let (first, rest) = words.split_first()?;
    let program = first.rsplit('/').next().unwrap_or(first);
    // An assignment ahead of the command, as in `RUST_LOG=debug cargo test`.
    if program.contains('=') {
        return classify(rest);
    }
    // i18n: data
    match program {
        "time" | "nice" | "command" | "exec" | "npx" | "bunx" | "env" => classify(rest),
        // `sheprd chat rail run --name Tests -- cargo test`
        "sheprd" | "herdr-gpui" => {
            let at = rest.iter().position(|word| *word == "--")?;
            classify(&rest[at + 1..])
        }
        "cargo" => match *rest.iter().find(|word| !word.starts_with('+'))? {
            "test" | "nextest" | "t" => Some(Check::Tests),
            "clippy" => Some(Check::Lint),
            "fmt" => rest.contains(&"--check").then_some(Check::Lint),
            "build" | "check" | "b" | "c" => Some(Check::Build),
            _ => None,
        },
        "just" | "make" | "npm" | "pnpm" | "yarn" | "bun" => rest
            .iter()
            .filter(|word| !word.starts_with('-') && **word != "run")
            .find_map(|word| task(word)),
        "go" | "swift" | "deno" | "dotnet" | "mix" | "gradle" | "gradlew" | "mvn" => {
            match *rest.first()? {
                "test" => Some(Check::Tests),
                "build" => Some(Check::Build),
                "vet" | "lint" => Some(Check::Lint),
                "check" => Some(Check::Checks),
                _ => None,
            }
        }
        "python" | "python3" | "uv" | "poetry" => {
            let rest = rest
                .strip_prefix(&["-m"])
                .or_else(|| rest.strip_prefix(&["run"]))?;
            classify(rest)
        }
        "pytest" | "vitest" | "jest" | "rspec" | "ctest" => Some(Check::Tests),
        "eslint" | "ruff" | "biome" | "clippy-driver" | "swiftlint" | "shellcheck" => {
            Some(Check::Lint)
        }
        "tsc" | "mypy" | "pyright" => Some(Check::Build),
        _ => None,
    }
}

/// What a repository's own task checks, by its name.
fn task(name: &str) -> Option<Check> {
    let has = |word: &str| name.split([':', '-', '_', '.']).any(|part| part == word);
    // i18n: data
    if has("test") || has("tests") {
        return Some(Check::Tests);
    }
    if has("lint") || has("clippy") {
        return Some(Check::Lint);
    }
    if has("typecheck") || has("build") {
        return Some(Check::Build);
    }
    (has("ci") || has("check") || has("verify")).then_some(Check::Checks)
}
