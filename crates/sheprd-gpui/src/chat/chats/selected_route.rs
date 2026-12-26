/// Which endpoint route owns `Surface::Herdr` lookups in [`Chats`].
#[derive(Default)]
pub(super) enum SelectedRoute {
    /// No window route filter set (unit tests exercising `Chats` directly).
    #[default]
    Any,
    /// Only the selected endpoint's route is foreground; other hosts'
    /// `Surface::Herdr` chats sync in the background without colliding on
    /// `pane_id`.
    Only(Option<crate::chat::Route>),
}
