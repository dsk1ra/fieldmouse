//! What has to be remembered on the computer: the settings the mouse can't report, and profiles.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::device::{Error, Result};
use crate::protocol::{Buttons, Light, Settings};
use crate::simulator;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// None until set from this computer: the mouse can't say what it shows.
    pub light: Option<Light>,
    pub buttons: Option<Buttons>,
    /// The polling rate to return to after High Efficiency Mode.
    pub polling: Option<u16>,
    pub profiles: BTreeMap<String, Settings>,
}

/// $XDG_CONFIG_HOME, or ~/.config
pub fn config_home() -> PathBuf {
    let set = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|path| path.is_absolute());
    set.unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".config"))
}

impl Config {
    fn path() -> PathBuf {
        config_home().join("fieldmouse/config.json")
    }

    pub fn load() -> Result<Self> {
        if let Some(hardware) = simulator::shared() {
            return Ok(simulator::locked(&hardware).config.clone());
        }
        let path = Self::path();
        let failed =
            |error: &dyn std::fmt::Display| Error::Other(format!("Can't read {}: {error}", path.display()));
        match fs::read_to_string(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(failed(&error)),
            Ok(text) => {
                let config: Self = serde_json::from_str(&text).map_err(|error| failed(&error))?;
                config.light.as_ref().map_or(Ok(()), Light::check)?;
                config.profiles.values().try_for_each(Settings::check)?;
                Ok(config)
            }
        }
    }

    /// Change the file. It is replaced in one step, so a crash can't leave half of it.
    pub fn update(change: impl FnOnce(&mut Self)) -> Result<()> {
        if let Some(hardware) = simulator::shared() {
            change(&mut simulator::locked(&hardware).config);
            return Ok(());
        }
        let mut config = Self::load()?;
        change(&mut config);
        let path = Self::path();
        let new = path.with_extension(format!("{}.new", std::process::id()));
        let text = serde_json::to_string_pretty(&config).unwrap() + "\n";
        fs::create_dir_all(path.parent().unwrap())
            .and_then(|()| fs::write(&new, text))
            .and_then(|()| fs::rename(&new, &path))
            .map_err(|error| Error::Other(format!("Can't write {}: {error}", path.display())))
    }
}
