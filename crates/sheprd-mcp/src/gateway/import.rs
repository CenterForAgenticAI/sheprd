//! Read only transport fields. Never copy environment, header or token values:
//! the person enters those again.
use super::{Auth, Error, Result, Server, secret_param, valid_header};
use serde_json::Value;
use std::{fs::File, io::Read};

pub fn candidates() -> Result<Vec<Server>> {
    Ok(sourced_candidates()?.into_iter().map(|(_, s)| s).collect())
}
pub fn sourced_candidates() -> Result<Vec<(&'static str, Server)>> {
    let home = sheprd_client::local_path::home_dir().ok_or(Error::Invalid)?;
    let mut found = Vec::new();
    for (source, path, key) in [
        ("Claude", ".claude.json", "mcpServers"),
        ("Codex", ".codex/config.toml", "mcp_servers"),
    ] {
        let Ok(file) = File::open(home.join(path)) else {
            continue;
        };
        let mut text = String::new();
        file.take(4_194_305).read_to_string(&mut text)?;
        if text.len() > 4_194_304 {
            continue;
        }
        let value: Value = if path.ends_with(".json") {
            serde_json::from_str(&text)?
        } else {
            toml::from_str(&text)?
        };
        for (name, entry) in value[key].as_object().into_iter().flatten().take(32) {
            if name != "sheprd-gateway"
                && name != "sheprd"
                && let Some(server) = server(name, entry)?
            {
                found.push((source, server));
            }
        }
    }
    Ok(found)
}

pub(super) fn server(name: &str, entry: &Value) -> Result<Option<Server>> {
    if entry.get("env").is_some() {
        return Ok(None);
    }
    let command = entry["command"].as_str().map(String::from);
    let args = match entry.get("args") {
        Some(v) => serde_json::from_value(v.clone())?,
        None => vec![],
    };
    let mut server = Server {
        name: name.to_owned(),
        command,
        args,
        ..Server::default()
    };
    let Some((mut headers, bearer)) = headers(entry) else {
        return Ok(None);
    };
    if let Some(url) = entry["url"].as_str() {
        let (url, params) = split_secrets(url);
        server.url = Some(url);
        server.params = params;
        server.auth = if headers.is_empty() && server.params.is_empty() {
            Auth::Oauth
        } else if bearer && headers.len() == 1 && server.params.is_empty() {
            headers.clear();
            Auth::Bearer
        } else {
            Auth::Header
        };
        let mut headers = headers.into_iter();
        server.header = headers.next();
        server.headers = headers.collect();
    } else if !headers.is_empty() {
        return Ok(None);
    }
    Ok(server.validate().is_ok().then_some(server))
}

/// The names of an entry's headers, and whether `Authorization` holds a bearer
/// token. `None` if one of them cannot be entered in Sheprd.
fn headers(entry: &Value) -> Option<(Vec<String>, bool)> {
    let mut names = Vec::new();
    let mut bearer = false;
    // Claude writes `headers`. Codex writes the other two, where the second
    // names environment variables instead of values.
    for key in ["headers", "http_headers", "env_http_headers"] {
        let Some(values) = entry.get(key) else {
            continue;
        };
        for (name, value) in values.as_object()? {
            if !valid_header(name) {
                return None;
            }
            bearer |= name.eq_ignore_ascii_case("authorization")
                && value
                    .as_str()
                    .and_then(|v| v.split_once(' '))
                    .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"));
            names.push(name.clone());
        }
    }
    if entry.get("bearer_token_env_var").is_some() {
        bearer = true;
        names.push("Authorization".into());
    }
    Some((names, bearer))
}

/// Takes the parameters that look like secrets out of a URL, keeping their
/// names. The rest of the query stays exactly as written.
fn split_secrets(url: &str) -> (String, Vec<String>) {
    let Some((base, query)) = url.split_once('?') else {
        return (url.to_owned(), Vec::new());
    };
    let mut params = Vec::new();
    let mut kept = Vec::new();
    for pair in query.split('&') {
        let name = url::form_urlencoded::parse(pair.as_bytes())
            .next()
            .map(|(name, _)| name.into_owned())
            .unwrap_or_default();
        if !secret_param(&name) {
            kept.push(pair);
        } else if !params.contains(&name) {
            params.push(name);
        }
    }
    let query = kept.join("&");
    if query.is_empty() {
        (base.to_owned(), params)
    } else {
        (format!("{base}?{query}"), params)
    }
}
