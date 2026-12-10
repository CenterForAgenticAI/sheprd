//! What a test runner's output says so far: how many tests there are, how
//! many passed, failed, or were skipped, and which failed. Reads the usual
//! runners' lines (cargo test, cargo-nextest, pytest, swift test, go test,
//! Gradle, Jest, and Vitest) and ignores every other line. It only counts:
//! whether the command succeeded is its exit status's to say.

use regex::Regex;
use std::{collections::BTreeSet, sync::LazyLock};

/// Failed tests kept by name; the rest are only counted.
pub(super) const MAX_FAILURES: usize = 12;
/// Characters of a line that are read; a runner's own lines are shorter.
const MAX_LINE: usize = 2048;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Outcome {
    Passed,
    Failed,
    Skipped,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Progress {
    /// Tests the runner said it would run, when it did.
    pub(super) total: Option<u64>,
    pub(super) passed: u64,
    pub(super) failed: u64,
    pub(super) skipped: u64,
    /// How far along the runner says it is, when it gives no counts.
    pub(super) percent: Option<u8>,
    /// The test that finished last.
    pub(super) latest: Option<String>,
    pub(super) failures: BTreeSet<String>,
    /// The runner printed its summary, after which it repeats its failures.
    summarized: bool,
    /// Within pytest's list of failures, the only place it names them unless
    /// it is verbose.
    naming: bool,
}

/// A pattern of this file; one that does not compile matches nothing, which
/// the tests below catch.
fn pattern(text: &str) -> Option<Regex> {
    Regex::new(text).ok()
}

macro_rules! patterns {
    ($($name:ident = $text:literal;)*) => {
        $(static $name: LazyLock<Option<Regex>> = LazyLock::new(|| pattern($text));)*
    };
}

patterns! {
    ANSI = r"\x1b\[[0-9;?]*[ -/]*[@-~]";
    // cargo test
    CARGO_START = r"^running (\d+) tests?$";
    CARGO_TEST = r"^test (.+?) \.\.\. (ok|FAILED|ignored)\b";
    // cargo-nextest
    NEXTEST_START = r"^\s*Starting (\d+) tests? across "; // i18n: data
    NEXTEST_TEST = r"^\s*(PASS|LEAK|FLAKY \S+|SLOW-PASS|FAIL|LEAK-FAIL|TIMEOUT|ABORT|SIG[A-Z0-9]+) \[[^\]]*\]\s+(?:\(\s*\d+/\d+\)\s+)?(\S.*)$";
    NEXTEST_END = r"^\s*Summary \["; // i18n: data
    // pytest
    PYTEST_START = r"^collected (\d+) items?(?: / (\d+) deselected)?";
    PYTEST_TEST = r"^(\S+::.+?) (PASSED|FAILED|ERROR|SKIPPED|XFAIL|XPASS)\b";
    PYTEST_XDIST = r"^\[gw\d+\] \[\s*\d+%\] (PASSED|FAILED|ERROR|SKIPPED|XFAIL|XPASS) (\S.*)$";
    PYTEST_DOTS = r"^(?:\S+\.py )?([.FEsxX]+)\s+\[\s*(\d+)%\]$";
    PYTEST_NAMES = r"^=+ short test summary info =+$"; // i18n: data
    PYTEST_FAILED = r"^(?:FAILED|ERROR) (\S.*?)(?: - .*)?$";
    PYTEST_END = r"^=+ (?:FAILURES|ERRORS|short test summary info|.* in [\d.]+s.*) =+$"; // i18n: data
    // swift test: XCTest, then Swift Testing
    XCTEST = r"^Test Case '(.+?)' (passed|failed|skipped) \("; // i18n: data
    SWIFT_TEST = r"^\S+\s+Test (.+?) (passed|failed) after "; // i18n: data
    SWIFT_SKIP = r"^\S+\s+Test (.+?) skipped"; // i18n: data
    // go test -v
    GO_TEST = r"^\s*--- (PASS|FAIL|SKIP): (\S+)";
    // Gradle
    GRADLE_TEST = r"^(\S.* > .+?) (PASSED|FAILED|SKIPPED)$";
    // Jest and Vitest
    JS_TEST = r"^\s+([✓✔✕✗×○↓]) (\S.*?)(?: \(?\d+(?:\.\d+)? ?m?s\)?)?$";
}

fn captures<'line>(
    pattern: &LazyLock<Option<Regex>>,
    line: &'line str,
) -> Option<regex::Captures<'line>> {
    pattern.as_ref()?.captures(line)
}

