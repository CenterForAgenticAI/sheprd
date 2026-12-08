//! Native Greptile v2 REST API endpoints (`https://api.greptile.com/v2`):
//! repository indexing/status, semantic code search, and natural-language
//! codebase queries.

use crate::{
    Error, Result,
    mcp::{build_agent, read_bounded},
    model::{IndexStatus, QueryAnswer, SearchHit, clean_line, clean_multiline},
};
use chrono::Utc;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use secrecy::{ExposeSecret, SecretString};
use serde_json::{Value, json};
use sheprd_updater::rate_limit_reset;
use std::time::Duration;

/// Reference to a repository for Greptile v2 REST calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoRef {
    pub remote: String,
    pub repository: String,
    pub branch: String,
}

impl RepoRef {
    /// Identifier encoded into `GET /v2/repositories/{id}` (`remote:branch:owner/repo`).
    pub fn encoded_id(&self) -> String {
        let raw = format!("{}:{}:{}", self.remote, self.branch, self.repository);
        utf8_percent_encode(&raw, NON_ALPHANUMERIC).to_string()
    }
}

/// Client for Greptile's v2 REST endpoints.
pub(crate) struct V2Transport {
    agent: ureq::Agent,
    base_url: String,
    api_key: SecretString,
}

impl V2Transport {
    pub(crate) fn new(
        api_url: &str,
        custom_server: bool,
        api_key: SecretString,
        timeout: Duration,
    ) -> Self {
        let base = api_url.trim_end_matches('/');
        let base_url = if base.ends_with("/v2") {
            base.to_owned()
        } else {
            format!("{base}/v2")
        };
        Self {
            agent: build_agent(custom_server, timeout),
            base_url,
            api_key,
        }
    }

    pub(crate) fn repository_status(
        &self,
        repo: &RepoRef,
        git_token: Option<&SecretString>,
    ) -> Result<IndexStatus> {
        let url = format!("{}/repositories/{}", self.base_url, repo.encoded_id());
        let mut req = self
            .agent
            .get(&url)
            .header(
                "Authorization",
                &format!("Bearer {}", self.api_key.expose_secret()),
            )
            .header(
                "User-Agent",
                &format!("sheprd/{}", sheprd_updater::APP_VERSION),
            );
        if let Some(git_token) = git_token {
            req = req.header("X-GitHub-Token", git_token.expose_secret());
        }
        let value = send_json(req.call()?)?;
        Ok(parse_index_status(&value, repo))
    }

    pub(crate) fn index_repository(
        &self,
        repo: &RepoRef,
        git_token: Option<&SecretString>,
    ) -> Result<IndexStatus> {
        let url = format!("{}/repositories", self.base_url);
        let payload = json!({
            "remote": repo.remote,
            "repository": repo.repository,
            "branch": repo.branch,
        });
        let value = self.post(&url, &payload, git_token)?;
        Ok(parse_index_status(&value, repo))
    }

    pub(crate) fn search(
        &self,
        query: &str,
        repositories: &[RepoRef],
        git_token: Option<&SecretString>,
    ) -> Result<Vec<SearchHit>> {
        let url = format!("{}/search", self.base_url);
        let repos: Vec<Value> = repositories
            .iter()
            .map(|r| {
                json!({
                    "remote": r.remote,
                    "repository": r.repository,
                    "branch": r.branch,
                })
            })
            .collect();
        let payload = json!({
            "query": query,
            "repositories": repos,
            "stream": false,
        });
        let value = self.post(&url, &payload, git_token)?;
        Ok(parse_search_hits(&value))
    }

    pub(crate) fn query(
        &self,
        question: &str,
        repositories: &[RepoRef],
        genius: bool,
        git_token: Option<&SecretString>,
    ) -> Result<QueryAnswer> {
        let url = format!("{}/query", self.base_url);
        let repos: Vec<Value> = repositories
            .iter()
            .map(|r| {
                json!({
                    "remote": r.remote,
                    "repository": r.repository,
                    "branch": r.branch,
                })
            })
            .collect();
        let payload = json!({
            "messages": [{
                "id": "sheprd-query-1",
                "role": "user",
                "content": question,
            }],
            "repositories": repos,
            "genius": genius,
            "stream": false,
        });
        let value = self.post(&url, &payload, git_token)?;
        let message = value
            .get("message")
            .and_then(Value::as_str)
            .map(|s| clean_multiline(s, 8_192))
            .unwrap_or_default();
        let sources = value
            .get("sources")
            .map(parse_search_hits)
            .unwrap_or_default();
        Ok(QueryAnswer { message, sources })
    }

    fn post(&self, url: &str, payload: &Value, git_token: Option<&SecretString>) -> Result<Value> {
        let mut req = self
            .agent
            .post(url)
            .header(
                "Authorization",
                &format!("Bearer {}", self.api_key.expose_secret()),
            )
            .header("Content-Type", "application/json")
            .header(
                "User-Agent",
                &format!("sheprd/{}", sheprd_updater::APP_VERSION),
            );
        if let Some(git_token) = git_token {
            req = req.header("X-GitHub-Token", git_token.expose_secret());
        }
        let body = serde_json::to_vec(payload)?;
        send_json(req.send(&body[..])?)
    }
}

fn send_json(response: ureq::http::Response<ureq::Body>) -> Result<Value> {
    let status = response.status().as_u16();
    if !(200..=299).contains(&status) {
        let reset = rate_limit_reset(response.headers(), Utc::now());
        return Err(match status {
            401 => Error::Authentication,
            403 => Error::Forbidden,
            429 => Error::RateLimit { reset },
            other => Error::Status(other),
        });
    }
    let bytes = read_bounded(response)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn parse_index_status(value: &Value, fallback: &RepoRef) -> IndexStatus {
    IndexStatus {
        repository: value
            .get("repository")
            .and_then(Value::as_str)
            .map(|s| clean_line(s, 256))
            .unwrap_or_else(|| fallback.repository.clone()),
        remote: value
            .get("remote")
            .and_then(Value::as_str)
            .map(|s| clean_line(s, 64))
            .unwrap_or_else(|| fallback.remote.clone()),
        branch: value
            .get("branch")
            .and_then(Value::as_str)
            .map(|s| clean_line(s, 128))
            .unwrap_or_else(|| fallback.branch.clone()),
        status: value
            .get("status")
            .and_then(Value::as_str)
            .map(|s| clean_line(s, 64))
            .unwrap_or_else(|| "unknown".to_owned()),
        files_processed: value.get("filesProcessed").and_then(Value::as_u64),
        num_files: value.get("numFiles").and_then(Value::as_u64),
    }
}

fn parse_search_hits(value: &Value) -> Vec<SearchHit> {
    let list = value
        .as_array()
        .or_else(|| value.get("results").and_then(Value::as_array))
        .or_else(|| value.get("sources").and_then(Value::as_array));
    list.into_iter()
        .flatten()
        .filter_map(|item| {
            let filepath = item.get("filepath").and_then(Value::as_str)?;
            Some(SearchHit {
                repository: item
                    .get("repository")
                    .and_then(Value::as_str)
                    .map(|s| clean_line(s, 256))
                    .unwrap_or_default(),
                filepath: clean_line(filepath, 512),
                linestart: item
                    .get("linestart")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok()),
                lineend: item
                    .get("lineend")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok()),
                summary: item
                    .get("summary")
                    .and_then(Value::as_str)
                    .map(|s| clean_line(s, 512))
                    .unwrap_or_default(),
            })
        })
        .collect()
}
