//! `sheprd.on_webhook`'s options (`docs/webhooks-plan.md`): who must sign a
//! delivery, the GitHub repository and events, and the filters.

use crate::{
    Problem,
    args::{Site, Text},
    schedule::webhook::{
        Coalesce, Filter, FilterOp, MAX_EVENTS, MAX_FILTER_VALUES, MAX_FILTERS, Verify, Webhook,
        valid_path,
    },
};
use mlua::{Table, Value};
use std::time::Duration;

pub(super) fn parse(site: Site, options: &Table) -> mlua::Result<Webhook> {
    let verify = match site.optional_text(options, Text::name("verify"))? {
        Some(text) => Verify::parse(&text).ok_or_else(|| {
            site.refuse(Problem::Range {
                field: "verify",
                range: "`github` (the default) or `none`",
            })
        })?,
        None => Verify::Github,
    };
    let (repo, events, from_github) = match options.raw_get::<Value>("github")? {
        Value::Nil => (None, Vec::new(), false),
        Value::Table(github) => {
            site.only(&github, &["repo", "events", "from_github"])?;
            let from_github = match github.raw_get::<Value>("from_github")? {
                Value::Nil => false,
                Value::Boolean(on) => on,
                _ => {
                    return Err(site.refuse(Problem::Type {
                        field: "from_github",
                        expected: "a boolean",
                    }));
                }
            };
            let repo = site.optional_text(&github, Text::name("repo"))?;
            if repo.as_deref().is_some_and(|repo| !valid_repo(repo)) {
                return Err(site.refuse(Problem::Range {
                    field: "repo",
                    range: "`owner/name`",
                }));
            }
            let events = site
                .optional_text_list(
                    &github,
                    Text::name("events"),
                    MAX_EVENTS,
                    "a list of 1 to 16 GitHub event names",
                )?
                .unwrap_or_default();
            if !events.iter().all(|event| {
                event
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
            }) {
                return Err(site.refuse(Problem::Range {
                    field: "events",
                    range: "GitHub event names, as in `workflow_run`",
                }));
            }
            (repo, events, from_github)
        }
        _ => {
            return Err(site.refuse(Problem::Type {
                field: "github",
                expected: "a table, as in { repo = \"owner/name\", events = { \"push\" } }",
            }));
        }
    };
    let filters = match options.raw_get::<Value>("filter")? {
        Value::Nil => Vec::new(),
        Value::Table(list) => {
            let count = list.raw_len();
            if count == 0 || count > MAX_FILTERS || list.pairs::<Value, Value>().count() != count {
                return Err(site.refuse(Problem::Range {
                    field: "filter",
                    range: "a list of 1 to 16 filters",
                }));
            }
            (1..=count)
                .map(|index| filter(site, list.raw_get::<Value>(index)?))
                .collect::<mlua::Result<Vec<_>>>()?
        }
        _ => return Err(site.refuse(filter_shape())),
    };
    let max_age = site
        .optional_duration(
            options,
            "max_age",
            Duration::from_secs(60),
            Duration::from_secs(7 * 86_400),
            "between 1m and 7d",
        )?
        .map(|age| age.as_secs());
    let coalesce = match options.raw_get::<Value>("coalesce")? {
        Value::Nil => None,
        Value::Table(table) => {
            site.only(&table, &["key", "window"])?;
            let key = site.required_text(&table, Text::name("key"))?;
            if !valid_path(&key) {
                return Err(site.refuse(Problem::Range {
                    field: "key",
                    range: "a path under `body`, `headers` or `query`, as in `body.workflow_run.head_sha`",
                }));
            }
            let window = site.duration(
                table.raw_get("window")?,
                "window",
                Duration::from_secs(10),
                Duration::from_secs(3_600),
                "between 10s and 1h",
            )?;
            Some(Coalesce {
                key,
                window: window.as_secs(),
            })
        }
        _ => {
            return Err(site.refuse(Problem::Type {
                field: "coalesce",
                expected: "a table, as in { key = \"body.workflow_run.head_sha\", window = \"2m\" }",
            }));
        }
    };
    Ok(Webhook {
        verify,
        repo,
        events,
        from_github,
        filters,
        max_age,
        coalesce,
    })
}

fn filter_shape() -> Problem {
    Problem::Type {
        field: "filter",
        expected: "a list of { path, op, value }, as in { \"body.action\", \"equals\", \"completed\" }",
    }
}

/// One `{ path, op, value }`; `value` is a list for `in`, and absent for
/// `exists`.
fn filter(site: Site, value: Value) -> mlua::Result<Filter> {
    let Value::Table(entry) = value else {
        return Err(site.refuse(filter_shape()));
    };
    let path = site.text(entry.raw_get(1)?, Text::name("filter"))?;
    if !valid_path(&path) {
        return Err(site.refuse(Problem::Range {
            field: "filter",
            range: "a path under `body`, `headers` or `query`, as in `body.action`",
        }));
    }
    let op_text = site.text(entry.raw_get(2)?, Text::name("filter"))?;
    let op = FilterOp::parse(&op_text).ok_or_else(|| {
        site.refuse(Problem::Range {
            field: "filter",
            range: "an op of `equals`, `not_equals`, `in`, `starts_with` or `exists`",
        })
    })?;
    let given = entry.raw_get::<Value>(3)?;
    let values = match (op, given) {
        (FilterOp::Exists, Value::Nil) => Vec::new(),
        (FilterOp::In, Value::Table(list)) => {
            let count = list.raw_len();
            if count == 0 || count > MAX_FILTER_VALUES {
                return Err(site.refuse(Problem::Range {
                    field: "filter",
                    range: "`in` with a list of 1 to 32 values",
                }));
            }
            (1..=count)
                .map(|index| site.text(list.raw_get(index)?, Text::name("filter")))
                .collect::<mlua::Result<Vec<_>>>()?
        }
        (FilterOp::Equals | FilterOp::NotEquals | FilterOp::StartsWith, value)
            if !matches!(value, Value::Nil | Value::Table(_)) =>
        {
            vec![site.text(value, Text::name("filter"))?]
        }
        _ => return Err(site.refuse(filter_shape())),
    };
    if entry.raw_len() > 3 || entry.pairs::<Value, Value>().count() != entry.raw_len() {
        return Err(site.refuse(filter_shape()));
    }
    Ok(Filter { path, op, values })
}

/// `owner/name`, as GitHub spells repositories.
fn valid_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    let part = |part: Option<&str>| {
        part.is_some_and(|part| {
            !part.is_empty()
                && part.len() <= 100
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        })
    };
    part(parts.next()) && part(parts.next()) && parts.next().is_none()
}
