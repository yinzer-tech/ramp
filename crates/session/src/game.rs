//! Playing a game in RetroArch.

use std::fs::{self, File};
use std::io;
use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use device::Miyoo;
use device::bluetooth::SOUND_SETTINGS;
use device::keys::Press;
use ui::{CONSOLES, Console, Game, Level, Settings};

use crate::handheld::{Event, Handheld};
use crate::power;

/// RetroArch's port for commands, set in card/Yinz/retroarch.cfg.
const COMMANDS: &str = "127.0.0.1:55355";
/// On the card: the game being played, for the next start if the power goes.
const PLAYING: &str = "Saves/Yinz/playing";
/// A game that gets this far can be started again without asking.
const TRUSTED_MS: u64 = 10_000;

pub enum Ended {
    /// Menu was tapped.
    Left,
    ByItself,
    /// The power button was held.
    SwitchOff,
}

/// The game that was being played when the power went, if any.
pub fn unfinished(card: &Path) -> Option<String> {
    let file = fs::read_to_string(card.join(PLAYING)).ok()?;
    Game::from_file(&file).filter(|_| card.join("Roms").join(&file).is_file()).map(|g| g.file)
}

/// Remember the game, or that there is none. On the card before this returns.
fn note(card: &Path, file: Option<&str>) {
    let path = card.join(PLAYING);
    let result = match file {
        Some(file) => fs::write(path, file),
        None if path.exists() => fs::remove_file(path),
        None => return,
    };
    if let Err(e) = result {
        eprintln!("Can't note the game: {e}");
    }
    power::sync();
}

/// Leaving a game saves the exact spot, which the next start loads. If the power
/// went instead, the game's own save can be newer than that spot, and loading the
/// spot would undo it. Then set the spot aside.
fn protect_save(card: &Path, game: &Game) {
    let time = |path: &Path| fs::metadata(path).and_then(|m| m.modified()).ok();
    let state = game.state(card, "auto");
    let (Some(save_at), Some(state_at)) = (time(&game.save(card)), time(&state)) else { return };
    // Leaving writes both, the save a moment later.
    if save_at.duration_since(state_at).is_ok_and(|by| by > Duration::from_secs(15)) {
        println!("{} has a newer save than its last spot", game.file);
        if let Err(e) = fs::rename(&state, game.state(card, "before")) {
            eprintln!("Can't set {} aside: {e}", state.display());
        }
    }
}

/// The core for each folder under Roms.
fn core(folder: &str) -> Option<&'static str> {
    Some(match folder {
        "GB" | "GBC" => "gambatte",
        "GBA" => "mgba",
        "FC" => "fceumm",
        "SFC" => "snes9x",
        "MD" | "MS" | "GG" => "genesis_plus_gx",
        "PS" => "pcsx_rearmed",
        "NGP" => "mednafen_ngp",
        "NEOGEO" => "fbalpha2012_neogeo",
        "ARCADE" => "mame2003_plus",
        "N64" => "mupen64plus_next",
        "PSP" => "ppsspp",
        _ => return None,
    })
}

/// The core for a console, if this handheld's programs have it.
fn core_file(card: &Path, console: &Console) -> Option<PathBuf> {
    let file = format!("cores/{}_libretro.so", core(console.folder)?);
    Some(card.join("Yinz").join(Miyoo::programs()).join(file)).filter(|path| path.is_file())
}

/// The consoles this handheld can play. Nintendo 64 and PSP are only for the Flip.
pub fn consoles(card: &Path) -> Vec<&'static Console> {
    CONSOLES.iter().filter(|console| core_file(card, console).is_some()).collect()
}

/// Settings that make a core's games quick enough. Only to start with: any made
/// since in RetroArch's menu stay.
fn first_settings(card: &Path, core: &str, ours: &str) -> io::Result<()> {
    let folder = card.join("Saves/Yinz/cores").join(core);
    let file = folder.join(format!("{core}.opt"));
    if !file.exists() {
        fs::create_dir_all(&folder)?;
        fs::copy(card.join("Yinz").join(ours), file)?;
    }
    Ok(())
}

