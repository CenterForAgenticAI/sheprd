//! Universal automation matcher and 1-hop context coercion engine.
//! Every UI surface (context menus, Command Palette, chat composer, and both
//! droplet surfaces) builds `Vec<ContextItem>` and calls [`match_automations`].

use sheprd_automation::report::{InputKind, ItemRef, RunInput, ScriptState, ScriptStatus, Status};
use sheprd_session::Keeper;
use std::collections::HashSet;

/// One item the user focused, selected, right-clicked, or dragged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ContextItem {
    Space {
        id: Option<String>,
        path: String,
        name: String,
        branch: Option<String>,
        repo: Option<String>,
        keeper: Keeper,
        pr: Option<(String, u64)>,
        pane: Option<String>,
    },
    Pane {
        id: String,
        cwd: Option<String>,
        branch: Option<String>,
        repo: Option<String>,
        space_id: Option<String>,
        space_name: Option<String>,
        pr: Option<(String, u64)>,
    },
    Pr {
        repo: String,
        number: u64,
        space_id: Option<String>,
        space_path: Option<String>,
        pane: Option<String>,
    },
    Issue {
        repo: String,
        number: u64,
        repo_path: Option<String>,
    },
    Repo {
        path: String,
        name: String,
    },
    File {
        path: String,
        space_id: Option<String>,
        space_path: Option<String>,
        repo: Option<String>,
    },
}

impl ContextItem {
    pub(crate) fn kind(&self) -> InputKind {
        match self {
            Self::Space { .. } => InputKind::Space,
            Self::Pane { .. } => InputKind::Pane,
            Self::Pr { .. } => InputKind::Pr,
            Self::Issue { .. } => InputKind::Issue,
            Self::Repo { .. } => InputKind::Repo,
            Self::File { .. } => InputKind::File,
        }
    }

    /// Any path associated with this item, used to match repository-scoped scripts.
    fn repo_hint(&self) -> Option<&str> {
        match self {
            Self::Space { repo, path, .. } => repo
                .as_deref()
                .filter(|r| !r.is_empty())
                .or_else(|| (!path.is_empty()).then_some(path.as_str())),
            Self::Pane { repo, cwd, .. } => repo
                .as_deref()
                .filter(|r| !r.is_empty())
                .or_else(|| cwd.as_deref().filter(|c| !c.is_empty())),
            Self::Pr {
                space_path, repo, ..
            } => space_path
                .as_deref()
                .filter(|p| !p.is_empty())
                .or_else(|| (!repo.is_empty()).then_some(repo.as_str())),
            Self::Issue {
                repo_path, repo, ..
            } => repo_path
                .as_deref()
                .filter(|p| !p.is_empty())
                .or_else(|| (!repo.is_empty()).then_some(repo.as_str())),
            Self::Repo { path, .. } => (!path.is_empty()).then_some(path.as_str()),
            Self::File { repo, path, .. } => repo
                .as_deref()
                .filter(|r| !r.is_empty())
                .or_else(|| (!path.is_empty()).then_some(path.as_str())),
        }
    }

