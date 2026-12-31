//! Sleeping and switching off.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread::sleep as wait;
use std::time::Duration;

use device::Miyoo;
use ui::Settings;

use crate::network;

/// Sleep, and come back once it should be awake.
pub fn sleep(card: &Path, settings: &Settings) {
    // The battery may run out before it wakes.
    sync();
    if settings.wifi {
        network::switch(card, false);
    }
    println!("Sleeping");
    // Anything may wake it, a charger for one. With the lid closed it goes back.
    while Miyoo::sleep() && Miyoo::lid_closed() {
        wait(Duration::from_secs(1));
    }
    println!("Awake");
    // The sound chip forgets these.
    Miyoo::set_volume(settings.volume);
    Miyoo::set_brightness(settings.brightness);
    if settings.wifi {
        network::switch(card, true);
    }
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
