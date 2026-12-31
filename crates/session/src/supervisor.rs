//! Keeps the menu running and starts what is chosen in it.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};
use std::{env, fs, io};

use device::{Flip, clock};
use ui::Settings;

use crate::game::{self, Ended};
use crate::{menu, network, power};

/// In memory, so these are gone after a restart.
const FOLDER: &str = "/tmp/yinz";
const NEXT: &str = "/tmp/yinz/next";
/// Where the menu was before a game.
pub const PLACE: &str = "/tmp/yinz/place";

/// What to run after the menu.
pub enum Next {
    /// A path under Roms.
    Play(String),
    /// A folder with a launch.sh.
    App(PathBuf),
}

impl Next {
    pub fn leave(&self) -> io::Result<()> {
        let text = match self {
            Next::Play(file) => format!("play {file}"),
            Next::App(folder) => format!("app {}", folder.display()),
        };
        fs::write(NEXT, text)
    }

    fn take() -> Option<Self> {
        let text = fs::read_to_string(NEXT).ok()?;
        fs::remove_file(NEXT).ok()?;
        let (kind, what) = text.split_once(' ')?;
        match kind {
            "play" => Some(Next::Play(what.into())),
            "app" => Some(Next::App(what.into())),
            _ => None,
        }
    }
}

/// Returns only if the menu can't be kept running. The card's start script then
/// hands over to stock.
pub fn run(card: &Path) -> ExitCode {
    if !Flip::is_this() {
        eprintln!("This is not a Flip");
        return ExitCode::FAILURE;
    }
    let _ = fs::remove_dir_all(FOLDER);
    if let Err(e) = fs::create_dir_all(FOLDER) {
        eprintln!("Can't make {FOLDER}: {e}");
        return ExitCode::FAILURE;
    }
    clock::not_behind(card);
    Flip::start();
    // Off means cutting its power, which it has after every start.
    network::switch(card, Settings::load(card).wifi);
    let me = env::current_exe().unwrap_or_else(|_| "/proc/self/exe".into());
    let mut crashes = 0;
    let mut next = game::unfinished(card).map(Next::Play);
    let mut switcher = false;
    while crashes < 3 {
        if let Some(chosen) = next.take() {
            switcher = false;
            let result = match &chosen {
                Next::Play(file) => game::play(card, file).map(|ended| match ended {
                    Ended::Left => switcher = true,
                    Ended::ByItself => {}
                    Ended::SwitchOff => {
                        let _picture = menu::goodbye(card);
                        power::off();
                    }
                }),
                Next::App(folder) => Command::new("/bin/sh")
                    .arg("launch.sh")
                    .current_dir(folder)
                    .env("TZ", Settings::load(card).tz())
                    .status()
                    .map(|_| ()),
            };
            if let Err(e) = result {
                eprintln!("That didn't run: {e}");
            }
        }
        let start = Instant::now();
        let mut command = Command::new(&me);
        command.arg("menu").arg(card);
        if std::mem::take(&mut switcher) {
            command.arg("switcher");
        }
        let status = command.status();
        next = Next::take();
        if next.is_some() {
            crashes = 0;
        } else {
            eprintln!("The menu ended by itself: {status:?}");
            // One that ran for a while is worth starting again and again.
            crashes = if start.elapsed() > Duration::from_secs(60) { 1 } else { crashes + 1 };
            // The place it was in may be what broke it.
            let _ = fs::remove_file(PLACE);
        }
    }
    ExitCode::FAILURE
}
