//! Playing a game in RetroArch.

use std::fs::{self, File};
use std::io;
use std::net::UdpSocket;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use device::keys::{InGame, MenuButton};
use device::{Flip, Input};

/// RetroArch's port for commands, set in card/Yinz/retroarch.cfg.
const COMMANDS: &str = "127.0.0.1:55355";

/// The core for each folder under Roms.
fn core(folder: &str) -> Option<&'static str> {
    Some(match folder {
        "GB" | "GBC" => "gambatte",
        "GBA" => "mgba",
        "FC" => "fceumm",
        "SFC" => "snes9x",
        "MD" | "MS" | "GG" => "genesis_plus_gx",
        "PS" => "pcsx_rearmed",
        _ => return None,
    })
}

/// Play a game under Roms until it ends or Menu is tapped.
pub fn play(card: &Path, file: &str) -> io::Result<()> {
    let folder = file.split('/').next().unwrap_or_default();
    let core = core(folder).ok_or_else(|| io::Error::other(format!("nothing plays {folder}")))?;
    let (yinz, saves) = (card.join("Yinz"), card.join("Saves"));
    for name in ["Yinz", "Games", "States"] {
        fs::create_dir_all(saves.join(name))?;
    }
    fs::create_dir_all(card.join("Bios"))?;
    // Changes made in RetroArch's menu are kept here. Ours come on top.
    let config = saves.join("Yinz/retroarch.cfg");
    if !config.exists() {
        fs::write(&config, "")?;
    }
    let log = File::create(saves.join("Yinz/retroarch.log"))?;
    let mut child = Command::new(yinz.join("arm64/retroarch"))
        .arg("--verbose")
        .arg("--config")
        .arg(&config)
        .arg("--appendconfig")
        .arg(yinz.join("retroarch.cfg"))
        .arg("-L")
        .arg(yinz.join(format!("arm64/cores/{core}_libretro.so")))
        .arg(card.join("Roms").join(file))
        // "~" in retroarch.cfg.
        .env("HOME", card)
        // Or it leaves a .config folder on the card.
        .env("XDG_CONFIG_HOME", "/tmp/yinz")
        .env("LD_LIBRARY_PATH", Flip::LIBRARIES)
        .env("SDL_VIDEODRIVER", "KMSDRM")
        .current_dir(card)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()?;
    let result = watch(&mut child);
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    println!("{file} ended: {status}");
    result
}

/// Listen for the Menu button until the game ends.
fn watch(child: &mut Child) -> io::Result<()> {
    let mut input = Input::open(Flip::PAD)?;
    let socket = UdpSocket::bind("127.0.0.1:0")?;
    let mut menu = MenuButton::default();
    let start = Instant::now();
    let mut leaving: Option<Instant> = None;
    while child.try_wait()?.is_none() {
        let keys = input.wait(50)?;
        let ms = start.elapsed().as_millis() as u64;
        let mut wanted: Vec<InGame> = keys.into_iter().filter_map(|(key, down)| menu.key(key, down, ms)).collect();
        wanted.extend(menu.tick(ms));
        for want in wanted {
            let command = match want {
                InGame::Leave => {
                    leaving.get_or_insert_with(Instant::now);
                    "QUIT"
                }
                InGame::EmulatorMenu => "MENU_TOGGLE",
            };
            // Nobody listening yet is not an error worth ending a game for.
            let _ = socket.send_to(command.as_bytes(), COMMANDS);
        }
        // Quitting saves first. If RetroArch is stuck, ask harder, then insist.
        match leaving.map(|at| at.elapsed()) {
            Some(t) if t > Duration::from_secs(10) => child.kill()?,
            Some(t) if t > Duration::from_secs(5) => {
                // SAFETY: the child has not been waited for, so its number is still its own.
                unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM) };
            }
            _ => {}
        }
    }
    Ok(())
}
