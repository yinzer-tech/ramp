//! What Ramp remembers, as JSON files on the card.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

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
