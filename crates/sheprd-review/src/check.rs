//! Conformance checker for review services: drives a server with the same
//! client Sheprd uses, so "compatible" means "works in Sheprd". Reports one
//! line per check, grouped by the tiers of the review service skill.
//!
//! Blocks on the network; run it off the UI thread.

use crate::{
    Client, Error, PullRequestTarget, Result,
    capabilities::{Capabilities, TIER_ACCOUNT, TIER_FINDINGS, TIER_REVIEWS, TIER_SECURITY},
    config::{DEFAULT_API_URL, validate_api_url},
    mcp::DEFAULT_TIMEOUT,
    model::{FindingStatus, FindingsFilter},
    oauth::{self, Headless},
    store::SavedCredential,
};
use secrecy::SecretString;

/// What to check.
#[derive(Debug)]
pub struct CheckOptions {
    pub api_url: String,
    /// An API key or access token. Without one, OAuth sign-in is tried
    /// headlessly, which works against a server that approves on its own.
    pub token: Option<SecretString>,
    /// A pull request the server knows, for the findings and review checks.
    pub pull_request: Option<PullRequestTarget>,
    /// Queue a real review on `pull_request` (`trigger_code_review`).
    pub trigger: bool,
    pub tenant: Option<String>,
}

/// The result of one check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pass(String),
    /// Not offered or not asked for; does not fail the run.
    Skip(String),
    Fail(String),
}

/// One reported check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckLine {
    pub tier: &'static str,
    pub name: &'static str,
    pub outcome: Outcome,
}

/// Every check run, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub lines: Vec<CheckLine>,
}

impl Report {
    /// Whether no check failed.
    pub fn passed(&self) -> bool {
        !self
            .lines
            .iter()
            .any(|line| matches!(line.outcome, Outcome::Fail(_)))
    }

    fn push(&mut self, tier: &'static str, name: &'static str, outcome: Outcome) {
        self.lines.push(CheckLine {
            tier,
            name,
            outcome,
        });
    }
}

fn verdict<T>(result: Result<T>, ok: impl FnOnce(T) -> String) -> Outcome {
    match result {
        Ok(value) => Outcome::Pass(ok(value)),
        Err(error) => Outcome::Fail(error.to_string()),
    }
}

fn missing(tools: &[String], tier: &[&str]) -> String {
    format!("missing {}", Capabilities::missing(tools, tier).join(", "))
}

/// Runs every check against `options.api_url`.
pub fn run(options: &CheckOptions) -> Report {
    let mut report = Report::default();
    let api_url = match validate_api_url(&options.api_url) {
        Ok(url) => {
            report.push("connect", "API URL", Outcome::Pass(url.clone()));
            url
        }
        Err(error) => {
            report.push("connect", "API URL", Outcome::Fail(error.to_string()));
            return report;
        }
    };
    let custom = api_url != DEFAULT_API_URL;
    let signed_in = check_oauth(&mut report, &api_url, custom);
    let token = match (&options.token, signed_in) {
        (Some(token), _) => token.clone(),
        (None, Some(credential)) => credential.bearer().clone(),
        (None, None) => {
            report.push(
                "connect",
                "credential",
                Outcome::Fail(
                    "pass --api-key, or offer OAuth that approves without a browser".into(),
                ),
            );
            return report;
        }
    };
    check_rejects_bad_token(&mut report, &api_url, custom);
    let client = Client::new(
        api_url,
        custom,
        token,
        options.tenant.clone(),
        DEFAULT_TIMEOUT,
    );
    let mut client = match client {
        Ok(client) => client,
        Err(error) => {
            report.push("connect", "client", Outcome::Fail(error.to_string()));
            return report;
        }
    };
    let tools = match client.list_tools() {
        Ok(tools) => {
            report.push(
                "connect",
                "tools/list",
                Outcome::Pass(format!("{} tools", tools.len())),
            );
            tools
        }
        Err(error) => {
            report.push("connect", "tools/list", Outcome::Fail(error.to_string()));
            return report;
        }
    };
    let caps = Capabilities::from_tools(&tools);
    check_tiers(&mut report, &mut client, &tools, &caps, options);
    report
}

/// Discovery and, when offered, a headless sign-in: a wrong PKCE verifier
/// must be refused, the right one accepted. Returns the credential got.
fn check_oauth(report: &mut Report, api_url: &str, custom: bool) -> Option<SavedCredential> {
    match oauth::discover(api_url, custom) {
        Ok(meta) => {
            let registration = if meta.registration_endpoint.is_some() {
                "with client registration"
            } else {
                "without client registration (set a client id)"
            };
            report.push("oauth", "discovery", Outcome::Pass(registration.into()));
            // Signing in without a browser needs a client id to register.
            meta.registration_endpoint.as_ref()?;
        }
        Err(Error::Status(404)) => {
            report.push(
                "oauth",
                "discovery",
                Outcome::Skip("not offered; API keys only".into()),
            );
            return None;
        }
        Err(error) => {
            report.push("oauth", "discovery", Outcome::Fail(error.to_string()));
            return None;
        }
    }
    let sign_in = |wrong| oauth::start(api_url, custom, None)?.sign_in_headless(wrong);
    match sign_in(true) {
        Ok(Headless::NeedsPerson) => {
            report.push(
                "oauth",
                "sign-in",
                Outcome::Skip("asks a person to approve; sign in from Settings instead".into()),
            );
            return None;
        }
        Ok(Headless::SignedIn(_)) => report.push(
            "oauth",
            "PKCE",
            Outcome::Fail("accepted a code_verifier that does not match the challenge".into()),
        ),
        // Only the token endpoint refusing the code proves PKCE; a failure
        // before the verifier reached it tests nothing.
        Err(Error::TokenRejected(status)) => report.push(
            "oauth",
            "PKCE",
            Outcome::Pass(format!("wrong verifier refused (HTTP {status})")),
        ),
        Err(error) => {
            report.push(
                "oauth",
                "PKCE",
                Outcome::Fail(format!("sign-in failed before the token exchange: {error}")),
            );
            return None;
        }
    }
    match sign_in(false) {
        Ok(Headless::SignedIn(credential)) => {
            let refresh = if matches!(
                *credential,
                SavedCredential::OAuth {
                    refresh_token: Some(_),
                    ..
                }
            ) {
                "with a refresh token"
            } else {
                "without a refresh token"
            };
            report.push("oauth", "sign-in", Outcome::Pass(refresh.into()));
            Some(*credential)
        }
        Ok(Headless::NeedsPerson) => None,
        Err(error) => {
            report.push("oauth", "sign-in", Outcome::Fail(error.to_string()));
            None
        }
    }
}

