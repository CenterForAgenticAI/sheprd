//! Conservative Bash command classifier for repo-wide mutating Git commands.
//!
//! Used by `sheprd lock hook pre-tool-use` so concurrent tabs never race on
//! `.git/index` or commit each other's half-finished edits. Tracks working
//! directory changes across shell segments (`cd`, `pushd`, `popd`, subshells,
//! `git -C`, `--work-tree`, `--git-dir`, `GIT_WORK_TREE`, `GIT_DIR`) and
//! refuses mutating Git commands whose target checkout cannot be resolved
//! safely. Read-only commands (`git status`, `git diff`, `git log`, `rg`,
//! `cargo test`, etc.) return an empty target list with zero locking overhead.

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

#[derive(Clone, Debug)]
struct ShellToken {
    text: String,
    /// True when the token contains unquoted/double-quoted shell expansions
    /// (`$`, `` ` ``, globs, or `~`) that cannot be resolved statically.
    dynamic: bool,
}

#[derive(Clone, Debug)]
enum ShellItem {
    Command(Vec<ShellToken>),
    And,
    Or,
    Sep,
    OpenSubshell,
    CloseSubshell,
}

#[derive(Clone, Debug)]
struct DirState {
    cwd: Option<PathBuf>,
    dir_stack: Vec<Option<PathBuf>>,
    in_conditional: bool,
    conditional_dir_change: bool,
}

/// Inspects a shell command string executed in `cwd` and returns the checkout
/// root(s) that must be locked before running any mutating Git subcommand.
///
/// Returns `Err(message)` when a mutating Git command is detected after a
/// directory change or target path that cannot be resolved statically (e.g.
/// `cd "$DIR" && git commit` or `cd - && git add .`), so the hook blocks rather
/// than locking the wrong checkout.
pub(crate) fn classify_bash_git_write(command: &str, cwd: &Path) -> Result<Vec<PathBuf>, String> {
    let mut targets = Vec::new();
    let mut state = DirState {
        cwd: Some(lexical_clean(cwd)),
        dir_stack: Vec::new(),
        in_conditional: false,
        conditional_dir_change: false,
    };
    let mut subshells: Vec<DirState> = Vec::new();

    for item in tokenize_shell(command) {
        match item {
            ShellItem::OpenSubshell => {
                subshells.push(state.clone());
                state.in_conditional = false;
                state.conditional_dir_change = false;
            }
            ShellItem::CloseSubshell => {
                if let Some(saved) = subshells.pop() {
                    state = saved;
                } else {
                    state.cwd = None;
                }
            }
            ShellItem::And | ShellItem::Or => {
                state.in_conditional = true;
            }
            ShellItem::Sep => {
                if state.conditional_dir_change {
                    state.cwd = None;
                    state.conditional_dir_change = false;
                }
                state.in_conditional = false;
            }
            ShellItem::Command(tokens) => {
                if apply_dir_builtin(&tokens, &mut state) {
                    continue;
                }
                if let Some(target_dir) = classify_simple_command(&tokens, state.cwd.as_deref())? {
                    let root = checkout_root_or_cwd(&target_dir);
                    if !targets.contains(&root) {
                        targets.push(root);
                    }
                }
            }
        }
    }
    Ok(targets)
}

