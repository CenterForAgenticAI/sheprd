//! The routes over a fake site: the login, and the page and stats behind it.

use super::*;
use crate::ops::same_origin;
use axum::http::StatusCode;

#[tokio::test]
async fn the_login_names_the_site_and_the_stats_need_it() {
    let (router, site) = app();
    let page = send(
        &router,
        Request::get("/dashboard/login")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let page = text(page).await;
    assert!(
        page.contains("<title>Fake relay · Sign in</title>"),
        "{page}"
    );
    assert!(!page.contains("__NAME__"));

    let stats = Request::get("/dashboard/api/stats")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        send(&router, stats).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let wrong = send(&router, login("a wrong token of enough length")).await;
    assert_eq!(wrong.headers()[header::LOCATION], "/dashboard/login?failed");

    let right = send(&router, login(TOKEN)).await;
    assert_eq!(right.headers()[header::LOCATION], "/dashboard");
    let cookie = right.headers()[header::SET_COOKIE].to_str().unwrap();
    let pair = cookie.split(';').next().unwrap().to_owned();
    let stats = Request::get("/dashboard/api/stats")
        .header(header::COOKIE, &pair)
        .body(Body::empty())
        .unwrap();
    assert_eq!(text(send(&router, stats).await).await, r#"{"answer":42}"#);
    let index = Request::get("/dashboard")
        .header(header::COOKIE, &pair)
        .body(Body::empty())
        .unwrap();
    assert_eq!(text(send(&router, index).await).await, PAGE.index);
    assert_eq!(
        *site.logins.lock().unwrap(),
        [Login::Failed, Login::Succeeded]
    );
}

#[tokio::test]
async fn the_sites_script_is_served() {
    let (router, _) = app();
    let script = send(
        &router,
        Request::get("/dashboard/app.js")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(text(script).await, PAGE.script);
}

#[test]
fn a_cross_site_form_is_not_same_origin() {
    let mut headers = HeaderMap::new();
    assert!(same_origin(&headers));
    headers.insert("sec-fetch-site", "cross-site".parse().unwrap());
    assert!(!same_origin(&headers));
}
