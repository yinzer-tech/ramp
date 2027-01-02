//! `yinz session CARD` is what the card starts. It runs `yinz menu CARD`, does
//! what was chosen there, and runs the menu again. The menu is a program of its
//! own so that a game gets the screen and all the memory, and so that a crash
//! in it can be recovered from.

#[cfg(target_os = "linux")]
mod game;
#[cfg(target_os = "linux")]
mod handheld;
#[cfg(target_os = "linux")]
mod menu;
#[cfg(target_os = "linux")]
mod network;
#[cfg(target_os = "linux")]
mod power;
#[cfg(target_os = "linux")]
mod supervisor;
#[cfg(target_os = "linux")]
mod updater;

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    use std::path::Path;
    use std::process::ExitCode;

    let args: Vec<String> = std::env::args().collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [_, "session", card] => supervisor::run(Path::new(card)),
        [_, "menu", card, ref more @ ..] => match menu::run(Path::new(card), more == ["switcher"]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("The menu stopped: {e}");
                ExitCode::FAILURE
            }
        },
        // Started by the others for as long as Wi-Fi or Bluetooth is on.
        [_, "wifi", card] => match device::keeper::run(Path::new(card)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("Wi-Fi stopped: {e}");
                ExitCode::FAILURE
            }
        },
        [_, "bluetooth", card] => match device::btkeeper::run(Path::new(card)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("Bluetooth stopped: {e}");
                ExitCode::FAILURE
            }
        },
        // For test/run, which has no screen to run the menu on.
        [_, "play", card, file] => match game::play(Path::new(card), file) {
            Ok(_) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: yinz session CARD");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("This runs on a handheld. On a computer: cargo run -p preview");
}