/// Splits a shell string into commands and control-flow delimiters while
/// tracking whether each token relies on runtime shell expansion.
fn tokenize_shell(input: &str) -> Vec<ShellItem> {
    let mut items = Vec::new();
    let mut current_tokens: Vec<ShellToken> = Vec::new();
    let mut text = String::new();
    let mut dynamic = false;
    let mut has_token = false;
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut chars = input.chars().peekable();

    let flush_token = |text: &mut String,
                       dynamic: &mut bool,
                       has_token: &mut bool,
                       tokens: &mut Vec<ShellToken>| {
        if *has_token {
            tokens.push(ShellToken {
                text: std::mem::take(text),
                dynamic: *dynamic,
            });
            *dynamic = false;
            *has_token = false;
        }
    };
    let flush_command = |text: &mut String,
                         dynamic: &mut bool,
                         has_token: &mut bool,
                         tokens: &mut Vec<ShellToken>,
                         items: &mut Vec<ShellItem>| {
        flush_token(text, dynamic, has_token, tokens);
        if !tokens.is_empty() {
            items.push(ShellItem::Command(std::mem::take(tokens)));
        }
    };

    while let Some(ch) = chars.next() {
        if escaped {
            text.push(ch);
            has_token = true;
            escaped = false;
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                text.push(ch);
                has_token = true;
            }
            continue;
        }
        if in_double {
            match ch {
                '"' => in_double = false,
                '\\' => escaped = true,
                '$' | '`' => {
                    dynamic = true;
                    text.push(ch);
                    has_token = true;
                }
                _ => {
                    text.push(ch);
                    has_token = true;
                }
            }
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '\'' => {
                in_single = true;
                has_token = true;
            }
            '"' => {
                in_double = true;
                has_token = true;
            }
            '#' if !has_token => {
                for next in chars.by_ref() {
                    if next == '\n' {
                        flush_command(
                            &mut text,
                            &mut dynamic,
                            &mut has_token,
                            &mut current_tokens,
                            &mut items,
                        );
                        items.push(ShellItem::Sep);
                        break;
                    }
                }
            }
            ';' | '\n' => {
                flush_command(
                    &mut text,
                    &mut dynamic,
                    &mut has_token,
                    &mut current_tokens,
                    &mut items,
                );
                items.push(ShellItem::Sep);
            }
            '&' => {
                flush_command(
                    &mut text,
                    &mut dynamic,
                    &mut has_token,
                    &mut current_tokens,
                    &mut items,
                );
                if chars.peek() == Some(&'&') {
                    chars.next();
                    items.push(ShellItem::And);
                } else {
                    items.push(ShellItem::Sep);
                }
            }
            '|' => {
                flush_command(
                    &mut text,
                    &mut dynamic,
                    &mut has_token,
                    &mut current_tokens,
                    &mut items,
                );
                if chars.peek() == Some(&'|') {
                    chars.next();
                    items.push(ShellItem::Or);
                } else {
                    items.push(ShellItem::Sep);
                }
            }
            '(' => {
                flush_command(
                    &mut text,
                    &mut dynamic,
                    &mut has_token,
                    &mut current_tokens,
                    &mut items,
                );
                items.push(ShellItem::OpenSubshell);
            }
            ')' => {
                flush_command(
                    &mut text,
                    &mut dynamic,
                    &mut has_token,
                    &mut current_tokens,
                    &mut items,
                );
                items.push(ShellItem::CloseSubshell);
            }
            c if c.is_ascii_whitespace() => {
                flush_token(&mut text, &mut dynamic, &mut has_token, &mut current_tokens);
            }
            '$' | '`' | '*' | '?' | '[' => {
                dynamic = true;
                text.push(ch);
                has_token = true;
            }
            '~' if !has_token => {
                dynamic = true;
                text.push(ch);
                has_token = true;
            }
            other => {
                text.push(other);
                has_token = true;
            }
        }
    }
    flush_command(
        &mut text,
        &mut dynamic,
        &mut has_token,
        &mut current_tokens,
        &mut items,
    );
    items
}

fn is_env_assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.chars().next().is_some_and(|c| c.is_ascii_digit())
}

fn resolve_dir_token(token: &ShellToken, base: Option<&Path>) -> Option<PathBuf> {
    if token.dynamic || token.text == "-" {
        return None;
    }
    let next = Path::new(&token.text);
    if next.is_absolute() {
        Some(lexical_clean(next))
    } else {
        base.map(|cwd| lexical_clean(&cwd.join(next)))
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|v| !v.is_empty())
        .map(|v| lexical_clean(&PathBuf::from(v)))
}

