//! The shipped chat rail folds resolved review findings under the open list.

use sheprd_mods::{Action, Chat, ChatLabels, ChatReviewFinding, ChatReviews, Mod, Node, State};
use std::time::SystemTime;

fn finding(id: &str, url: Option<&str>) -> ChatReviewFinding {
    ChatReviewFinding {
        id: format!("greptile:{id}"),
        sources: Vec::new(),
        source_names: "Greptile".into(),
        title: format!("Finding {id}"),
        severity: "P1".into(),
        tone: "warning".into(),
        location: Some(format!("src/{id}.rs:1")),
        rule: None,
        url: url.map(str::to_owned),
        is_security: false,
        resolve_id: None,
        updating: false,
    }
}

/// Ids of `nodes` that are rows or columns, in order.
fn ids(nodes: &[Node]) -> Vec<String> {
    nodes
        .iter()
        .filter_map(|node| match node {
            Node::Row(c) | Node::Column(c) => c.id.clone(),
            _ => None,
        })
        .collect()
}

fn section(module: &mut Mod, state: &State, now: SystemTime) -> Vec<Node> {
    let Some(Node::Column(root)) = module.view(state, now).unwrap() else {
        panic!("expected root column");
    };
    let Node::Column(section) = &root.children[0] else {
        panic!("expected the Review issues section");
    };
    section.children.clone()
}

fn body(module: &mut Mod, state: &State, now: SystemTime) -> Vec<Node> {
    let Node::Column(body) = &section(module, state, now)[1] else {
        panic!("expected the section body");
    };
    body.children.clone()
}

/// Sends the action of the row with `id` in `nodes`.
fn click(module: &mut Mod, nodes: &[Node], id: &str, now: SystemTime) {
    let action = nodes.iter().find_map(|node| match node {
        Node::Row(c) if c.id.as_deref() == Some(id) => c.action.clone(),
        _ => None,
    });
    let Some(Action::Message(msg)) = action else {
        panic!("expected a message on {id}");
    };
    module.update(&msg, now).unwrap();
}

#[test]
fn resolved_findings_fold_under_the_open_ones() {
    let sources = crate::mods::chat_rail::bundled_sources().unwrap();
    let now = SystemTime::now();
    let mut module = Mod::load(&sources, crate::mods::chat_rail::rail_limits(), now).unwrap();
    let mut state = State {
        chat: Some(Chat {
            pane: "w1:p2".into(),
            reviews: Some(ChatReviews {
                pr_number: Some(17),
                can_fix_all: true,
                findings: vec![finding("open", None)],
                resolved_findings: vec![finding("done", Some("https://github.com/a/b/pull/17"))],
                ..ChatReviews::default()
            }),
            labels: ChatLabels {
                review_resolved: "1 resolved".into(),
                ..ChatLabels::default()
            },
            ..Chat::default()
        }),
        ..State::default()
    };

    let folded = body(&mut module, &state, now);
    assert_eq!(
        ids(&folded),
        ["chat-rail-review-issue-0", "chat-rail-review-resolved-fold"]
    );

    click(&mut module, &folded, "chat-rail-review-resolved-fold", now);
    let open = body(&mut module, &state, now);
    assert_eq!(
        ids(&open),
        [
            "chat-rail-review-issue-0",
            "chat-rail-review-resolved-fold",
            "chat-rail-review-resolved-0",
        ]
    );
    let action = |id: &str| {
        open.iter().find_map(|node| match node {
            Node::Column(c) if c.id.as_deref() == Some(id) => c.action.clone(),
            _ => None,
        })
    };
    // A resolved finding opens its conversation instead of drafting a fix.
    assert_eq!(
        action("chat-rail-review-issue-0"),
        Some(Action::ChatDraftReview("greptile:open".into()))
    );
    assert_eq!(
        action("chat-rail-review-resolved-0"),
        Some(Action::OpenUrl("https://github.com/a/b/pull/17".into()))
    );

    let has_fix_all = |nodes: &[Node]| {
        let Node::Row(header) = &nodes[0] else {
            panic!("expected review header");
        };
        header.children.iter().any(|node| {
            matches!(
                node, Node::Button(button) if button.action == Action::ChatDraftAllReviews
            )
        })
    };
    let expanded = section(&mut module, &state, now);
    click(&mut module, &expanded, "chat-rail-section-7", now);
    let collapsed = section(&mut module, &state, now);
    assert_eq!(collapsed.len(), 1);
    assert!(has_fix_all(&collapsed));

    let reviews = state.chat.as_mut().unwrap().reviews.as_mut().unwrap();
    reviews.can_fix_all = false;
    assert!(!has_fix_all(&section(&mut module, &state, now)));
}

