//! Host policy shared by the desktop and the standalone host command.
use crate::{Error, Result};
use serde::Deserialize;
use sheprd_client::{local_path, settings_files};
use std::path::Path;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub replicate: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            replicate: true,
        }
    }
}

impl Settings {
    /// Read only the Traces section, without creating or migrating GUI files.
    pub fn load() -> Result<Self> {
        Self::read(&local_path::config_dir()?)
    }

    pub(crate) fn read(dir: &Path) -> Result<Self> {
        #[derive(Deserialize)]
        struct File {
            #[serde(default)]
            traces: Settings,
        }
        for dir in [Some(dir.to_owned()), local_path::legacy_config_dir_for(dir)]
            .into_iter()
            .flatten()
        {
            let base = dir.join("config-gpui.toml");
            for path in [settings_files::overrides_path(&base), base.clone()] {
                let Some(text) = settings_files::read(&path).map_err(|source| Error::Io {
                    path: path.clone(),
                    source,
                })?
                else {
                    continue;
                };
                if path == base && settings_files::personal(&text).is_none() {
                    return Ok(Self::default());
                }
                return Ok(toml::from_str::<File>(&text)
                    .map_err(|source| Error::Settings {
                        path,
                        source: Box::new(source),
                    })?
                    .traces);
            }
        }
        Ok(Self::default())
    }
}