    /// Direct or 1-hop coercion into a target `ItemRef` of `target_kind`.
    fn coerce(&self, target_kind: InputKind) -> Option<ItemRef> {
        match (self, target_kind) {
            // Direct matches
            (
                Self::Space {
                    id,
                    path,
                    name,
                    keeper,
                    ..
                },
                InputKind::Space,
            ) => match keeper {
                Keeper::Herdr1 => Some(ItemRef::Space {
                    id: id.clone(),
                    path: (!path.is_empty()).then(|| path.clone()),
                    name: (!name.is_empty()).then(|| name.clone()),
                }),
                Keeper::App => (!path.is_empty()).then(|| ItemRef::Space {
                    // Herdr 2 spaces are app-managed; omit the app-local ID so
                    // `Action::args` sends the checkout path to the daemon.
                    id: None,
                    path: Some(path.clone()),
                    name: (!name.is_empty()).then(|| name.clone()),
                }),
            },
            (Self::Pane { id, .. }, InputKind::Pane) => Some(ItemRef::Pane { id: id.clone() }),
            (
                Self::Pr {
                    repo, number, pane, ..
                },
                InputKind::Pr,
            ) => Some(ItemRef::Pr {
                repo: (!repo.is_empty()).then(|| repo.clone()),
                number: Some(*number),
                pane: pane.clone(),
            }),
            (Self::Issue { repo, number, .. }, InputKind::Issue) => Some(ItemRef::Issue {
                repo: (!repo.is_empty()).then(|| repo.clone()),
                number: *number,
            }),
            (Self::Repo { path, .. }, InputKind::Repo) => {
                Some(ItemRef::Repo { path: path.clone() })
            }
            (Self::File { path, .. }, InputKind::File) => {
                Some(ItemRef::File { path: path.clone() })
            }

            // 1-hop coercions from Pane
            (
                Self::Pane {
                    space_id,
                    cwd,
                    space_name,
                    ..
                },
                InputKind::Space,
            ) => {
                if space_id.is_some() || cwd.as_deref().is_some_and(|c| !c.is_empty()) {
                    Some(ItemRef::Space {
                        id: space_id.clone(),
                        path: cwd.clone().filter(|c| !c.is_empty()),
                        name: space_name.clone(),
                    })
                } else {
                    None
                }
            }
            (Self::Pane { id, pr, .. }, InputKind::Pr) => match pr {
                Some((repo, number)) => Some(ItemRef::Pr {
                    repo: (!repo.is_empty()).then(|| repo.clone()),
                    number: Some(*number),
                    pane: Some(id.clone()),
                }),
                // Even if PR metadata wasn't prefetched in the transcript, the
                // daemon resolves a pane's branch PR through `--pane ID`.
                None => Some(ItemRef::Pr {
                    repo: None,
                    number: None,
                    pane: Some(id.clone()),
                }),
            },
            (Self::Pane { repo, cwd, .. }, InputKind::Repo) => repo
                .as_deref()
                .filter(|r| !r.is_empty())
                .or_else(|| cwd.as_deref().filter(|c| !c.is_empty()))
                .map(|path| ItemRef::Repo {
                    path: path.to_owned(),
                }),

            // 1-hop coercions from Space
            (Self::Space { repo, path, .. }, InputKind::Repo) => repo
                .as_deref()
                .filter(|r| !r.is_empty())
                .or_else(|| (!path.is_empty()).then_some(path.as_str()))
                .map(|p| ItemRef::Repo { path: p.to_owned() }),
            (Self::Space { pr, pane, .. }, InputKind::Pr) => match (pr, pane) {
                (Some((repo, number)), pane) => Some(ItemRef::Pr {
                    repo: (!repo.is_empty()).then(|| repo.clone()),
                    number: Some(*number),
                    pane: pane.clone(),
                }),
                (None, Some(pane)) => Some(ItemRef::Pr {
                    repo: None,
                    number: None,
                    pane: Some(pane.clone()),
                }),
                (None, None) => None,
            },
            (
                Self::Space {
                    pane: Some(pane), ..
                },
                InputKind::Pane,
            ) => Some(ItemRef::Pane { id: pane.clone() }),

            // 1-hop coercions from PR
            (
                Self::Pr {
                    space_path: Some(path),
                    ..
                },
                InputKind::Repo,
            ) if !path.is_empty() => Some(ItemRef::Repo { path: path.clone() }),
            (
                Self::Pr {
                    space_id,
                    space_path,
                    ..
                },
                InputKind::Space,
            ) if space_id.is_some() || space_path.is_some() => Some(ItemRef::Space {
                id: space_id.clone(),
                path: space_path.clone(),
                name: None,
            }),
            (
                Self::Pr {
                    pane: Some(pane), ..
                },
                InputKind::Pane,
            ) => Some(ItemRef::Pane { id: pane.clone() }),

            // 1-hop coercions from Issue
            (
                Self::Issue {
                    repo_path: Some(path),
                    ..
                },
                InputKind::Repo,
            ) if !path.is_empty() => Some(ItemRef::Repo { path: path.clone() }),

            // 1-hop coercions from File
            (
                Self::File {
                    space_id,
                    space_path,
                    ..
                },
                InputKind::Space,
            ) if space_id.is_some() || space_path.is_some() => Some(ItemRef::Space {
                id: space_id.clone(),
                path: space_path.clone(),
                name: None,
            }),
            (
                Self::File {
                    repo: Some(repo), ..
                },
                InputKind::Repo,
            ) if !repo.is_empty() => Some(ItemRef::Repo { path: repo.clone() }),

            _ => None,
        }
    }
}

