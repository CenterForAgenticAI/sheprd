use super::*;

/// Messages as `id(name=value,…)`, so a test sees which one was asked for.
struct Ids;

impl Localize for Ids {
    fn message(&self, id: &str, args: &[(&str, &str)]) -> String {
        let args: Vec<String> = args.iter().map(|(k, v)| format!("{k}={v}")).collect();
        format!("{id}({})", args.join(","))
    }
}

#[test]
fn title_names_the_agent_and_what_it_wants() {
    assert_eq!(
        title(News::NeedsYou, "Claude", &Ids),
        "core-notifications-needs-you(agent=Claude)"
    );
    assert_eq!(
        title(News::Finished, "Codex", &Ids),
        "core-notifications-finished(agent=Codex)"
    );
    assert_eq!(unnamed_agent(&Ids), "core-notifications-agent()");
}

#[test]
fn body_shows_the_task_over_the_place() {
    assert_eq!(
        text(Some("Fix login"), "Claude", Some("api · tests")).as_deref(),
        Some("Fix login\napi · tests")
    );
    // A title that only repeats the agent's name says nothing more.
    assert_eq!(
        text(Some(" Claude "), "Claude", Some("api")).as_deref(),
        Some("api")
    );
    assert_eq!(
        text(Some("Fix login"), "Claude", None).as_deref(),
        Some("Fix login")
    );
    assert_eq!(text(None, "Claude", None), None);
    // Terminal titles are untrusted: controls are dropped.
    assert_eq!(
        text(Some("a\u{1b}[31mb"), "Claude", None).as_deref(),
        Some("a[31mb")
    );
}

#[test]
fn place_is_the_workspace_and_the_tab_title() {
    assert_eq!(
        place(Some("api"), Some("tests")).as_deref(),
        Some("api · tests")
    );
    assert_eq!(place(Some("api"), Some("  ")).as_deref(), Some("api"));
    assert_eq!(place(None, Some("tests")).as_deref(), Some("tests"));
    assert_eq!(place(None, None), None);
    assert_eq!(
        place(Some("a\u{7}b"), None).as_deref(),
        Some("ab"),
        "labels are untrusted"
    );
}

#[test]
fn one_tag_per_terminal_and_back() {
    let terminal = TerminalId::new("t-1").unwrap();
    assert_eq!(tag(&terminal), "herdr-core:t-1");
    assert_eq!(terminal_of(&tag(&terminal)), Some(terminal));
    assert_eq!(terminal_of("herdr:local:boot:p1"), None);
    assert_eq!(terminal_of("herdr-core:"), None);
}

#[test]
fn host_label_leads_the_place_line_only_when_given() {
    assert_eq!(body(None, None), "");
    assert_eq!(body(None, Some("Review")), "Review");
    assert_eq!(body(Some("build box"), None), "build box");
    assert_eq!(
        body(Some("build box"), Some("Review")),
        "build box · Review"
    );
    assert_eq!(
        body(Some("build box"), Some("Fix login\nherdr · tests")),
        "Fix login\nbuild box · herdr · tests"
    );
}
