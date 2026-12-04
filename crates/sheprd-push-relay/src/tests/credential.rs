use super::*;
use crate::credential::LIFETIME_S;

#[test]
fn a_credential_says_what_it_was_issued_for() {
    let text = issuer().issue(PHONE, Host::Sandbox, NOW_S);
    let credential = issuer().check(&text).unwrap();
    assert_eq!(credential.device, PHONE);
    assert_eq!(credential.environment, Host::Sandbox);
    assert_eq!(credential.expires_s, NOW_S + LIFETIME_S);
}

#[test]
fn another_secret_or_a_changed_byte_is_refused() {
    let text = issuer().issue(PHONE, Host::Production, NOW_S);
    assert!(Issuer::new(&[6; 32]).unwrap().check(&text).is_none());

    let bytes = URL_SAFE_NO_PAD.decode(&text).unwrap();
    for at in 0..bytes.len() {
        let mut changed = bytes.clone();
        changed[at] ^= 1;
        let changed = URL_SAFE_NO_PAD.encode(changed);
        assert!(issuer().check(&changed).is_none(), "{at}");
    }
}

#[test]
fn malformed_text_is_refused() {
    let text = issuer().issue(PHONE, Host::Production, NOW_S);
    for bad in ["", "not base64!", "AAAA", &text[..text.len() - 4]] {
        assert!(issuer().check(bad).is_none(), "{bad}");
    }
}

#[test]
fn a_credential_names_its_app_and_one_from_before_names_none() {
    let app = AppId::of("FGHIJ67890.com.example.notes");
    let text = issuer().issue_app(PHONE, app, Host::Sandbox, NOW_S);
    let credential = issuer().check(&text).unwrap();
    assert_eq!(credential.app, Some(app));
    assert_eq!(credential.device, PHONE);
    assert_eq!(credential.environment, Host::Sandbox);
    assert_eq!(credential.expires_s, NOW_S + LIFETIME_S);

    let before = issuer().issue(PHONE, Host::Sandbox, NOW_S);
    assert_eq!(
        URL_SAFE_NO_PAD.decode(&before).unwrap().len(),
        16 + 1 + 8 + 32
    );
    assert_eq!(
        URL_SAFE_NO_PAD.decode(&text).unwrap().len(),
        16 + 1 + 8 + 8 + 32
    );
    assert_eq!(issuer().check(&before).unwrap().app, None);
}

#[test]
fn a_credentials_app_cannot_be_changed_or_cut_off() {
    let app = AppId::of("FGHIJ67890.com.example.notes");
    let text = issuer().issue_app(PHONE, app, Host::Production, NOW_S);
    let bytes = URL_SAFE_NO_PAD.decode(&text).unwrap();
    for at in 0..bytes.len() {
        let mut changed = bytes.clone();
        changed[at] ^= 1;
        assert!(
            issuer().check(&URL_SAFE_NO_PAD.encode(changed)).is_none(),
            "{at}"
        );
    }
    // Without its app, or with another's in its place, the MAC fails.
    let (facts, mac) = bytes.split_at(bytes.len() - 32);
    let cut = [&facts[..facts.len() - 8], mac].concat();
    assert!(issuer().check(&URL_SAFE_NO_PAD.encode(cut)).is_none());
    let other = AppId::of("ABCDE12345.so.pen.herdr.remote");
    let swapped = [&facts[..facts.len() - 8], other.bytes(), mac].concat();
    assert!(issuer().check(&URL_SAFE_NO_PAD.encode(swapped)).is_none());
}
