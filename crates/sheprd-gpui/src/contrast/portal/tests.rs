use super::*;

#[test]
fn appearance_contrast_u32_maps_one_to_high_and_zero_or_unknown_to_false() {
    assert!(!parse_appearance_contrast(0));
    assert!(parse_appearance_contrast(1));
    assert!(!parse_appearance_contrast(2));
    assert!(!parse_appearance_contrast(u32::MAX));
}

#[test]
fn portal_contrast_tracks_standard_appearance_live_transitions() {
    let mut state = PortalContrast::default();
    assert!(!state.high_contrast());
    assert!(!state.has_appearance());

    // Initial read of 0 records presence without changing the effective state.
    assert_eq!(state.apply(SettingUpdate::Appearance(false)), None);
    assert!(state.has_appearance());
    assert!(!state.high_contrast());

    // Turning high contrast on reports a transition.
    assert_eq!(state.apply(SettingUpdate::Appearance(true)), Some(true));
    assert!(state.high_contrast());

    // Duplicate update reports no transition.
    assert_eq!(state.apply(SettingUpdate::Appearance(true)), None);

    // Turning high contrast off reports a transition back to false.
    assert_eq!(state.apply(SettingUpdate::Appearance(false)), Some(false));
    assert!(!state.high_contrast());
}

#[test]
fn portal_contrast_uses_gnome_fallback_when_appearance_is_absent() {
    let mut state = PortalContrast::default();

    assert_eq!(state.apply(SettingUpdate::GnomeFallback(true)), Some(true));
    assert!(!state.has_appearance());
    assert!(state.high_contrast());

    // Duplicate fallback update reports no transition.
    assert_eq!(state.apply(SettingUpdate::GnomeFallback(true)), None);

    // Fallback toggling off clears high contrast.
    assert_eq!(
        state.apply(SettingUpdate::GnomeFallback(false)),
        Some(false)
    );
    assert!(!state.high_contrast());

    // Fallback toggling back on raises it again.
    assert_eq!(state.apply(SettingUpdate::GnomeFallback(true)), Some(true));
    assert!(state.high_contrast());
}

#[test]
fn portal_contrast_prefers_standard_appearance_over_gnome_fallback() {
    let mut state = PortalContrast::default();

    // GNOME fallback turns high contrast on while appearance.contrast is absent.
    assert_eq!(state.apply(SettingUpdate::GnomeFallback(true)), Some(true));
    assert!(state.high_contrast());

    // Once standard appearance.contrast arrives, it takes precedence.
    assert_eq!(state.apply(SettingUpdate::Appearance(false)), Some(false));
    assert!(state.has_appearance());
    assert!(!state.high_contrast());

    // Further GNOME fallback updates do not override standard appearance.
    assert_eq!(state.apply(SettingUpdate::GnomeFallback(true)), None);
    assert!(!state.high_contrast());

    // Standard appearance turning on takes effect; GNOME turning off does not lower it.
    assert_eq!(state.apply(SettingUpdate::Appearance(true)), Some(true));
    assert_eq!(state.apply(SettingUpdate::GnomeFallback(false)), None);
    assert!(state.high_contrast());

    // Standard appearance turning off takes effect immediately even if GNOME stayed true.
    assert_eq!(state.apply(SettingUpdate::GnomeFallback(true)), None);
    assert_eq!(state.apply(SettingUpdate::Appearance(false)), Some(false));
    assert!(!state.high_contrast());
}