impl Progress {
    /// Takes in one line of output, without its line ending.
    pub(super) fn read(&mut self, line: &str) {
        let line: String = line.chars().take(MAX_LINE).collect();
        let line = match ANSI.as_ref() {
            Some(ansi) => ansi.replace_all(&line, ""),
            None => line.as_str().into(),
        };
        let line = line.trim_end();
        if let Some(found) = captures(&CARGO_START, line)
            .or_else(|| captures(&NEXTEST_START, line))
            .or_else(|| captures(&PYTEST_START, line))
        {
            let number = |at| {
                found
                    .get(at)
                    .and_then(|number| number.as_str().parse::<u64>().ok())
            };
            // Each test binary and doctest announces its own.
            let count = number(1)
                .unwrap_or(0)
                .saturating_sub(number(2).unwrap_or(0));
            self.total = Some(self.total.unwrap_or(0).saturating_add(count));
            self.summarized = false;
            self.naming = false;
            return;
        }
        if captures(&NEXTEST_END, line).is_some() || captures(&PYTEST_END, line).is_some() {
            self.summarized = true;
            self.naming = captures(&PYTEST_NAMES, line).is_some();
            return;
        }
        if self.summarized {
            if self.naming
                && let Some(found) = captures(&PYTEST_FAILED, line)
            {
                // Counted already, from its mark or its own line.
                self.name_failure(&found[1]);
            }
            return;
        }
        if let Some(found) = captures(&PYTEST_DOTS, line) {
            for mark in found[1].chars() {
                match mark {
                    'F' | 'E' => self.failed += 1,
                    's' => self.skipped += 1,
                    _ => self.passed += 1,
                }
            }
            self.percent = found[2].parse().ok();
        } else if let Some((name, outcome)) = finished(line) {
            self.finish(name, outcome);
        }
    }

    fn finish(&mut self, name: &str, outcome: Outcome) {
        match outcome {
            Outcome::Passed => self.passed += 1,
            Outcome::Skipped => self.skipped += 1,
            Outcome::Failed => {
                self.failed += 1;
                self.name_failure(name);
            }
        }
        self.latest = Some(name.to_owned());
    }

    fn name_failure(&mut self, name: &str) {
        if self.failures.len() < MAX_FAILURES {
            self.failures.insert(name.to_owned());
        }
    }

    /// Tests that finished, whatever came of them.
    pub(super) fn done(&self) -> u64 {
        self.passed + self.failed + self.skipped
    }

    /// How far along the run is, out of 100; `None` when nothing says.
    pub(super) fn share(&self) -> Option<u8> {
        let counted = self.total.filter(|total| *total > 0).map(|total| {
            let share = self.done().min(total).saturating_mul(100) / total;
            u8::try_from(share).unwrap_or(100)
        });
        counted.or(self.percent.map(|percent| percent.min(100)))
    }
}

/// The test `line` says finished, and how.
fn finished(line: &str) -> Option<(&str, Outcome)> {
    // Each runner's pattern, and which group holds the name and the outcome.
    let runners = [
        (&CARGO_TEST, 1, 2),
        (&NEXTEST_TEST, 2, 1),
        (&PYTEST_TEST, 1, 2),
        (&PYTEST_XDIST, 2, 1),
        (&XCTEST, 1, 2),
        (&SWIFT_TEST, 1, 2),
        (&GO_TEST, 2, 1),
        (&GRADLE_TEST, 1, 2),
        (&JS_TEST, 2, 1),
    ];
    for (runner, name, outcome) in runners {
        if let Some(found) = captures(runner, line)
            && let (Some(name), Some(word)) = (found.get(name), found.get(outcome))
        {
            return Some((name.as_str(), self::outcome(word.as_str())));
        }
    }
    let skipped = captures(&SWIFT_SKIP, line)?.get(1)?;
    Some((skipped.as_str(), Outcome::Skipped))
}

/// What a runner's word or mark for a result means; a word this does not
/// know is one of nextest's signals.
fn outcome(word: &str) -> Outcome {
    match word {
        "ok" | "PASS" | "LEAK" | "SLOW-PASS" | "PASSED" | "XFAIL" | "XPASS" | "passed" | "✓"
        | "✔" => Outcome::Passed,
        "ignored" | "SKIPPED" | "SKIP" | "skipped" | "○" | "↓" => Outcome::Skipped,
        word if word.starts_with("FLAKY") => Outcome::Passed,
        _ => Outcome::Failed,
    }
}
