//! What the menu and the session need from a handheld: a screen, buttons,
//! sound level, backlight, battery and Wi-Fi. For the Flip and the Mini family.

pub mod clock;
pub mod keys;
pub mod wifi;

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

/// Write to one of the kernel's files, and say so if that fails.
#[cfg(target_os = "linux")]
fn write(path: &str, value: &str) -> bool {
    let result = std::fs::write(path, value);
    if let Err(e) = &result {
        eprintln!("Can't write {path}: {e}");
    }
    result.is_ok()
}