#[test]
fn local_agent_reviews_render_without_pr_with_resolve_and_clear_controls() {
    let sources = crate::mods::chat_rail::bundled_sources().unwrap();
    let now = SystemTime::now();
    let mut module = Mod::load(&sources, crate::mods::chat_rail::rail_limits(), now).unwrap();

    let mut local_finding = finding("f-1", None);
    local_finding.id = "local:code-review:f-1".into();
    local_finding.resolve_id = Some("code-review:f-1".into());
    local_finding.source_names = "Review agent".into();

    let mut state = State {
        chat: Some(Chat {
            pane: "w1:p2".into(),
            reviews: Some(ChatReviews {
                pr_number: None,
                can_fix_all: true,
                incomplete: true,
                has_local_reviews: true,
                has_remote_services: false,
                findings: vec![local_finding],
                ..ChatReviews::default()
            }),
            labels: ChatLabels {
                review_open_count: "1 open".into(),
                review_footer: "Review agent".into(),
                review_clear: "Clear".into(),
                ..ChatLabels::default()
            },
            ..Chat::default()
        }),
        ..State::default()
    };

    let nodes = section(&mut module, &state, now);
    let Node::Row(header) = &nodes[0] else {
        panic!("expected header row");
    };
    assert!(
        header
            .children
            .iter()
            .any(|node| matches!(node, Node::Button(b) if b.action == Action::ChatDraftAllReviews)),
        "Fix all stays enabled when local agent findings exist"
    );

    fn has_action(node: &Node, check: &impl Fn(&Action) -> bool) -> bool {
        match node {
            Node::Button(b) => check(&b.action),
            Node::Row(c) | Node::Column(c) => {
                c.action.as_ref().is_some_and(check)
                    || c.children.iter().any(|child| has_action(child, check))
            }
            _ => false,
        }
    }
    let body_nodes = body(&mut module, &state, now);
    assert!(body_nodes.iter().any(|n| has_action(n, &|a| {
        *a == Action::ChatToggleReviewResolved("code-review:f-1".into())
    })));
    assert!(
        body_nodes
            .iter()
            .any(|n| has_action(n, &|a| *a == Action::ChatClearLocalReviews))
    );
    assert!(
        !body_nodes
            .iter()
            .any(|n| has_action(n, &|a| *a == Action::ChatRefreshReviews)),
        "Refresh hides when no remote review service is active"
    );

    // From the click until the answer, neither takes another one.
    fn disabled(node: &Node, wanted: &str) -> Option<bool> {
        match node {
            Node::Button(b) if b.id.as_deref() == Some(wanted) => Some(b.disabled),
            Node::Row(c) | Node::Column(c) => {
                c.children.iter().find_map(|child| disabled(child, wanted))
            }
            _ => None,
        }
    }
    let states = |nodes: &[Node]| {
        ["chat-rail-review-issue-toggle-0", "chat-rail-review-clear"]
            .map(|id| nodes.iter().find_map(|node| disabled(node, id)))
    };
    assert_eq!(states(&body_nodes), [Some(false); 2]);
    let reviews = state.chat.as_mut().unwrap().reviews.as_mut().unwrap();
    reviews.clearing = true;
    reviews.findings[0].updating = true;
    assert_eq!(states(&body(&mut module, &state, now)), [Some(true); 2]);
}
