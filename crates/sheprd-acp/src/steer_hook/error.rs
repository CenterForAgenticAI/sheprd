use std::{io, path::PathBuf};

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("no home directory to install the steering hook in")]
    NoHome,
    #[error("could not locate this `sheprd-acp` binary")]
    NoBinary(#[source] io::Error),
    #[error("path `{}` must be absolute and UTF-8", .0.display())]
    Path(PathBuf),
    #[error("could not read or write `{}`", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("`{}` is not valid JSON (comments/JSONC are not edited automatically)", path.display())]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("`{}` has an unexpected shape: expected {expected}", path.display())]
    Shape {
        path: PathBuf,
        expected: &'static str,
    },
}
