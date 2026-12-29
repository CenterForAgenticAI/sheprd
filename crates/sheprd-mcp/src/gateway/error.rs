#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Waiting for the sign-in’s home computer. Move sign-in here in Settings > MCP.")]
    Home,
    #[error("Invalid MCP server settings. Check the name, transport and authentication options.")]
    Invalid,
    #[error("Use an absolute executable path for an MCP command that receives secrets.")]
    SecretCommand,
    #[error("The server already exists or its settings changed. Reload and retry.")]
    Changed,
    #[error("MCP settings are unavailable")]
    Path(#[from] sheprd_client::local_path::PathError),
    #[error("MCP I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid MCP settings file")]
    Config(#[from] toml::de::Error),
    #[error("Could not encode MCP settings")]
    Encode(#[from] toml::ser::Error),
    #[error("Invalid MCP message")]
    Json(#[from] serde_json::Error),
    #[error("MCP credential store: {0}")]
    Store(#[from] sheprd_credentials::Error),
    #[error("Sign in again in Settings > MCP")]
    SignIn,
    #[error("Enter the client secret in Settings > MCP")]
    NeedsClientSecret,
    #[error(
        "The sign-in service refused this app. Check its client ID, secret and scopes in Settings > MCP"
    )]
    ClientRefused,
    #[error("The server needs more access for this. Sign in again in Settings > MCP to allow it")]
    MoreAccess,
    #[error(
        "The server refused this: the sign-in or key lacks the access it needs. Check its permissions at the provider"
    )]
    AccessDenied,
    #[error("MCP server did not respond in time")]
    Timeout,
    #[error("MCP service limit exceeded")]
    Limit,
    #[error("MCP request failed")]
    Remote,
    #[error(transparent)]
    Client(#[from] crate::client::Error),
    #[error(transparent)]
    Server(#[from] crate::Error),
}
impl Error {
    /// The same for the people and agents of `owner`, whose settings are not
    /// Sheprd's, nor its other ways to keep a secret.
    pub fn told(&self, owner: &crate::client::Owner) -> String {
        if owner == &crate::client::SHEPRD {
            return self.to_string();
        }
        match self {
            Self::Store(_) => format!(
                "{} cannot use the place its sign-ins are kept: unlock the system's keyring, then try again",
                owner.name
            ),
            error => error
                .to_string()
                .replace(crate::client::SHEPRD.settings, owner.settings),
        }
    }
}
pub type Result<T> = std::result::Result<T, Error>;