/// Applies `cd`, `pushd`, or `popd` to `state`. Returns `true` when the command
/// was one of these directory builtins.
fn apply_dir_builtin(tokens: &[ShellToken], state: &mut DirState) -> bool {
    let mut i = 0;
    while i < tokens.len() {
        let word = tokens[i].text.as_str();
        if is_env_assignment(word) || matches!(word, "builtin" | "command" | "time") {
            i += 1;
            continue;
        }
        break;
    }
    let Some(cmd) = tokens.get(i).map(|t| t.text.as_str()) else {
        return false;
    };
    match cmd {
        "cd" => {
            let mut arg_idx = i + 1;
            while let Some(tok) = tokens.get(arg_idx) {
                if tok.text == "--" {
                    arg_idx += 1;
                    break;
                }
                if matches!(tok.text.as_str(), "-L" | "-P" | "-e" | "-@") {
                    arg_idx += 1;
                    continue;
                }
                break;
            }
            state.cwd = match tokens.get(arg_idx) {
                None => home_dir(),
                Some(target) => resolve_dir_token(target, state.cwd.as_deref()),
            };
            if state.in_conditional {
                state.conditional_dir_change = true;
            }
            true
        }
        "pushd" => {
            state.dir_stack.push(state.cwd.clone());
            let target = tokens
                .get(i + 1)
                .filter(|t| !t.text.starts_with('+') && !t.text.starts_with('-') && t.text != "-n");
            state.cwd = target.and_then(|tok| resolve_dir_token(tok, state.cwd.as_deref()));
            if state.in_conditional {
                state.conditional_dir_change = true;
            }
            true
        }
        "popd" => {
            state.cwd = state.dir_stack.pop().flatten();
            if state.in_conditional {
                state.conditional_dir_change = true;
            }
            true
        }
        _ => false,
    }
}

fn is_git_binary(word: &str) -> bool {
    let base = Path::new(word)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(word);
    base.eq_ignore_ascii_case("git") || base.eq_ignore_ascii_case("git.exe")
}

fn normalize_git_dir_target(path: PathBuf) -> PathBuf {
    if path.file_name().and_then(|n| n.to_str()) == Some(".git")
        && let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        return parent.to_path_buf();
    }
    path
}

