//! What the menu and the session need from a handheld: a screen, buttons,
//! sound level, backlight, battery and Wi-Fi. Only the Flip so far.

pub mod clock;
pub mod keys;
pub mod wifi;

#[cfg(target_os = "linux")]
mod flip;
#[cfg(target_os = "linux")]
mod input;
#[cfg(target_os = "linux")]
pub mod keeper;
#[cfg(target_os = "linux")]
mod screen;

#[cfg(target_os = "linux")]
pub use {flip::Flip, input::Input, screen::Screen};
