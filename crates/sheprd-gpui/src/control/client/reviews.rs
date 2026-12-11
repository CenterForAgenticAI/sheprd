//! `review-service`: list the configured review services, and check a
//! server against the review protocol. Both run here and need no app.
use super::Output;
use crate::cli::control::ReviewServiceCommand;

/// Where `check` reads an API key when `--api-key` is absent, so it need not
/// sit in the shell history or the process list.
#[cfg(feature = "reviews")]
const API_KEY_ENV: &str = "SHEPRD_REVIEW_API_KEY";

pub(super) fn run(command: ReviewServiceCommand) -> crate::Result<Output> {
    match command {
        ReviewServiceCommand::List => list(),
        ReviewServiceCommand::Check {
            url,
            api_key,
            pr,
            trigger,
            tenant,
        } => check(url, api_key, pr, trigger, tenant),
    }
}

/// One listed service.
#[cfg(feature = "reviews")]
#[derive(serde::Serialize)]
struct Listed {
    id: String,
    name: String,
    kind: &'static str,
    enabled: bool,
    api_url: Option<String>,
    signed_in: bool,
}

#[cfg(feature = "reviews")]
fn list() -> crate::Result<Output> {
    let config = crate::config::Config::load()?;
    let store = sheprd_review::select_store(config.reviews.allow_plaintext_credentials);
    let dir = crate::reviews::credential_dir();
    let listed: Vec<Listed> = config
        .reviews
        .services
        .iter()
        .map(|service| Listed {
            id: service.id.clone(),
            name: service.display_name().to_owned(),
            kind: service.kind.key(),
            enabled: service.enabled,
            api_url: service.resolved_api_url().ok(),
            signed_in: dir.as_deref().is_some_and(|dir| {
                sheprd_review::resolve(store, dir, &service.id)
                    .ok()
                    .flatten()
                    .is_some()
            }),
        })
        .collect();
    let text = listed
        .iter()
        .map(|s| {
            format!(
                "{}  {} ({}){}{}  {}",
                s.id,
                s.name,
                s.kind,
                if s.enabled { "" } else { ", off" },
                if s.signed_in { ", signed in" } else { "" },
                s.api_url.as_deref().unwrap_or("no API URL"),
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let output = Output::data(text, &listed)?;
    Ok(if listed.is_empty() {
        output.nothing()
    } else {
        output
    })
}

#[cfg(feature = "reviews")]
fn check(
    url: String,
    api_key: Option<String>,
    pr: Option<String>,
    trigger: bool,
    tenant: Option<String>,
) -> crate::Result<Output> {
    use sheprd_review::check::{CheckOptions, Outcome};
    let rejected = |message: String| -> crate::Error {
        crate::control::Error::Rejected {
            code: crate::control::protocol::ErrorCode::InvalidRequest,
            message,
        }
        .into()
    };
    let token = api_key
        .or_else(|| std::env::var(API_KEY_ENV).ok())
        .map(|raw| sheprd_review::validate_token(&raw))
        .transpose()
        .map_err(|error| rejected(error.to_string()))?;
    let pull_request = pr
        .map(|url| sheprd_review::PullRequestTarget::from_url(&url, None))
        .transpose()
        .map_err(|error| rejected(error.to_string()))?;
    if trigger && pull_request.is_none() {
        return Err(rejected("--trigger needs --pr URL".into()));
    }
    let report = sheprd_review::check::run(&CheckOptions {
        api_url: url,
        token,
        pull_request,
        trigger,
        tenant,
    });
    let mut text = Vec::new();
    let mut lines = Vec::new();
    for line in &report.lines {
        let (mark, status, detail) = match &line.outcome {
            Outcome::Pass(detail) => ("✓", "pass", detail),
            Outcome::Skip(detail) => ("–", "skip", detail),
            Outcome::Fail(detail) => ("✗", "fail", detail),
        };
        text.push(format!("{mark} {:<11} {}: {detail}", line.tier, line.name));
        lines.push(serde_json::json!({
            "tier": line.tier,
            "check": line.name,
            "status": status,
            "detail": detail,
        }));
    }
    let passed = report.passed();
    text.push(if passed {
        "Compatible with Sheprd.".to_owned()
    } else {
        "Not compatible yet: fix the ✗ lines.".to_owned()
    });
    let output = Output::data(
        text.join("\n"),
        &serde_json::json!({ "passed": passed, "checks": lines }),
    )?;
    Ok(if passed { output } else { output.failed() })
}

#[cfg(not(feature = "reviews"))]
fn list() -> crate::Result<Output> {
    unsupported()
}

#[cfg(not(feature = "reviews"))]
fn check(
    _url: String,
    _api_key: Option<String>,
    _pr: Option<String>,
    _trigger: bool,
    _tenant: Option<String>,
) -> crate::Result<Output> {
    unsupported()
}

#[cfg(not(feature = "reviews"))]
fn unsupported() -> crate::Result<Output> {
    Err(crate::control::Error::Rejected {
        code: crate::control::protocol::ErrorCode::Unsupported,
        message: "Review services are not built in this binary".into(),
    }
    .into())
}
