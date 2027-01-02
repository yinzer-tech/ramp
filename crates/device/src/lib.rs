//! What the menu and the session need from a handheld: a screen, buttons,
//! sound level, backlight, battery, Wi-Fi and Bluetooth. For the Flip, the Mini family and the A30.

pub mod bluetooth;
pub mod clock;
pub mod keys;
pub mod wifi;

#[cfg(target_os = "linux")]
mod a30;
#[cfg(target_os = "linux")]
pub mod btkeeper;
#[cfg(target_os = "linux")]
mod flip;
#[cfg(target_os = "linux")]
mod framebuffer;
#[cfg(target_os = "linux")]
mod input;
#[cfg(target_os = "linux")]
pub mod keeper;
#[cfg(target_os = "linux")]
mod mini;
#[cfg(target_os = "linux")]
mod miyoo;
#[cfg(target_os = "linux")]
mod screen;

#[cfg(target_os = "linux")]
use flip::Flip;
#[cfg(target_os = "linux")]
pub use miyoo::{Input, Miyoo, Screen};

/// How sleeping went.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slept {
    Woken,
    /// It can't, so it is still awake.
    Failed,
    /// Long enough, where sleeping uses the battery: switch off. The screen is
    /// still dark.
    TooLong,
}

/// Write to one of the kernel's files, and say so if that fails.
#[cfg(target_os = "linux")]
fn write(path: &str, value: &str) -> bool {
    let result = std::fs::write(path, value);
    if let Err(e) = &result {
        eprintln!("Can't write {path}: {e}");
    }
    result.is_ok()
}