/// One approved automation matched to the caller's current context/selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MatchedAutomation {
    pub(crate) path: String,
    pub(crate) script_name: String,
    pub(crate) title: String,
    pub(crate) trigger: String,
    pub(crate) index: usize,
    pub(crate) schedule: String,
    pub(crate) input: Option<RunInput>,
    pub(crate) direct: bool,
    pub(crate) batch: bool,
    pub(crate) matched: usize,
    pub(crate) skipped: usize,
    pub(crate) target_summary: String,
    pub(crate) running: bool,
    pub(crate) last_run: Option<i64>,
}

/// Returns every approved script trigger on `status` compatible with `items`
/// directly or via 1-hop coercion, ranked with direct matches first.
pub(crate) fn match_automations(status: &Status, items: &[ContextItem]) -> Vec<MatchedAutomation> {
    if items.is_empty() {
        return Vec::new();
    }
    let mut direct_matches = Vec::new();
    let mut coerced_matches = Vec::new();

    for script in &status.scripts {
        if script.state != ScriptState::Active {
            continue;
        }
        let repo_ok = match script.repo.as_deref() {
            None => true,
            Some(repo) => items
                .iter()
                .filter_map(ContextItem::repo_hint)
                .any(|hint| belongs(repo, hint)),
        };
        if !repo_ok {
            continue;
        }
        let multi = script
            .triggers
            .iter()
            .filter(|t| t.for_each.is_some())
            .count()
            > 1;

        for trigger in &script.triggers {
            let Some(target_kind) = trigger.for_each else {
                continue;
            };
            let Some((resolved, skipped, direct)) = coerce_items(items, target_kind, script) else {
                continue;
            };
            let matched = resolved.len();
            let title = trigger
                .title
                .clone()
                .unwrap_or_else(|| match (&trigger.name, multi) {
                    (Some(t), true) => format!("{} · {t}", script.name),
                    _ => script.name.clone(),
                });
            let trigger_ref = trigger
                .name
                .clone()
                .unwrap_or_else(|| (trigger.index + 1).to_string());
            let target_summary = format_target_summary(
                target_kind,
                trigger.batch,
                matched,
                skipped,
                direct,
                &resolved,
            );
            let entry = MatchedAutomation {
                path: script.path.clone(),
                script_name: script.name.clone(),
                title,
                trigger: trigger_ref,
                index: trigger.index,
                schedule: trigger.schedule.clone(),
                input: Some(RunInput::new(target_kind, resolved)),
                direct,
                batch: trigger.batch,
                matched,
                skipped,
                target_summary,
                running: script.running.is_some(),
                last_run: last_run(status, script),
            };
            if direct {
                direct_matches.push(entry);
            } else {
                coerced_matches.push(entry);
            }
        }
    }

    direct_matches.extend(coerced_matches);
    direct_matches
}

fn coerce_items(
    items: &[ContextItem],
    target_kind: InputKind,
    script: &ScriptStatus,
) -> Option<(Vec<ItemRef>, usize, bool)> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut skipped = 0usize;
    let direct = items.iter().all(|item| item.kind() == target_kind);

    for item in items {
        if let Some(repo) = script.repo.as_deref()
            && let Some(hint) = item.repo_hint()
            && !belongs(repo, hint)
        {
            skipped += 1;
            continue;
        }
        match item.coerce(target_kind) {
            Some(item_ref) => {
                if seen.insert(item_ref.clone()) {
                    out.push(item_ref);
                }
            }
            None => skipped += 1,
        }
    }
    (!out.is_empty()).then_some((out, skipped, direct))
}

fn format_target_summary(
    kind: InputKind,
    batch: bool,
    matched: usize,
    skipped: usize,
    direct: bool,
    items: &[ItemRef],
) -> String {
    let noun = |n: usize| match (kind, n) {
        (InputKind::Space, 1) => "space",
        (InputKind::Space, _) => "spaces",
        (InputKind::Pane, 1) => "pane",
        (InputKind::Pane, _) => "panes",
        (InputKind::Pr, 1) => "PR",
        (InputKind::Pr, _) => "PRs",
        (InputKind::Issue, 1) => "issue",
        (InputKind::Issue, _) => "issues",
        (InputKind::Repo, 1) => "repo",
        (InputKind::Repo, _) => "repos",
        (InputKind::File, 1) => "file",
        (InputKind::File, _) => "files",
    };
    if matched == 1
        && skipped == 0
        && !batch
        && let Some(single) = single_label(&items[0])
    {
        return single;
    }
    let total = matched + skipped;
    let core = if skipped > 0 {
        format!("{matched} of {total} {}", noun(matched))
    } else if batch {
        format!("1 batch · {matched} {}", noun(matched))
    } else {
        format!("{matched} {}", noun(matched))
    };
    if !direct && skipped == 0 {
        format!("→ {core}")
    } else {
        core
    }
}

