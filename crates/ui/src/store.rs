//! What Ramp remembers, as JSON files on the card.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const FILE: &str = "Saves/Yinz/settings.json";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    /// 0 to 20.
    pub volume: u8,
    /// 1 to 10.
    pub brightness: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self { theme: crate::theme::THEMES[0].to_owned(), volume: 10, brightness: 7 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Level {
    Volume,
    Brightness,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Volume => "Volume",
            Level::Brightness => "Brightness",
        }
    }

    pub fn max(self) -> u8 {
        match self {
            Level::Volume => 20,
            Level::Brightness => 10,
        }
    }
}

impl Settings {
    pub fn load(card: &Path) -> Self {
        load(&card.join(FILE))
    }

    pub fn save(&self, card: &Path) {
        // A full or locked card must not stop anyone playing.
        if let Err(e) = save(&card.join(FILE), self) {
            eprintln!("Can't save the settings: {e}");
        }
    }

    pub fn level(&self, level: Level) -> u8 {
        match level {
            Level::Volume => self.volume,
            Level::Brightness => self.brightness,
        }
    }

    /// One step up or down, within limits. The screen never goes fully dark.
    pub fn step(&mut self, level: Level, up: bool) {
        let (value, min) = match level {
            Level::Volume => (&mut self.volume, 0),
            Level::Brightness => (&mut self.brightness, 1),
        };
        *value = if up { (*value + 1).min(level.max()) } else { (*value).max(min + 1) - 1 };
    }
}

/// Read a file. A missing one gives the default. So does a damaged one, which
/// is kept as `<name>.broken` so that saving doesn't destroy it.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(bytes) = fs::read(path) else { return T::default() };
    serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        let _ = fs::rename(path, path.with_extension("broken"));
        T::default()
    })
}

/// Write a file so that losing power leaves the old one or the new one.
pub fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let temp = path.with_extension("tmp");
    let mut file = File::create(&temp)?;
    file.write_all(&serde_json::to_vec_pretty(value)?)?;
    file.sync_all()?;
    fs::rename(temp, path)
}
