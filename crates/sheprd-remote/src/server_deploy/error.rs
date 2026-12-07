pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("DigitalOcean rejected the API token. Check its permissions and try again.")]
    Auth,
    #[error("Server setup failed: {0}")]
    BootstrapFailed(String),
    #[error("The server did not finish bootstrapping within {minutes} minutes.")]
    BootstrapTimeout { minutes: u64 },
    #[error("Cancelled.")]
    Cancelled,
    #[error("Could not generate random secrets for deployment.")]
    Entropy(#[source] getrandom::Error),
    #[error("DigitalOcean returned an unexpected response: {0}")]
    Format(String),
    #[error("Invalid custom domain: {0}")]
    InvalidDomain(String),
    #[error("Invalid server name: {0}")]
    InvalidName(String),
    #[error("Invalid DigitalOcean API token.")]
    InvalidToken,
    #[error("Could not reach DigitalOcean: {0}")]
    Network(String),
    #[error("No public IPv4 address was assigned to the droplet in time.")]
    NoPublicIp,
    #[error("DigitalOcean sign-in failed: {0}")]
    OAuth(String),
    #[error("Could not read pinned herdr-core release metadata.")]
    PinnedCore(#[from] crate::core_install::Error),
    #[error("DigitalOcean API error ({status}): {message}")]
    Provider { status: u16, message: String },
    #[error("No droplet size is available in region {region}.")]
    UnavailableSize { region: String },
    // keep-sorted end
}

impl Error {
    pub(crate) fn provider(status: u16, message: impl Into<String>) -> Self {
        if status == 401 || status == 403 {
            return Self::Auth;
        }
        Self::Provider {
            status,
            message: message.into(),
        }
    }
}
