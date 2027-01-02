//! Sleeping and switching off.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread::sleep as wait;
use std::time::Duration;

use device::{Miyoo, Slept};
use ui::Settings;

use crate::network;

/// Sleep, and come back once it should be awake (true), or has slept for so long
/// that it should be switched off (false).
pub fn sleep(card: &Path, settings: &Settings) -> bool {
    // The battery may run out before it wakes.
    sync();
    if settings.wifi || settings.bluetooth {
        network::stop(card);
    }
    println!("Sleeping");
    // Anything may wake it, a charger for one. With the lid closed it goes back.
    loop {
        match Miyoo::sleep() {
            Slept::Woken if Miyoo::lid_closed() => wait(Duration::from_secs(1)),
            Slept::TooLong => {
                println!("Asleep for long enough");
                // A game goes on for a moment to save. Nobody should hear it.
                Miyoo::set_volume(0);
                return false;
            }
            Slept::Woken | Slept::Failed => break,
        }
    }
    println!("Awake");
    // The sound chip forgets these.
    Miyoo::set_volume(settings.volume);
    Miyoo::set_brightness(settings.brightness);
    if settings.wifi || settings.bluetooth {
        network::start(card, settings);
    }
    true
}

/// Doesn't return.
pub fn off() -> ! {
    println!("Switching off");
    sync();
    // Make every disk read-only, even with files open, so that the card is left
    // clean. Unmounting it isn't possible: this program's log is on it.
    if let Err(e) = fs::write("/proc/sysrq-trigger", "u") {
        eprintln!("Can't make the card read-only: {e}");
    }
    wait(Duration::from_millis(500));
    if let Err(e) = Command::new(Miyoo::off_command()).status() {
        eprintln!("Can't power off: {e}");
    }
    loop {
        wait(Duration::from_secs(60));
    }
}

pub fn sync() {
    // SAFETY: takes nothing and can't fail.
    unsafe { libc::sync() };
}