fn classify_simple_command(
    tokens: &[ShellToken],
    cwd: Option<&Path>,
) -> Result<Option<PathBuf>, String> {
    let mut i = 0;
    let mut env_work_tree: Option<Option<PathBuf>> = None;
    let mut env_git_dir: Option<Option<PathBuf>> = None;

    let mut record_env = |tok: &ShellToken| {
        if let Some((name, val)) = tok.text.split_once('=') {
            if name == "GIT_WORK_TREE" {
                let value_tok = ShellToken {
                    text: val.to_owned(),
                    dynamic: tok.dynamic,
                };
                env_work_tree = Some(resolve_dir_token(&value_tok, cwd));
            } else if name == "GIT_DIR" {
                let value_tok = ShellToken {
                    text: val.to_owned(),
                    dynamic: tok.dynamic,
                };
                env_git_dir =
                    Some(resolve_dir_token(&value_tok, cwd).map(normalize_git_dir_target));
            }
        }
    };

    // Skip leading env assignments and wrapper prefixes (`env`, `command`, `time`).
    while i < tokens.len() {
        let word = tokens[i].text.as_str();
        if is_env_assignment(word) {
            record_env(&tokens[i]);
            i += 1;
            continue;
        }
        if matches!(word, "command" | "time" | "noglob") {
            i += 1;
            continue;
        }
        if word == "env" {
            i += 1;
            while i < tokens.len() {
                let next = tokens[i].text.as_str();
                if is_env_assignment(next) {
                    record_env(&tokens[i]);
                    i += 1;
                } else if next.starts_with('-') {
                    i += 1;
                } else {
                    break;
                }
            }
            continue;
        }
        break;
    }

    let Some(bin) = tokens.get(i).map(|t| t.text.as_str()) else {
        return Ok(None);
    };
    if !is_git_binary(bin) {
        return Ok(None);
    }
    i += 1;

    // Parse Git global options before the subcommand.
    let mut target_dir: Option<PathBuf> = cwd.map(Path::to_path_buf);
    let mut explicit_work_tree: Option<Option<PathBuf>> = env_work_tree;
    let mut explicit_git_dir: Option<Option<PathBuf>> = env_git_dir;

    while i < tokens.len() {
        let tok = &tokens[i];
        let opt = tok.text.as_str();
        if opt == "-C" {
            let Some(dir_tok) = tokens.get(i + 1) else {
                return Ok(None);
            };
            target_dir = resolve_dir_token(dir_tok, target_dir.as_deref());
            i += 2;
            continue;
        }
        if let Some(dir) = opt.strip_prefix("-C")
            && !dir.is_empty()
        {
            let dir_tok = ShellToken {
                text: dir.to_owned(),
                dynamic: tok.dynamic,
            };
            target_dir = resolve_dir_token(&dir_tok, target_dir.as_deref());
            i += 1;
            continue;
        }
        if opt == "--work-tree" {
            let Some(dir_tok) = tokens.get(i + 1) else {
                return Ok(None);
            };
            explicit_work_tree = Some(resolve_dir_token(dir_tok, target_dir.as_deref()));
            i += 2;
            continue;
        }
        if let Some(dir) = opt.strip_prefix("--work-tree=") {
            let dir_tok = ShellToken {
                text: dir.to_owned(),
                dynamic: tok.dynamic,
            };
            explicit_work_tree = Some(resolve_dir_token(&dir_tok, target_dir.as_deref()));
            i += 1;
            continue;
        }
        if opt == "--git-dir" {
            let Some(dir_tok) = tokens.get(i + 1) else {
                return Ok(None);
            };
            explicit_git_dir = Some(
                resolve_dir_token(dir_tok, target_dir.as_deref()).map(normalize_git_dir_target),
            );
            i += 2;
            continue;
        }
        if let Some(dir) = opt.strip_prefix("--git-dir=") {
            let dir_tok = ShellToken {
                text: dir.to_owned(),
                dynamic: tok.dynamic,
            };
            explicit_git_dir = Some(
                resolve_dir_token(&dir_tok, target_dir.as_deref()).map(normalize_git_dir_target),
            );
            i += 1;
            continue;
        }
        if matches!(opt, "-c" | "--namespace" | "--config-env") {
            i += 2;
            continue;
        }
        if opt.starts_with('-') {
            i += 1;
            continue;
        }
        break;
    }

    let Some(subcommand) = tokens.get(i).map(|t| t.text.as_str()) else {
        return Ok(None);
    };
    let rest: Vec<&str> = tokens[i + 1..].iter().map(|t| t.text.as_str()).collect();
    if !is_mutating_git_subcommand(subcommand, &rest) {
        return Ok(None);
    }

    let resolved = explicit_work_tree
        .or(explicit_git_dir)
        .unwrap_or(target_dir);
    match resolved {
        Some(dir) => Ok(Some(dir)),
        None => Err(format!(
            "Blocked: cannot safely resolve the target Git checkout for `git {subcommand}` after a dynamic or conditional directory change. Pass an explicit literal path (e.g. `git -C /path/to/repo {subcommand}`) or claim the checkout manually with `sheprd lock claim <path>`."
        )),
    }
}

fn is_mutating_git_subcommand(subcommand: &str, rest: &[&str]) -> bool {
    match subcommand {
        "add" | "am" | "apply" | "checkout" | "cherry-pick" | "clean" | "commit" | "merge"
        | "mv" | "pull" | "rebase" | "reset" | "restore" | "revert" | "rm" | "switch" => true,
        "stash" => !matches!(rest.first().copied(), Some("list" | "show")),
        "branch" => rest.iter().any(|arg| {
            matches!(
                *arg,
                "-d" | "-D" | "--delete" | "-m" | "-M" | "--move" | "-c" | "-C" | "--copy"
            )
        }),
        _ => false,
    }
}
