//! Putting a version on the card. Yinz runs from memory, so its folder can be
//! exchanged while it runs:
//!   1. the new one is unpacked as Yinz.new, and checked
//!   2. Yinz becomes Yinz.old, and Yinz.new becomes Yinz
//!
//! Losing power in 1 changes nothing. In the middle of 2 there is no Yinz, and
//! the start files take Yinz.old, or else Yinz.new. The new one holds a file, `untried`, which
//! card/Yinz/start.sh looks after: if it doesn't prove itself, Yinz.old returns.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path};

use send::free;
use zip::ZipArchive;

/// What starts Yinz, outside its folder.
const START: [&str; 2] = [".tmp_update/updater", "miyoo355/app/MainUI"];
/// Left free for saves.
const SPARE: u64 = 64 << 20;

/// The version on the card, as its release calls it.
pub fn version(card: &Path) -> Option<String> {
    let text = fs::read_to_string(card.join("Yinz/version")).ok()?;
    Some(text.trim().to_owned()).filter(|v| !v.is_empty())
}

/// Free space to ask for before a download: for it, and for it unpacked.
pub fn needed(size: u64) -> u64 {
    size * 5 + SPARE
}

/// The version that is running works. If it is a new one, the one before it can go.
pub fn confirm(card: &Path) {
    if !card.join("Yinz/trying").exists() {
        return;
    }
    let _ = fs::remove_file(card.join("Yinz/trying"));
    // Before the old one goes, so that nothing goes back to half of it.
    sync();
    for folder in ["Yinz.old", "Yinz.new", "Yinz.bad", "Saves/Yinz/update"] {
        let _ = fs::remove_dir_all(card.join(folder));
    }
}

/// Exchange the version on the card for the one in `zip`. `at` is told the percent.
/// Nothing but Yinz's own folder and start files changes, except that folders for
/// new consoles are made. Start again afterwards.
pub fn install(card: &Path, zip: &Path, version: &str, mut at: impl FnMut(u8)) -> io::Result<()> {
    let (now, new, old) = (card.join("Yinz"), card.join("Yinz.new"), card.join("Yinz.old"));
    for folder in [&new, &old, &card.join("Yinz.bad")] {
        if folder.exists() {
            fs::remove_dir_all(folder)?;
        }
    }
    let mut zip = ZipArchive::new(File::open(zip)?)?;
    let mut sizes = 0;
    for n in 0..zip.len() {
        sizes += zip.by_index(n)?.size();
    }
    if free(card)? < sizes + SPARE {
        return Err(io::ErrorKind::StorageFull.into());
    }
    let mut done = 0;
    let mut start = Vec::new();
    for n in 0..zip.len() {
        let mut file = zip.by_index(n)?;
        let path = file.enclosed_name().ok_or_else(|| io::Error::other("a file with a strange name"))?;
        let mut parts = path.components();
        let first = parts.next().and_then(|p| if let Component::Normal(p) = p { p.to_str() } else { None });
        if file.is_dir() {
            if first == Some("Roms") {
                fs::create_dir_all(card.join(&path))?;
            }
            continue;
        }
        if first == Some("Yinz") {
            write(&new.join(parts.as_path()), &mut file)?;
        } else if START.iter().any(|s| path == Path::new(s)) {
            let mut text = Vec::new();
            file.read_to_end(&mut text)?;
            start.push((card.join(&path), text));
        }
        done += file.size();
        at((done * 100 / sizes.max(1)) as u8);
    }
    if !new.join("start.sh").is_file() || start.len() != START.len() {
        return Err(io::Error::other("this is not a version of Yinz"));
    }
    // Whatever the files say, this is the release they came from.
    fs::write(new.join("version"), version)?;
    fs::write(new.join("untried"), version)?;
    sync();
    // The same in every version so far, and only touched if that changes.
    for (path, text) in start {
        if fs::read(&path).ok().as_ref() != Some(&text) {
            let next = path.with_extension("new");
            fs::create_dir_all(path.parent().expect("in a folder"))?;
            write(&next, &mut text.as_slice())?;
            fs::rename(next, path)?;
            sync();
        }
    }
    fs::rename(&now, &old)?;
    sync();
    if let Err(e) = fs::rename(&new, &now) {
        fs::rename(&old, &now)?;
        return Err(e);
    }
    sync();
    Ok(())
}

/// Write a file, and read it back: cards do fail.
fn write(path: &Path, from: &mut impl Read) -> io::Result<()> {
    fs::create_dir_all(path.parent().expect("in a folder"))?;
    let mut file = File::create(path)?;
    let mut buffer = vec![0u8; 64 * 1024];
    let mut wrote = Check::default();
    loop {
        // The zip's own checksum is compared at the end of this.
        let n = from.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        file.write_all(&buffer[..n])?;
        wrote.add(&buffer[..n]);
    }
    file.sync_all()?;
    forget(&file);
    let mut file = File::open(path)?;
    let mut read = Check::default();
    loop {
        match file.read(&mut buffer)? {
            0 => break,
            n => read.add(&buffer[..n]),
        }
    }
    if read != wrote {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "the card didn't keep what was written"));
    }
    Ok(())
}

/// A simple checksum (FNV-1a) and the length.
#[derive(PartialEq)]
struct Check(u64, u64);

impl Default for Check {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325, 0)
    }
}

impl Check {
    fn add(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = (self.0 ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
        }
        self.1 += bytes.len() as u64;
    }
}

/// Have the next reading of a file come from the card, not from memory.
#[cfg(target_os = "linux")]
fn forget(file: &File) {
    use std::os::fd::AsRawFd;
    // SAFETY: only gives advice about a file that is open.
    unsafe { libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
}

#[cfg(not(target_os = "linux"))]
fn forget(_: &File) {}

fn sync() {
    // SAFETY: takes nothing and can't fail.
    unsafe { libc::sync() };
}
