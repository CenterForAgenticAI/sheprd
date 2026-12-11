use super::*;

#[test]
fn chapter_names_round_trip_and_match_serde() {
    for chapter in TourChapter::ALL {
        assert_eq!(TourChapter::parse(chapter.name()), Some(*chapter));
        assert_eq!(
            serde_json::to_value(chapter).unwrap(),
            serde_json::json!(chapter.name())
        );
        assert_eq!(TourChapter::ALL[chapter.index()], *chapter);
    }
    assert_eq!(TourChapter::parse("Welcome"), None);
    assert_eq!(TourChapter::parse(""), None);
}

#[test]
fn tour_takes_an_optional_chapter_and_refuses_extra_fields() {
    let request = Request::Ui(Call {
        caller: Caller::default(),
        op: UiOp::Tour {
            chapter: Some(TourChapter::PullRequests),
        },
    });
    let text = serde_json::to_string(&request).unwrap();
    assert!(text.contains(r#""chapter":"pull-requests""#), "{text}");
    assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
    let bare: Request =
        serde_json::from_str(r#"{"method":"ui","caller":{},"op":{"op":"tour"}}"#).unwrap();
    assert_eq!(
        bare,
        Request::Ui(Call {
            caller: Caller::default(),
            op: UiOp::Tour { chapter: None },
        })
    );
    for invalid in [
        r#"{"method":"ui","caller":{},"op":{"op":"tour","chapter":"nope"}}"#,
        r#"{"method":"ui","caller":{},"op":{"op":"tour","step":2}}"#,
    ] {
        assert!(
            serde_json::from_str::<Request>(invalid).is_err(),
            "{invalid}"
        );
    }
}
