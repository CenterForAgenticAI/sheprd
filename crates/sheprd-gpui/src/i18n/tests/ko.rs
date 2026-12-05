use super::*;

#[test]
fn korean_is_available_and_formats_messages() {
    let locale: Locale = "ko".parse().unwrap();
    assert!(available().contains(&locale));
    assert_eq!(endonym(&locale), "한국어");
    show(&locale);

    assert_eq!(fl!("settings-title"), "설정");
    assert_eq!(
        fl!("settings-theme-count", shown = 3, total = 9),
        "테마 \u{2068}9\u{2069}개 중 \u{2068}3\u{2069}개"
    );
    // Unlike the catalogs offered only through System, Korean covers every
    // window, Security among them.
    assert_eq!(fl!("security-title"), "보안");
}

#[test]
fn korean_resolves_through_system_and_direct_selection() {
    let korean: Locale = "ko".parse().unwrap();
    for tag in ["ko", "ko-KR"] {
        let requested = [tag.parse().unwrap()];
        assert_eq!(resolve(&Language::System, &requested), korean);
        assert_eq!(
            resolve(&Language::Locale(requested[0].clone().into()), &requested),
            korean
        );
    }
}
