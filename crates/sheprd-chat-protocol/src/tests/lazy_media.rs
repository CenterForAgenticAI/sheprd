use serde_json::json;

use super::*;

const PNG_B64: &str = "iVBORw0KGgo=";

#[test]
fn hello_capabilities_default_and_omit_when_disabled() {
    let legacy: ClientMessage = serde_json::from_value(json!({
        "type": "hello",
        "client": "gui",
        "revision": REVISION,
        "since": null,
        "version": VERSION,
    }))
    .unwrap();
    assert_eq!(
        legacy,
        ClientMessage::Hello {
            client: ClientKind::Gui,
            revision: REVISION,
            since: None,
            version: VERSION,
            drafts: false,
            auth: false,
            viewed: false,
            reports: false,
            roles: false,
            time_limits: false,
            initial_tail: 0,
            lazy_media: false,
        }
    );
    let encoded_legacy = serde_json::to_value(&legacy).unwrap();
    assert!(encoded_legacy.get("initial_tail").is_none());
    assert!(encoded_legacy.get("lazy_media").is_none());

    let opted_in = ClientMessage::Hello {
        client: ClientKind::Gui,
        revision: REVISION,
        since: None,
        version: VERSION,
        drafts: false,
        auth: false,
        viewed: false,
        reports: false,
        roles: false,
        time_limits: false,
        initial_tail: 64,
        lazy_media: true,
    };
    let encoded = serde_json::to_value(&opted_in).unwrap();
    assert_eq!(encoded["initial_tail"], 64);
    assert_eq!(encoded["lazy_media"], true);
    assert_eq!(
        serde_json::from_value::<ClientMessage>(encoded).unwrap(),
        opted_in
    );
}

#[test]
fn lazy_image_ref_validation_and_strict_non_lazy_rejection() {
    let image = Image::new("image/png", PNG_B64.to_owned()).unwrap();
    assert!(image.validate(false));
    assert!(image.validate(true));
    assert!(!image.is_lazy());

    let (expected_id, expected_len) = image.content_meta().unwrap();
    assert!(valid_media_id(&expected_id));
    assert_eq!(expected_len, 8);
    assert_eq!(expected_id, sha256_hex(&image.decode_bytes().unwrap()));

    let lazy = image.to_lazy_ref().unwrap();
    assert!(lazy.data.is_empty());
    assert_eq!(lazy.id.as_deref(), Some(expected_id.as_str()));
    assert_eq!(lazy.byte_len, Some(expected_len));
    assert!(lazy.is_lazy());
    assert!(
        !lazy.validate(false),
        "non-lazy clients must never accept empty image data"
    );
    assert!(lazy.validate(true));

    let wire = serde_json::to_value(&lazy).unwrap();
    assert!(wire.get("data").is_none());
    assert_eq!(wire["mime_type"], "image/png");
    assert_eq!(wire["id"], expected_id);
    assert_eq!(wire["byte_len"], expected_len);
    assert_eq!(serde_json::from_value::<Image>(wire).unwrap(), lazy);

    // Malformed media IDs must be rejected strictly.
    for bad in [
        "",
        "short",
        &expected_id.to_ascii_uppercase(),
        &format!("{expected_id}0"),
        "../etc/passwd",
        "../../../../../../../../../../../../../../../../../../../../etc/passwd",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde/",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde.",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdeg",
    ] {
        assert!(!valid_media_id(bad), "should reject {bad:?}");
        assert!(Image::lazy_ref(ImageType::Png, bad.to_owned(), Some(8)).is_none());
    }

    let empty_unidentified = Image {
        data: String::new(),
        kind: ImageType::Png,
        id: None,
        byte_len: None,
    };
    assert!(!empty_unidentified.is_lazy());
    assert!(!empty_unidentified.validate(false));
    assert!(!empty_unidentified.validate(true));
}

#[test]
fn load_media_command_and_media_response_round_trip() {
    let image = Image::new("image/png", PNG_B64.to_owned()).unwrap();
    let (media_id, _) = image.content_meta().unwrap();
    let cmd_id = CommandId::random();

    let request = ClientMessage::Command {
        command: Command::LoadMedia {
            id: media_id.clone(),
        },
        id: cmd_id,
    };
    let encoded = encode_frame(&request).unwrap();
    assert_eq!(
        read_frame::<_, ClientMessage>(&mut encoded.as_slice()).unwrap(),
        Some(request)
    );

    let found = ServerMessage::Media {
        id: cmd_id,
        media_id: media_id.clone(),
        image: Some(image),
    };
    let encoded = encode_frame(&found).unwrap();
    assert_eq!(
        read_frame::<_, ServerMessage>(&mut encoded.as_slice()).unwrap(),
        Some(found)
    );

    let missing = ServerMessage::Media {
        id: cmd_id,
        media_id,
        image: None,
    };
    let value = serde_json::to_value(&missing).unwrap();
    assert!(value.get("image").is_none());
    let encoded = encode_frame(&missing).unwrap();
    assert_eq!(
        read_frame::<_, ServerMessage>(&mut encoded.as_slice()).unwrap(),
        Some(missing)
    );
}