/// Play a game under Roms until it ends, Menu is tapped or it is switched off.
pub fn play(card: &Path, file: &str) -> io::Result<Ended> {
    let game = Game::from_file(file).ok_or_else(|| io::Error::other(format!("{file} is not a game")))?;
    let core = core_file(card, game.console).ok_or_else(|| io::Error::other(format!("nothing here plays {file}")))?;
    // So that a game which stops the handheld isn't started again and again.
    note(card, None);
    protect_save(card, &game);
    let (yinz, saves) = (card.join("Yinz"), card.join("Saves"));
    for name in ["Yinz", "Games", "States"] {
        fs::create_dir_all(saves.join(name))?;
    }
    fs::create_dir_all(card.join("Bios"))?;
    let mut configs = format!("{0}/retroarch.cfg|{0}/{1}", yinz.display(), Miyoo::retroarch());
    // How long leaving may take before RetroArch counts as stuck.
    let mut patience = Duration::from_secs(5);
    match game.console.folder {
        "N64" => first_settings(card, "Mupen64Plus-Next", "n64.opt")?,
        "PSP" => {
            first_settings(card, "PPSSPP", "psp.opt")?;
            configs += &format!("|{}/psp.cfg", yinz.display());
            // The exact spot is all of a PSP's memory, and a card can be slow.
            patience = Duration::from_secs(30);
        }
        _ => {}
    }
    // A Bluetooth controller plays instead of the handheld's own buttons.
    if let Some(number) = Miyoo::controller() {
        let config = "/tmp/yinz/controller.cfg";
        fs::write(config, format!("input_player1_joypad_index = \"{number}\"\n"))?;
        configs += &format!("|{config}");
    }
    let settings = Settings::load(card);
    let wireless = Miyoo::bluetooth_headphones().is_some();
    if wireless {
        // They may have connected since the menu set it, and start out loud.
        Miyoo::set_volume(settings.volume);
    }
    // Changes made in RetroArch's menu are kept here. Ours come on top.
    let config = saves.join("Yinz/retroarch.cfg");
    if !config.exists() {
        fs::write(&config, "")?;
    }
    let programs = yinz.join(Miyoo::programs());
    Miyoo::playing(true);
    let log = File::create(saves.join("Yinz/retroarch.log"))?;
    let mut child = Command::new(programs.join("retroarch"))
        .arg("--verbose")
        .arg("--config")
        .arg(&config)
        .arg("--appendconfig")
        // One after the other.
        .arg(configs)
        .arg("-L")
        .arg(core)
        .arg(card.join("Roms").join(file))
        // "~" in retroarch.cfg.
        .env("HOME", card)
        // Or it leaves a .config folder on the card.
        .env("XDG_CONFIG_HOME", "/tmp/yinz")
        .env("LD_LIBRARY_PATH", Miyoo::libraries())
        .env("SDL_VIDEODRIVER", "KMSDRM")
        .envs(Miyoo::stick().map(|port| ("YINZ_STICK", port)))
        .envs(wireless.then_some(SOUND_SETTINGS))
        // Some cartridges have a clock.
        .env("TZ", settings.tz())
        .current_dir(card)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()?;
    let result = watch(card, file, &mut child, patience, wireless);
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    Miyoo::playing(false);
    println!("{file} ended: {status}");
    note(card, matches!(result, Ok(Ended::SwitchOff)).then_some(file));
    result
}

fn signal(child: &Child, signal: libc::c_int) {
    // SAFETY: only used before the child is waited for, so its number is still its own.
    unsafe { libc::kill(child.id() as libc::pid_t, signal) };
}

/// Look after the buttons until the game ends.
fn watch(card: &Path, file: &str, child: &mut Child, patience: Duration, wireless: bool) -> io::Result<Ended> {
    let mut handheld = Handheld::open(true)?;
    let mut settings = Settings::load(card);
    let mut noted = false;
    // What was changed last, and when. Shown and kept once the keys rest.
    let mut changed: Option<(Level, u64)> = None;
    let mut leaving: Option<(Ended, Instant)> = None;
    let socket = UdpSocket::bind("127.0.0.1:0")?;
    // Nobody listening yet is not an error worth ending a game for.
    let send = |command: &str| drop(socket.send_to(command.as_bytes(), COMMANDS));

    while child.try_wait()?.is_none() {
        for event in handheld.wait(if handheld.holding() { 16 } else { 50 })? {
            let mut leave = |how| {
                leaving = Some((how, leaving.take().map_or_else(Instant::now, |(_, at)| at)));
                send("QUIT");
            };
            match event {
                Event::Press(Press::Key(_)) => {}
                Event::Press(Press::MenuTap) => leave(Ended::Left),
                Event::Press(Press::PowerOff) => leave(Ended::SwitchOff),
                Event::Press(Press::MenuHold) => send("MENU_TOGGLE"),
                Event::Press(Press::Volume(up)) => {
                    let before = settings.volume;
                    settings.step(Level::Volume, up);
                    Miyoo::change_volume(before, settings.volume);
                    changed = Some((Level::Volume, handheld.ms()));
                }
                Event::Press(Press::Brightness(up)) => {
                    settings.step(Level::Brightness, up);
                    Miyoo::set_brightness(settings.brightness);
                    changed = Some((Level::Brightness, handheld.ms()));
                }
                Event::Press(Press::Sleep) => {
                    settings.save(card);
                    // Where it only naps, the game would play on in the dark.
                    if Miyoo::only_naps() {
                        signal(child, libc::SIGSTOP);
                    }
                    let awake = power::sleep(card, &settings);
                    if Miyoo::only_naps() {
                        signal(child, libc::SIGCONT);
                    }
                    handheld.woke();
                    if !awake {
                        leave(Ended::SwitchOff);
                    }
                }
                Event::Headphones => Miyoo::set_volume(settings.volume),
                // RetroArch chooses where sound goes when it starts.
                Event::Bluetooth(came) => {
                    Miyoo::set_volume(settings.volume);
                    if came {
                        send("SHOW_MSG Headphones are ready. Press Menu, then A, to hear the game in them");
                    } else if wireless {
                        send("SHOW_MSG Headphones are gone. Press Menu, then A, for the speaker");
                    }
                }
            }
        }
        let ms = handheld.ms();
        // Not on every step: messages queue up, and saving takes a moment.
        if let Some((level, _)) = changed.take_if(|(_, at)| ms >= *at + 300) {
            send(&format!("SHOW_MSG {} {}", level.name(), settings.level(level)));
            settings.save(card);
        }
        if !noted && ms >= TRUSTED_MS {
            noted = true;
            note(card, Some(file));
        }
        // Quitting saves first. If RetroArch is stuck, ask harder, then insist.
        match leaving.as_ref().map(|(_, at)| at.elapsed()) {
            Some(t) if t > patience + Duration::from_secs(5) => child.kill()?,
            Some(t) if t > patience => {
                signal(child, libc::SIGTERM);
            }
            _ => {}
        }
    }
    if changed.is_some() {
        settings.save(card);
    }
    Ok(leaving.map_or(Ended::ByItself, |(how, _)| how))
}
