use super::*;

#[test]
fn a_pairing_link_is_moved_to_the_address_the_phone_reaches() {
    assert_eq!(
        crate::demo::phone::rehost(
            "https://192.168.1.5:7443/pair#t=abc&fp=def",
            "127.0.0.1:7643"
        ),
        "https://127.0.0.1:7643/pair#t=abc&fp=def"
    );
    assert_eq!(crate::demo::phone::rehost("not a link", "x"), "not a link");
}

#[test]
fn a_profile_remembers_how_a_phone_reaches_it() {
    let home = tempfile::tempdir().unwrap();
    let profile = Profile::new(home.path().join("1-1"));
    profile.create().unwrap();
    assert_eq!(profile.phone(), None);
    profile
        .set_phone(crate::demo::phone::Reach::Network)
        .unwrap();
    assert_eq!(profile.phone(), Some(crate::demo::phone::Reach::Network));
    assert_eq!(profile.phone_port(), None);
    std::fs::write(profile.root().join("phone-port"), "7443").unwrap();
    assert_eq!(profile.phone_port(), Some(7443));
    profile.clear_phone().unwrap();
    assert_eq!(profile.phone(), None);
    assert_eq!(profile.phone_port(), None);
    // Clearing when already absent is a no-op.
    profile.clear_phone().unwrap();
}
