use super::{DisplayDescriptor, DisplayKind, aspect};

fn android(width: Option<u32>, height: Option<u32>) -> DisplayDescriptor {
    DisplayDescriptor {
        id: "android:emulator-5554".into(),
        kind: DisplayKind::AndroidDevice,
        label: "Pixel".into(),
        state: "device".into(),
        online: true,
        serial: Some("emulator-5554".into()),
        model: None,
        transport: None,
        width,
        height,
    }
}

#[test]
fn the_screen_takes_the_frames_shape_then_discoverys_then_a_phones() {
    let known = android(Some(1080), Some(2400));
    assert_eq!(aspect((800, 400), &known), 2.);
    assert_eq!(aspect((0, 0), &known), 1080. / 2400.);
    assert_eq!(aspect((0, 0), &android(None, None)), 9. / 19.5);
}
