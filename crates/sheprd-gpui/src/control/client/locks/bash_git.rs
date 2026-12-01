//! Conservative Bash command classifier for repo-wide mutating Git commands.
//!
//! Used by `sheprd lock hook pre-tool-use` so concurrent tabs never race on
//! `.git/index` or commit each other's half-finished edits. Read-only commands
//! (`git status`, `git diff`, `git log`, `rg`, `cargo test`, etc.) return an
//! empty target list with zero locking overhead.

use std::path::{Path, PathBuf};

/// Lexically resolves `.` and `..` components without requiring the path to exist.
fn lexical_clean(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(component.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Walks upward from `dir` looking for `.git` (directory or file for worktrees)
/// to find the checkout root; falls back to `dir` if not inside a Git repo.
pub(crate) fn checkout_root_or_cwd(dir: &Path) -> PathBuf {
    let cleaned = lexical_clean(dir);
    let mut cursor = Some(cleaned.as_path());
    while let Some(current) = cursor {
        if current.join(".git").exists() {
            return current.to_path_buf();
        }
        cursor = current.parent();
    }
    cleaned
}

/// Inspects a shell command string executed in `cwd` and returns the checkout
/// root(s) that must be locked before running any mutating Git subcommand.
pub(crate) fn classify_bash_git_write(command: &str, cwd: &Path) -> Vec<PathBuf> {
    let mut targets = Vec::new();
    for segment in split_shell_segments(command) {
        if let Some(target_dir) = classify_simple_command(&segment, cwd) {
            let root = checkout_root_or_cwd(&target_dir);
            if !targets.contains(&root) {
                targets.push(root);
            }
        }
    }
    targets
}

/// Splits a shell string into simple command token lists across `&&`, `||`,
/// `;`, `|`, and newlines while respecting single quotes, double quotes, and
/// backslash escapes.
fn split_shell_segments(input: &str) -> Vec<Vec<String>> {
    let mut segments = Vec::new();
    let mut current_tokens: Vec<String> = Vec::new();
    let mut token = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut chars = input.chars().peekable();

    let flush_token = |token: &mut String, tokens: &mut Vec<String>| {
        if !token.is_empty() {
            tokens.push(std::mem::take(token));
        }
    };
    let flush_segment =
        |token: &mut String, tokens: &mut Vec<String>, segments: &mut Vec<Vec<String>>| {
            flush_token(token, tokens);
            if !tokens.is_empty() {
                segments.push(std::mem::take(tokens));
            }
        };

    while let Some(ch) = chars.next() {
        if escaped {
            token.push(ch);
            escaped = false;
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                token.push(ch);
            }
            continue;
        }
        if in_double {
            match ch {
                '"' => in_double = false,
                '\\' => escaped = true,
                _ => token.push(ch),
            }
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '\'' => in_single = true,
            '"' => in_double = true,
            '#' if token.is_empty() => {
                // Skip shell comment until newline.
                for next in chars.by_ref() {
                    if next == '\n' {
                        flush_segment(&mut token, &mut current_tokens, &mut segments);
                        break;
                    }
                }
            }
            ';' | '\n' => flush_segment(&mut token, &mut current_tokens, &mut segments),
            '&' => {
                if chars.peek() == Some(&'&') {
                    chars.next();
                }
                flush_segment(&mut token, &mut current_tokens, &mut segments);
            }
            '|' => {
                if chars.peek() == Some(&'|') {
                    chars.next();
                }
                flush_segment(&mut token, &mut current_tokens, &mut segments);
            }
            '(' | ')' => flush_segment(&mut token, &mut current_tokens, &mut segments),
            c if c.is_ascii_whitespace() => flush_token(&mut token, &mut current_tokens),
            other => token.push(other),
        }
    }
    flush_segment(&mut token, &mut current_tokens, &mut segments);
    segments
}

fn is_env_assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.chars().next().is_some_and(|c| c.is_ascii_digit())
}

fn is_git_binary(word: &str) -> bool {
    let base = Path::new(word)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(word);
    base.eq_ignore_ascii_case("git") || base.eq_ignore_ascii_case("git.exe")
}

fn classify_simple_command(tokens: &[String], cwd: &Path) -> Option<PathBuf> {
    let mut i = 0;
    // Skip leading env assignments and wrapper prefixes (`env`, `command`, `time`).
    while i < tokens.len() {
        let word = tokens[i].as_str();
        if is_env_assignment(word) || matches!(word, "command" | "time" | "noglob") {
            i += 1;
            continue;
        }
        if word == "env" {
            i += 1;
            while i < tokens.len() {
                let next = tokens[i].as_str();
                if next.starts_with('-') || is_env_assignment(next) {
                    i += 1;
                } else {
                    break;
                }
            }
            continue;
        }
        break;
    }

    let bin = tokens.get(i)?.as_str();
    if !is_git_binary(bin) {
        return None;
    }
    i += 1;

    // Parse Git global options before the subcommand.
    let mut target_dir = cwd.to_path_buf();
    while i < tokens.len() {
        let opt = tokens[i].as_str();
        if opt == "-C" {
            if let Some(dir) = tokens.get(i + 1) {
                let next_path = Path::new(dir);
                target_dir = if next_path.is_absolute() {
                    next_path.to_path_buf()
                } else {
                    target_dir.join(next_path)
                };
                i += 2;
                continue;
            }
            return None;
        }
        if let Some(dir) = opt.strip_prefix("-C")
            && !dir.is_empty()
        {
            let next_path = Path::new(dir);
            target_dir = if next_path.is_absolute() {
                next_path.to_path_buf()
            } else {
                target_dir.join(next_path)
            };
            i += 1;
            continue;
        }
        if matches!(
            opt,
            "-c" | "--git-dir" | "--work-tree" | "--namespace" | "--config-env"
        ) {
            i += 2;
            continue;
        }
        if opt.starts_with('-') {
            i += 1;
            continue;
        }
        break;
    }

    let subcommand = tokens.get(i)?.as_str();
    let rest = &tokens[i + 1..];
    if is_mutating_git_subcommand(subcommand, rest) {
        Some(target_dir)
    } else {
        None
    }
}

fn is_mutating_git_subcommand(subcommand: &str, rest: &[String]) -> bool {
    match subcommand {
        "add" | "am" | "apply" | "checkout" | "cherry-pick" | "clean" | "commit" | "merge"
        | "mv" | "pull" | "rebase" | "reset" | "restore" | "revert" | "rm" | "switch" => true,
        "stash" => !matches!(rest.first().map(String::as_str), Some("list" | "show")),
        "branch" => rest.iter().any(|arg| {
            matches!(
                arg.as_str(),
                "-d" | "-D" | "--delete" | "-m" | "-M" | "--move" | "-c" | "-C" | "--copy"
            )
        }),
        _ => false,
    }
}
