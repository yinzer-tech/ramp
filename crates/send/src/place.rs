//! Where a sent file goes on the card.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::{fs, io, mem};

use ui::{CONSOLES, Console};

const BIOS: &str = "Bios";
/// Left free for saves.
pub const SPARE: u64 = 64 * 1024 * 1024;
/// Files on their way. A leading dot keeps them out of the menu.
const TEMP: &str = ".sending-";

/// The page's list of places.
pub fn options(consoles: &[&Console]) -> String {
    let mut out: String =
        consoles.iter().map(|c| format!("<option value=\"{}\">{}</option>", c.folder, c.name)).collect();
    out += &format!("<option value=\"{BIOS}\">BIOS files</option>");
    out
}

/// The path for a file sent to `to`, a console's folder or Bios.
pub fn find(card: &Path, consoles: &[&Console], to: &str, name: &str) -> Result<PathBuf, &'static str> {
    let name = clean_name(name).ok_or("That name can't be used")?;
    if to == BIOS {
        return Ok(card.join(BIOS).join(name));
    }
    let console = consoles.iter().find(|c| c.folder == to).ok_or("No such console")?;
    let folder = card.join("Roms").join(console.folder);
    let extension = Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    match extension.as_str() {
        "png" | "jpg" => Ok(folder.join("Imgs").join(Path::new(&name).with_extension(extension))),
        "jpeg" => Ok(folder.join("Imgs").join(Path::new(&name).with_extension("jpg"))),
        // Part of a disc, beside its cue file.
        "bin" if console.folder == "PS" => Ok(folder.join(name)),
        _ if console.plays(Path::new(&name)) => Ok(folder.join(name)),
        _ => Err("Not a game or picture for this console"),
    }
}

/// A name that is only a name, and that a FAT32 card accepts.
fn clean_name(name: &str) -> Option<String> {
    if name.contains(['/', '\\']) || name.chars().any(char::is_control) {
        return None;
    }
    let name: String = name.chars().map(|c| if "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let name = name.trim_start_matches(['.', ' ']).trim_end_matches(['.', ' ']);
    // FAT32 allows 255, and RetroArch adds to a name for its saves.
    (!name.is_empty() && name.encode_utf16().count() <= 200 && name.len() <= 230).then(|| name.to_owned())
}

/// A file on its way, removed unless it was given its real name.
pub struct Temp(pub PathBuf);

impl Temp {
    pub fn new(target: &Path) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        Self(target.with_file_name(format!("{TEMP}{}-{n}", std::process::id())))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Remove what was on its way when the power went.
pub fn clean(card: &Path) {
    let roms = card.join("Roms");
    let consoles = CONSOLES.iter().flat_map(|c| [roms.join(c.folder), roms.join(c.folder).join("Imgs")]);
    for folder in consoles.chain([card.join(BIOS)]) {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().starts_with(TEMP) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// Free space on the card, in bytes.
pub fn free(card: &Path) -> io::Result<u64> {
    let path = CString::new(card.as_os_str().as_bytes())?;
    // SAFETY: fills in the numbers it is given, for a path that ends in a zero.
    unsafe {
        let mut numbers: libc::statvfs = mem::zeroed();
        if libc::statvfs(path.as_ptr(), &mut numbers) != 0 {
            return Err(io::Error::last_os_error());
        }
        #[allow(clippy::unnecessary_cast)] // Smaller on a Mac.
        Ok(numbers.f_bavail as u64 * numbers.f_frsize as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_go_where_they_belong() {
        let all: Vec<_> = CONSOLES.iter().collect();
        let find = |to, name| find(Path::new("/card"), &all, to, name).map(|p| p.to_string_lossy().into_owned());
        let good = [
            ("GB", "Block Drop (USA).gb", "/card/Roms/GB/Block Drop (USA).gb"),
            ("GB", "Block Drop.PNG", "/card/Roms/GB/Imgs/Block Drop.png"),
            ("GB", "a.jpeg", "/card/Roms/GB/Imgs/a.jpg"),
            ("PS", "Disc: 1?.bin", "/card/Roms/PS/Disc_ 1_.bin"),
            ("SFC", "ポケット.zip", "/card/Roms/SFC/ポケット.zip"),
            ("GB", "..hidden.gb", "/card/Roms/GB/hidden.gb"),
            ("NGP", "Card Duel.ngc", "/card/Roms/NGP/Card Duel.ngc"),
            ("NEOGEO", "neogeo.zip", "/card/Roms/NEOGEO/neogeo.zip"),
            ("ARCADE", "pacman.zip", "/card/Roms/ARCADE/pacman.zip"),
            ("N64", "Kart.z64", "/card/Roms/N64/Kart.z64"),
            ("Bios", "scph1001.bin", "/card/Bios/scph1001.bin"),
        ];
        for (to, name, want) in good {
            assert_eq!(find(to, name).as_deref(), Ok(want));
        }
        let long = format!("{}.gb", "x".repeat(300));
        for name in ["../a.gb", "/etc/a.gb", "a\\b.gb", "a\n.gb", "..", "", " . ", "a.gba", "launch.sh", "gb", &long] {
            assert!(find("GB", name).is_err(), "{name}");
        }
        for to in ["", "..", "Imgs", "gb", "GB/..", "Yinz"] {
            assert!(find(to, "a.gb").is_err(), "{to}");
        }
        // Where there is no Nintendo 64.
        let fewer: Vec<_> = CONSOLES.iter().filter(|c| c.folder != "N64").collect();
        assert!(super::find(Path::new("/card"), &fewer, "N64", "Kart.z64").is_err());
        assert!(options(&all).contains("Nintendo 64") && !options(&fewer).contains("Nintendo 64"));
    }
}