fn single_label(item: &ItemRef) -> Option<String> {
    match item {
        ItemRef::Pr {
            number: Some(n), ..
        } => Some(format!("PR #{n}")),
        ItemRef::Issue { number, .. } => Some(format!("issue #{number}")),
        ItemRef::Space {
            name: Some(name), ..
        } if !name.is_empty() => Some(name.clone()),
        ItemRef::File { path } => std::path::Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned()),
        ItemRef::Repo { path } => std::path::Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned()),
        _ => None,
    }
}

fn last_run(status: &Status, script: &ScriptStatus) -> Option<i64> {
    status
        .runs
        .iter()
        .filter(|run| run.script == script.path)
        .map(|run| run.id)
        .chain(script.last_run.as_ref().map(|run| run.id))
        .chain(script.running)
        .max()
}

/// Whether `path_or_slug` belongs to repository `repo` (same directory, child,
/// Herdr worktree, or matching repo name).
pub(crate) fn belongs(repo: &str, path_or_slug: &str) -> bool {
    let repo = repo.trim_end_matches('/');
    let hint = path_or_slug.trim_end_matches('/');
    if repo.is_empty() || hint.is_empty() {
        return false;
    }
    if hint == repo || hint.starts_with(&format!("{repo}/")) {
        return true;
    }
    if let Some(name) = repo.rsplit('/').next().filter(|n| !n.is_empty()) {
        if format!("{hint}/").contains(&format!("/.herdr/worktrees/{name}/")) {
            return true;
        }
        // Match GitHub slug `owner/repo` against repo directory name.
        if !hint.starts_with('/')
            && hint
                .rsplit('/')
                .next()
                .is_some_and(|slug_repo| slug_repo.eq_ignore_ascii_case(name))
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use sheprd_automation::report::{Daemon, HostCaps, Tokens, TriggerStatus};

    fn script(name: &str, repo: Option<&str>, kind: InputKind, batch: bool) -> ScriptStatus {
        ScriptStatus {
            path: format!("/scripts/{name}.luau"),
            name: name.to_owned(),
            repo: repo.map(str::to_owned),
            hash: "abc".to_owned(),
            state: ScriptState::Active,
            reason: None,
            caps: None,
            triggers: vec![TriggerStatus {
                index: 0,
                name: Some(name.to_owned()),
                title: Some(format!("Title {name}")), // i18n: data
                schedule: "manual only".to_owned(),   // i18n: data
                zone: String::new(),
                next: None,
                for_each: Some(kind),
                batch,
            }],
            plan: Some("plan".to_owned()),
            last_run: None,
            running: None,
            tokens_today: None,
        }
    }

    fn status(scripts: Vec<ScriptStatus>) -> Status {
        Status {
            webhook_chats: Vec::new(),
            receiving: false,
            protocol: 1,
            version: "0.1.0".to_owned(),
            daemon: Daemon::default(),
            caps: HostCaps::default(),
            today: Tokens::default(),
            repos: Vec::new(),
            connected: Vec::new(),
            webhooks: Vec::new(),
            scripts,
            runs: Vec::new(),
        }
    }

    #[test]
    fn direct_matches_rank_before_coerced_and_partial_matches_count_skipped() {
        let st = status(vec![
            script("pr-gate", None, InputKind::Pr, false),
            script("review", None, InputKind::Space, false),
            script("compare", None, InputKind::Space, true),
            script("audit", None, InputKind::File, false),
        ]);
        let spaces = vec![
            ContextItem::Space {
                id: Some("w1".to_owned()),
                path: "/code/app".to_owned(),
                name: "green-harbor".to_owned(),
                branch: Some("feat".to_owned()),
                repo: Some("/code/app".to_owned()),
                keeper: Keeper::App,
                pr: Some(("org/app".to_owned(), 1862)),
                pane: Some("t1".to_owned()),
            },
            ContextItem::Space {
                id: Some("w2".to_owned()),
                path: "/code/app-2".to_owned(),
                name: "scratch".to_owned(),
                branch: Some("tmp".to_owned()),
                repo: Some("/code/app".to_owned()),
                keeper: Keeper::App,
                pr: None,
                pane: None,
            },
        ];
        let matched = match_automations(&st, &spaces);
        let names: Vec<&str> = matched.iter().map(|m| m.script_name.as_str()).collect();
        // Direct space automations first, then 1-hop coerced PR; file excluded.
        assert_eq!(names, ["review", "compare", "pr-gate"]);
        assert!(matched[0].direct);
        assert_eq!(matched[0].target_summary, "2 spaces");
        assert!(matched[1].batch);
        assert_eq!(matched[1].target_summary, "1 batch · 2 spaces");
        assert!(!matched[2].direct);
        assert_eq!(matched[2].matched, 1);
        assert_eq!(matched[2].skipped, 1);
        assert_eq!(matched[2].target_summary, "1 of 2 PR");
    }

    #[test]
    fn files_in_one_space_deduplicate_when_coerced_to_space_or_repo() {
        let st = status(vec![
            script("review", None, InputKind::Space, false),
            script("nightly", None, InputKind::Repo, false),
            script("audit-files", None, InputKind::File, true),
        ]);
        let files = vec![
            ContextItem::File {
                path: "/code/app/src/a.rs".to_owned(),
                space_id: Some("s1".to_owned()),
                space_path: Some("/code/app".to_owned()),
                repo: Some("/code/app".to_owned()),
            },
            ContextItem::File {
                path: "/code/app/src/b.rs".to_owned(),
                space_id: Some("s1".to_owned()),
                space_path: Some("/code/app".to_owned()),
                repo: Some("/code/app".to_owned()),
            },
        ];
        let matched = match_automations(&st, &files);
        let names: Vec<&str> = matched.iter().map(|m| m.script_name.as_str()).collect();
        assert_eq!(names, ["audit-files", "review", "nightly"]);
        assert_eq!(matched[0].matched, 2);
        assert_eq!(matched[1].matched, 1);
        assert_eq!(matched[2].matched, 1);
    }

    #[test]
    fn herdr_2_spaces_send_checkout_paths_and_prs_without_checkout_do_not_coerce_to_repo() {
        use crate::automations::Action;

        let st = status(vec![
            script("review", None, InputKind::Space, false),
            script("repo-check", None, InputKind::Repo, false),
        ]);
        let core_space = vec![ContextItem::Space {
            id: Some("core-ws-9".to_owned()),
            path: "/code/app-wt".to_owned(),
            name: "app-wt".to_owned(),
            branch: Some("feat".to_owned()),
            repo: Some("/code/app-wt".to_owned()),
            keeper: Keeper::App,
            pr: None,
            pane: None,
        }];
        let matched = match_automations(&st, &core_space);
        let review = matched.iter().find(|m| m.script_name == "review").unwrap();
        let action = Action::RunNow {
            path: review.path.clone(),
            trigger: Some(review.trigger.clone()),
            input: review.input.clone(),
        };
        assert!(
            action
                .args()
                .windows(2)
                .any(|w| w == ["--space", "/code/app-wt"]),
            "Herdr 2 space must pass its checkout path, not its app-local id: {:?}",
            action.args()
        );

        // PR without a local checkout path must NOT coerce `owner/repo` into ItemRef::Repo.path.
        let pr_no_checkout = vec![ContextItem::Pr {
            repo: "org/app".to_owned(),
            number: 42,
            space_id: None,
            space_path: None,
            pane: None,
        }];
        let pr_matched = match_automations(&st, &pr_no_checkout);
        assert!(
            !pr_matched.iter().any(|m| m.script_name == "repo-check"),
            "must not emit owner/repo slug as Repo.path"
        );

        // Issue WITH a checkout path coerces to Repo using the checkout path, not the slug.
        let issue_with_checkout = vec![ContextItem::Issue {
            repo: "org/app".to_owned(),
            number: 7,
            repo_path: Some("/code/app".to_owned()),
        }];
        let issue_matched = match_automations(&st, &issue_with_checkout);
        let repo_match = issue_matched
            .iter()
            .find(|m| m.script_name == "repo-check")
            .unwrap();
        assert_eq!(
            repo_match.input,
            Some(RunInput::new(
                InputKind::Repo,
                vec![ItemRef::Repo {
                    path: "/code/app".to_owned(),
                }]
            ))
        );
    }
}
