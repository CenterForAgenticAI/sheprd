//! Why no update password could be read from standard input.

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("No password on standard input; pipe it in")]
    Empty,
    #[error("Could not read the password from standard input")]
    Read(#[source] std::io::Error),
    #[error("Standard input is a terminal; pipe the password in so it is not shown")]
    Terminal,
    #[error("The password on standard input is not text")]
    Text,
    #[error("Standard input holds more than {} bytes", super::MAX_INPUT)]
    TooLong,
    // keep-sorted end
}
