//! What the browser is told, and when.
use super::*;
use std::sync::mpsc;

fn page() -> ReturnPage {
    ReturnPage {
        server: "Issues <b>".into(),
        link: Some("sheprd://mcp?server=1&x=\"".into()),
        text: PageText::default(),
    }
}

fn answer(site: &Site, query: &str) -> (String, Result<SavedCredential>) {
    let pending = sign_in(&site.mcp(), &app("mine"), None)
        .unwrap()
        .with_error_grace(Duration::ZERO)
        .with_return_page(page());
    let browser = visit(&pending, query);
    let result = pending.wait_and_exchange(|| false);
    (browser.join().unwrap(), result)
}

fn token_site(token: impl Fn() -> Answer + Send + 'static) -> Site {
    Site::new(move |base, request| match request.line.as_str() {
        "GET /.well-known/oauth-authorization-server" => ok(described(base, json!({}))),
        "POST /token" => token(),
        _ => missing(),
    })
}

#[test]
fn the_page_waits_for_the_token_and_tells_the_real_result() {
    let (release, held) = mpsc::channel::<Answer>();
    let site = token_site(move || held.recv().unwrap());
    for (reply, title) in [
        (ok(json!({ "access_token": "access" })), "Signed in"),
        (
            (400, String::new(), String::new()),
            "Sign-in did not finish",
        ),
    ] {
        let pending = sign_in(&site.mcp(), &app("mine"), None)
            .unwrap()
            .with_return_page(page());
        let browser = visit(&pending, "code=c");
        let waiting = std::thread::spawn(move || pending.wait_and_exchange(|| false));
        while site.lines().last().is_none_or(|line| line != "POST /token") {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(100));
        assert!(!browser.is_finished(), "answered before the token did");
        let accepted = reply.0 == 200;
        release.send(reply).unwrap();
        let shown = browser.join().unwrap();
        assert!(shown.contains(&format!("<title>{title} · Sheprd</title>")));
        assert_eq!(shown.contains("Signed in"), accepted);
        assert_eq!(waiting.join().unwrap().is_ok(), accepted);
        site.seen.lock().unwrap().clear();
    }
}

#[test]
fn the_page_is_sealed_and_escapes_what_it_is_told() {
    let site = usual(json!({}));
    let words = "error=server_error&error_description=%3Cscript%3Ealert(1)%3C%2Fscript%3E";
    let (shown, result) = answer(&site, words);
    assert!(result.is_err());
    let (headers, body) = shown.split_once("\r\n\r\n").unwrap();
    for header in [
        "Cache-Control: no-store",
        "Referrer-Policy: no-referrer",
        "Content-Security-Policy: default-src 'none'; style-src 'sha256-",
    ] {
        assert!(headers.contains(header), "{header}");
    }
    assert!(!headers.contains("unsafe"));
    // Each inline block must match its hash, or the browser drops it.
    for (tag, directive) in [("style", "style-src"), ("script", "script-src")] {
        let block = body.split_once(&format!("<{tag}>")).unwrap().1;
        let block = block.split_once(&format!("</{tag}>")).unwrap().0;
        let hash = base64::engine::general_purpose::STANDARD.encode(Sha256::digest(block));
        assert!(headers.contains(&format!("{directive} 'sha256-{hash}'")));
    }
    assert!(body.contains("server_error: &lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(body.contains("Issues &lt;b&gt;"));
    assert!(body.contains("href=\"sheprd://mcp?server=1&amp;x=&quot;\""));
    assert_eq!(body.matches("<script").count(), 1);
    assert!(!body.contains("http"), "the page must load nothing");

    let (declined, _) = answer(&site, "error=access_denied");
    assert!(declined.contains("Sign-in declined") && !declined.contains("access_denied"));
    // Both are red, so the icons must tell them apart.
    let icon = |page: &str| {
        let heading = page.split_once("<h1>").unwrap().1;
        heading.split_once("</svg>").unwrap().0.to_owned()
    };
    assert!(declined.contains("<main class=\"bad\">") && body.contains("<main class=\"bad\">"));
    assert_ne!(icon(&declined), icon(body));
}

#[test]
fn an_unknown_return_learns_nothing_and_an_unknown_link_is_dropped() {
    let expired = page().render(&Outcome::Expired);
    assert!(!expired.contains("Issues") && !expired.contains("sheprd://"));
    let page = ReturnPage {
        link: Some("javascript:alert(1)".into()),
        ..page()
    };
    let shown = page.render(&Outcome::SignedIn);
    assert!(!shown.contains("<a ") && !shown.contains("alert"));
    // Reviews name no server and have no link.
    let bare = ReturnPage::default().render(&Outcome::SignedIn);
    assert!(!bare.contains("class=\"server\"") && !bare.contains("<a "));
}

/// Writes the pages for a look in a browser:
/// `PAGES=DIR cargo test -p sheprd-mcp --features client -- --ignored write_the_pages`
#[test]
#[ignore = "writes files for a person to look at"]
fn write_the_pages() {
    let dir = std::path::PathBuf::from(std::env::var_os("PAGES").unwrap());
    let page = ReturnPage {
        server: "Linear".into(),
        link: Some("sheprd://mcp?server=1".into()),
        text: PageText::default(),
    };
    for (name, outcome) in [
        ("signed-in", Outcome::SignedIn),
        ("declined", Outcome::Declined(None)),
        (
            "failed",
            Outcome::Failed("server_error: The workspace could not be loaded".into()),
        ),
    ] {
        std::fs::write(dir.join(format!("{name}.html")), page.render(&outcome)).unwrap();
    }
}
