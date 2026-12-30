//! The descriptions of pull requests the caches already know, read apart
//! from their status: a description changes far less often than checks do,
//! and is far larger, so it is asked for only when a pull request changed.

use super::fetch::TIMEOUT;
use crate::ServerToken;
use serde_json::Value;
use std::{fmt::Write as _, time::Duration};

/// Pull requests one request reads: with GitHub's own limit of 65,536
/// characters each, an answer stays within the response limit.
pub const DESCRIPTIONS: usize = 4;
/// Bytes of a description kept: GitHub's character limit, all wide.
const LIMIT: usize = 256 * 1024;

/// A pull request to read, by address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub owner: String,
    pub repo: String,
    pub number: u64,
}

/// What its author wrote, as Markdown, and when the pull request last
/// changed. The text is untrusted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Description {
    pub body: String,
    pub updated_at: String,
}

/// A pull request the caches hold, as far as reading its description goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub url: String,
    /// Empty when only another device reported it.
    pub updated_at: String,
    pub open: bool,
}

fn query(asked: &[Address]) -> (String, Value, Vec<(String, String)>) {
    let mut declarations = Vec::with_capacity(asked.len());
    let mut fields = String::new();
    let mut variables = serde_json::Map::new();
    let mut aliases = Vec::with_capacity(asked.len());
    for (index, address) in asked.iter().enumerate() {
        declarations.push(format!(
            "$o{index}: String!, $r{index}: String!, $n{index}: Int!"
        ));
        variables.insert(format!("o{index}"), address.owner.clone().into());
        variables.insert(format!("r{index}"), address.repo.clone().into());
        variables.insert(format!("n{index}"), address.number.into());
        let _ = writeln!(
            fields,
            "  p{index}: repository(owner: $o{index}, name: $r{index}) {{ pullRequest(number: $n{index}) {{ body updatedAt }} }}"
        );
        aliases.push((
            format!("p{index}"),
            format!("{}/{}", address.owner, address.repo),
        ));
    }
    let query = format!("query({}) {{\n{fields}}}", declarations.join(", "));
    (query, Value::Object(variables), aliases)
}

/// The description in one alias's answer; `None` when GitHub has no such
/// pull request.
fn parse(answer: &Value) -> Option<Description> {
    let pr = &answer["data"]["repository"]["pullRequest"];
    let mut body = pr["body"].as_str()?.replace("\r\n", "\n");
    if body.len() > LIMIT {
        let end = (0..=LIMIT)
            .rev()
            .find(|end| body.is_char_boundary(*end))
            .unwrap_or(0);
        body.truncate(end);
    }
    Some(Description {
        body,
        updated_at: pr["updatedAt"].as_str().unwrap_or_default().to_owned(),
    })
}

/// Reads up to [`DESCRIPTIONS`] descriptions in one request, each answered
/// on its own. Blocking, so it runs on a background executor.
pub fn descriptions(
    asked: &[Address],
    token: &ServerToken,
    cooldown: &mut Option<Duration>,
) -> crate::Result<Vec<crate::Result<Option<Description>>>> {
    let asked = &asked[..asked.len().min(DESCRIPTIONS)];
    if asked.is_empty() {
        return Ok(Vec::new());
    }
    let (query, variables, aliases) = query(asked);
    let answers = crate::graphql_aliases(
        token,
        &query,
        variables,
        &aliases,
        TIMEOUT,
        || false,
        cooldown,
    )?;
    Ok(answers
        .into_iter()
        .map(|answer| answer.map(|answer| parse(&answer)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(number: u64) -> Address {
        Address {
            owner: "o".into(),
            repo: "r\" }".into(),
            number,
        }
    }

    #[test]
    fn names_travel_only_as_variables() {
        let (query, variables, aliases) = query(&[address(7), address(9)]);
        assert!(!query.contains("r\""), "{query}");
        assert_eq!(query.matches("body updatedAt").count(), 2);
        assert_eq!(variables["r0"], "r\" }");
        assert_eq!(variables["n1"], 9);
        assert_eq!(aliases[1].0, "p1");
    }

    #[test]
    fn a_description_is_read_with_unix_line_ends_and_bounded() {
        let answer = |body: &str| {
            serde_json::json!({"data": {"repository": {"pullRequest": {
                "body": body, "updatedAt": "2026-12-29T10:00:00Z"
            }}}})
        };
        assert_eq!(
            parse(&answer("a\r\nb")),
            Some(Description {
                body: "a\nb".into(),
                updated_at: "2026-12-29T10:00:00Z".into(),
            })
        );
        let long = parse(&answer(&"é".repeat(LIMIT))).map(|found| found.body.len());
        assert_eq!(long, Some(LIMIT));
        let gone = serde_json::json!({"data": {"repository": {"pullRequest": null}}});
        assert_eq!(parse(&gone), None);
    }
}