/// A request with a made-up token must be refused with HTTP 401.
fn check_rejects_bad_token(report: &mut Report, api_url: &str, custom: bool) {
    let bogus = SecretString::from("sheprd-check-not-a-real-token".to_owned());
    let outcome = match Client::new(api_url.to_owned(), custom, bogus, None, DEFAULT_TIMEOUT)
        .and_then(|mut client| client.list_tools())
    {
        Err(Error::Authentication) => Outcome::Pass("HTTP 401".into()),
        Err(Error::Forbidden) => Outcome::Fail("answered 403; send 401 for a bad token".into()),
        Err(error) => Outcome::Fail(format!("expected HTTP 401, got: {error}")),
        Ok(_) => Outcome::Fail("accepted a made-up token".into()),
    };
    report.push("connect", "rejects bad token", outcome);
}

fn check_tiers(
    report: &mut Report,
    client: &mut Client,
    tools: &[String],
    caps: &Capabilities,
    options: &CheckOptions,
) {
    if caps.account {
        let outcome = verdict(client.get_me(), |me| {
            me.email
                .or(me.name)
                .unwrap_or_else(|| "account without a name".into())
        });
        report.push("0 account", "get_me", outcome);
    } else {
        report.push(
            "0 account",
            "get_me",
            Outcome::Fail(missing(tools, TIER_ACCOUNT)),
        );
    }

    let pr = options.pull_request.as_ref();
    if !caps.findings {
        report.push(
            "1 findings",
            "tools",
            Outcome::Fail(missing(tools, TIER_FINDINGS)),
        );
    } else if let Some(target) = pr {
        let outcome = verdict(
            client.get_merge_request(target, true),
            |(review, findings)| {
                format!(
                    "{} open findings, confidence {}",
                    findings.len(),
                    review
                        .confidence_score
                        .map_or_else(|| "none".into(), |s| format!("{s}/5"))
                )
            },
        );
        report.push("1 findings", "get_merge_request", outcome);
        let outcome = verdict(
            client.list_merge_request_comments(target, Some(false), 50),
            |c| format!("{} comments", c.len()),
        );
        report.push("1 findings", "list_merge_request_comments", outcome);
    } else {
        report.push(
            "1 findings",
            "calls",
            Outcome::Skip("listed; pass --pr URL to call them".into()),
        );
    }

    if !caps.reviews {
        report.push(
            "2 reviews",
            "tools",
            Outcome::Skip(missing(tools, TIER_REVIEWS)),
        );
    } else {
        let outcome = verdict(client.list_code_reviews(pr, 5), |runs| {
            format!("{} runs", runs.len())
        });
        report.push("2 reviews", "list_code_reviews", outcome);
        match (pr, options.trigger) {
            (Some(target), true) => match client.trigger_code_review(target) {
                Ok(queued) => {
                    report.push(
                        "2 reviews",
                        "trigger_code_review",
                        Outcome::Pass(queued.message.clone()),
                    );
                    let outcome = match queued.review_id.as_deref() {
                        Some(id) => verdict(client.get_code_review(id), |run| {
                            run.status.unwrap_or_else(|| "no status".into())
                        }),
                        None => Outcome::Fail("queued without a reviewId to follow".into()),
                    };
                    report.push("2 reviews", "get_code_review", outcome);
                }
                Err(error) => report.push(
                    "2 reviews",
                    "trigger_code_review",
                    Outcome::Fail(error.to_string()),
                ),
            },
            _ => report.push(
                "2 reviews",
                "trigger_code_review",
                Outcome::Skip("listed; pass --pr URL --trigger to queue one".into()),
            ),
        }
    }

    if !caps.security {
        report.push(
            "3 security",
            "tools",
            Outcome::Skip(missing(tools, TIER_SECURITY)),
        );
    } else {
        let filter = FindingsFilter {
            security: Some(true),
            statuses: vec![FindingStatus::Open],
            repository_names: pr.map(|t| vec![t.repository.clone()]).unwrap_or_default(),
            ..FindingsFilter::default()
        };
        let outcome = verdict(client.list_analytics_findings(&filter), |found| {
            format!("{} findings", found.findings.len())
        });
        report.push("3 security", "list_analytics_findings", outcome);
    }
}
