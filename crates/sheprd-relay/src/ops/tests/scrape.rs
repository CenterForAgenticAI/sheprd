//! Who may scrape: the right token always, and nobody without one unless
//! the operator said so.

use super::*;
use crate::ops::{
    Secret,
    scrape::{Refusal, Scrapes},
};
use axum::response::IntoResponse as _;

const METRICS_TOKEN: &str = "a metrics token!";

fn guarded() -> Scrapes {
    Scrapes::guarded(Secret::new(METRICS_TOKEN.as_bytes()).unwrap())
}

fn with(value: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::AUTHORIZATION, value.parse().unwrap());
    headers
}

fn right() -> HeaderMap {
    with(&format!("Bearer {METRICS_TOKEN}"))
}

fn caller() -> IpAddr {
    "203.0.113.9".parse().unwrap()
}

#[test]
fn only_the_right_bearer_token_is_let_in() {
    let scrapes = guarded();
    assert_eq!(scrapes.check(caller(), &right()), Ok(()));
    let lower = with(&format!("bearer {METRICS_TOKEN}"));
    assert_eq!(scrapes.check(caller(), &lower), Ok(()));
    let wrong = [
        HeaderMap::new(),
        with("Bearer "),
        with("Bearer not it"),
        with(METRICS_TOKEN),
        with(&format!("Basic {METRICS_TOKEN}")),
        with(&format!("Bearer {METRICS_TOKEN}x")),
    ];
    for headers in &wrong {
        assert_eq!(
            scrapes.check(caller(), headers),
            Err(Refusal::Unauthorized),
            "{headers:?}"
        );
    }
}

#[test]
fn wrong_tokens_are_limited_and_never_block_the_right_one() {
    let scrapes = guarded();
    let refusals: Vec<_> = (0..50)
        .map(|_| {
            // The collector shares the guesser's address throughout.
            assert_eq!(scrapes.check(caller(), &right()), Ok(()));
            scrapes
                .check(caller(), &with("Bearer a guess"))
                .unwrap_err()
        })
        .collect();
    assert_eq!(refusals[0], Refusal::Unauthorized);
    assert_eq!(refusals[49], Refusal::Limited);
    // Another address still hears that its token is wrong.
    let other = "198.51.100.4".parse().unwrap();
    assert_eq!(
        scrapes.check(other, &HeaderMap::new()),
        Err(Refusal::Unauthorized)
    );
}

#[test]
fn a_new_token_replaces_the_old_one() {
    let scrapes = guarded();
    scrapes.replace(Secret::new(b"the next token...").unwrap());
    assert!(scrapes.check(caller(), &right()).is_err());
    assert_eq!(
        scrapes.check(caller(), &with("Bearer the next token...")),
        Ok(())
    );
}

#[test]
fn closed_refuses_and_open_does_not() {
    assert!(Scrapes::closed().check(caller(), &right()).is_err());
    assert_eq!(Scrapes::open().check(caller(), &HeaderMap::new()), Ok(()));
}

#[test]
fn a_refusal_says_how_to_authenticate() {
    let response = Refusal::Unauthorized.into_response();
    assert_eq!(response.status(), 401);
    assert_eq!(response.headers()[header::WWW_AUTHENTICATE], "Bearer");
    let response = Refusal::Limited.into_response();
    assert_eq!(response.status(), 429);
    assert!(response.headers().contains_key(header::RETRY_AFTER));
}
