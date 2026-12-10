use super::*;

fn read_back(labels: &[(String, String)]) -> Vec<Request> {
    Request::all(labels)
}

#[test]
fn opens_round_trip_through_labels() {
    let id = new_id();
    for (address, focus) in [
        ("https://example.test/a?b=c", true),
        ("/tmp/my%20page/approval.html", false),
    ] {
        let action = Action::Open {
            address: address.to_owned(),
            focus,
        };
        let labels = request_labels(&id, &action).unwrap();
        assert!(labels.iter().all(|(name, _)| is_request_token(name)));
        let requests = read_back(&labels);
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].id, id);
        assert_eq!(requests[0].pane, None);
        assert_eq!(requests[0].action, action);
    }
}

#[test]
fn long_addresses_split_into_parts_and_too_long_ones_are_refused() {
    let longest = format!("/tmp/{}", "a".repeat(CHUNK * URL_CHUNKS - 5));
    let action = Action::Open {
        address: longest.clone(),
        focus: false,
    };
    let labels = request_labels("1-a", &action).unwrap();
    assert_eq!(labels.len(), 1 + URL_CHUNKS);
    assert!(
        labels
            .iter()
            .all(|(_, value)| value.chars().count() <= CHUNK)
    );
    assert_eq!(read_back(&labels)[0].action, action);
    let over = Action::Open {
        address: format!("{longest}a"),
        focus: false,
    };
    assert!(request_labels("1-a", &over).is_none());
    let empty = Action::Open {
        address: String::new(),
        focus: false,
    };
    assert!(request_labels("1-a", &empty).is_none());
}

#[test]
fn reloads_round_trip_and_feedback_is_not_forwarded() {
    let labels = request_labels("1-a", &Action::Reload).unwrap();
    assert_eq!(labels, tokens(&[("herdr-gpui-1-a", "reload")]));
    assert_eq!(read_back(&labels)[0].action, Action::Reload);
    assert!(request_labels("1-a", &Action::Feedback { wait_seconds: 5 }).is_none());
}

#[test]
fn ids_name_tokens() {
    let id = new_id();
    assert!(valid_id(&id), "{id}");
    assert!(request_labels("bad_id", &Action::Reload).is_none());
    assert!(request_labels(&"a".repeat(40), &Action::Reload).is_none());
}
