//! What is on the card: games and apps.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

const SYSTEMS: &str = include_str!("../../../assets/systems.txt");
const APPS: &str = include_str!("../../../assets/apps.txt");

/// A console Ramp can play.
#[derive(Debug, PartialEq)]
pub struct Console {
    /// Folder under Roms, the same names Onion and spruceOS use.
    pub folder: &'static str,
    pub name: &'static str,
    extensions: &'static [&'static str],
}

pub const CONSOLES: [Console; 9] = [
    Console { folder: "GB", name: "Game Boy", extensions: &["gb", "zip", "7z"] },
    Console { folder: "GBC", name: "GB Color", extensions: &["gbc", "gb", "zip", "7z"] },
    Console { folder: "GBA", name: "GB Advance", extensions: &["gba", "zip", "7z"] },
    Console { folder: "FC", name: "NES", extensions: &["nes", "unf", "unif", "zip", "7z"] },
    Console { folder: "SFC", name: "SNES", extensions: &["sfc", "smc", "zip", "7z"] },
    Console { folder: "MD", name: "Genesis", extensions: &["md", "gen", "smd", "bin", "zip", "7z"] },
    Console { folder: "MS", name: "Master System", extensions: &["sms", "zip", "7z"] },
    Console { folder: "GG", name: "Game Gear", extensions: &["gg", "zip", "7z"] },
    // Not "bin": those belong to a cue file.
    Console { folder: "PS", name: "PlayStation", extensions: &["chd", "pbp", "cue", "m3u"] },
];

impl Console {
    pub fn drawing(&self) -> &'static str {
        lookup(SYSTEMS, self.folder).unwrap_or("cartridge")
    }

    /// Is this one of its games, going by the file name?
    pub fn plays(&self, path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| self.extensions.iter().any(|x| e.eq_ignore_ascii_case(x)))
    }
}

/// The drawing for a name in systems.txt or apps.txt.
fn lookup(table: &'static str, name: &str) -> Option<&'static str> {
    table
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .find(|(key, _)| key.trim().eq_ignore_ascii_case(name))
        .map(|(_, drawing)| drawing.trim())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub console: &'static Console,
    /// Path under Roms, such as "GB/Block Drop.gb".
    pub file: String,
    pub name: String,
}

impl Game {
    /// The game at a path under Roms, or None if it isn't one.
    pub fn from_file(file: &str) -> Option<Self> {
        let path = Path::new(file);
        let folder = path.components().next()?.as_os_str();
        let console = CONSOLES.iter().find(|c| c.folder == folder)?;
        let name = path.file_stem()?.to_str()?.to_owned();
        console.plays(path).then(|| Game { console, file: file.to_owned(), name })
    }

    /// Where RetroArch keeps what it saves on leaving a game: "auto" for the
    /// exact spot, "auto.png" for a picture of it. It sorts by the game's folder.
    pub fn state(&self, card: &Path, kind: &str) -> PathBuf {
        self.saved(card, "States", &format!("state.{kind}"))
    }

    /// What the game itself saves, as a cartridge would.
    pub fn save(&self, card: &Path) -> PathBuf {
        self.saved(card, "Games", "srm")
    }

    fn saved(&self, card: &Path, kind: &str, extension: &str) -> PathBuf {
        let folder = Path::new(&self.file).parent().and_then(Path::file_name).unwrap_or_default();
        card.join("Saves").join(kind).join(folder).join(format!("{}.{extension}", self.name))
    }

    /// Box art: Roms/<console>/Imgs/<game>.png or .jpg.
    pub fn art(&self, roms: &Path) -> Option<PathBuf> {
        let folder = roms.join(self.console.folder).join("Imgs");
        ["png", "jpg"].iter().map(|e| folder.join(format!("{}.{e}", self.name))).find(|p| p.is_file())
    }
}

/// Every console's games, in the order above; consoles without games are left out.
pub fn games(roms: &Path) -> Vec<(&'static Console, Vec<Game>)> {
    CONSOLES
        .iter()
        .filter_map(|console| {
            let mut found = Vec::new();
            scan(roms, &roms.join(console.folder), &mut found);
            found.sort_by_cached_key(|g: &Game| (g.name.to_lowercase(), g.file.clone()));
            (!found.is_empty()).then_some((console, found))
        })
        .collect()
}

fn scan(roms: &Path, folder: &Path, found: &mut Vec<Game>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        // A Mac leaves a "._" file beside every file it copies to a card.
        if name.to_string_lossy().starts_with('.') || name == "Imgs" {
            continue;
        }
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            scan(roms, &path, found);
        } else if let Some(game) = path.strip_prefix(roms).ok().and_then(Path::to_str).and_then(Game::from_file) {
            found.push(game);
        }
    }
}

/// An app: a folder under Apps with a launch.sh in it, or Send Games.
#[derive(Clone, Debug)]
pub struct App {
    pub folder: PathBuf,
    pub name: String,
    pub description: String,
    pub drawing: &'static str,
}

/// The optional app.json beside launch.sh.
#[derive(Default, Deserialize)]
#[serde(default)]
struct About {
    name: Option<String>,
    description: String,
}

pub fn apps(folder: &Path) -> Vec<App> {
    let mut found: Vec<App> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.join("launch.sh").is_file())
        .filter_map(|path| {
            let folder_name = path.file_name()?.to_str()?.to_owned();
            let about: About =
                fs::read(path.join("app.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            Some(App {
                drawing: lookup(APPS, &folder_name).unwrap_or("crate"),
                name: about.name.unwrap_or(folder_name),
                description: about.description,
                folder: path,
            })
        })
        .collect();
    found.sort_by_cached_key(|a| a.name.to_lowercase());
    // Ours, a screen of the menu and not a folder.
    found.insert(
        0,
        App {
            folder: PathBuf::new(),
            name: "Send Games".into(),
            description: "From a computer on the same Wi-Fi".into(),
            drawing: "network",
        },
    );
    found
}
