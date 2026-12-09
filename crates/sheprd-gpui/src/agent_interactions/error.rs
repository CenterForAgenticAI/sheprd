//! Typed errors for agent interactions and the secret-safe vault.

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The confined writer (`sheprd_credentials::writer`) refused or failed.
    #[error(transparent)]
    Vault(#[from] sheprd_credentials::writer::Error),
}
