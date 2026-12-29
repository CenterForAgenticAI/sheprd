use super::*;
use crate::settings_window::Place;

/// Local's row is this computer; a saved host's is the host itself, however
/// many of its sessions are listed.
#[gpui::test]
fn each_menu_opens_the_settings_of_its_own_host(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        add_host(&mut view);
        view
    });
    for actions in [
        SSH_ACTIONS,
        super::super::WSL_ACTIONS,
        super::super::LOCAL_ACTIONS,
        super::super::LOCAL_ACTIONS_WITH_REMOTES,
    ] {
        assert!(actions.contains(&(Action::Settings, "host-menu-settings")));
    }
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.settings_place(crate::endpoint::LOCAL),
            Some(Place::Here)
        );
        let Some(Place::Host(place)) = view.settings_place(HOST) else {
            panic!("the host has settings of its own");
        };
        assert_eq!(
            place.host,
            sheprd_client::RemoteHost::Ssh("penso@box".into())
        );
        assert_eq!(place.label, "m5max-ms");
        assert_eq!(view.settings_place("ssh:gone"), None);
    });
}
