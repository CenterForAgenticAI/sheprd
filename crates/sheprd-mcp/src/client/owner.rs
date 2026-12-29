//! The app a list of MCP servers belongs to.

/// What ties a list of servers, its sign-ins and its gateway to one app.
/// Two apps on a computer each have their own: sharing a keyring entry, one
/// would read and overwrite what the other saved.
#[derive(Debug, PartialEq, Eq)]
pub struct Owner {
    /// What people call the app. Servers it registers with show this too.
    pub name: &'static str,
    /// The system keyring's service for its credentials.
    pub keyring: &'static str,
    /// What the keyring shows beside it.
    pub keyring_label: &'static str,
    /// Whether this build has a stable signature. An unsigned one is asked
    /// about by the macOS Keychain on every rebuild, so it uses a private
    /// file beside the list instead.
    pub signed: bool,
    /// What its gateway calls itself to an agent. Differs per app, as an
    /// agent may be given two.
    pub gateway: &'static str,
    /// What the servers it connects to know it by.
    pub client: &'static str,
    /// Where its people change these servers, as they find it.
    pub settings: &'static str,
    /// The scheme of links back to the app, if it opens any.
    pub scheme: Option<&'static str>,
    /// SVG shown when the browser returns from a sign-in.
    pub logo: Option<&'static str>,
    /// Its published client metadata document, for authorization servers
    /// that read one instead of registering clients.
    pub client_metadata: Option<&'static str>,
}

/// Sheprd's own.
pub static SHEPRD: Owner = Owner {
    name: "Sheprd",
    keyring: "org.sheprd.mcp",
    keyring_label: "Sheprd MCP servers",
    signed: sheprd_credentials::RELEASE_BUILD,
    gateway: "sheprd-gateway",
    client: "sheprd",
    settings: "Settings > MCP",
    scheme: Some("sheprd"),
    logo: Some(super::oauth::LOGO),
    client_metadata: Some(super::oauth::CLIENT_METADATA_URL),
};
