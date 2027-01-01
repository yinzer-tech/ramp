//! Whichever handheld this is. The card works in all of them, so it is found
//! out when starting, not when building.

use std::io;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

use crate::framebuffer::Framebuffer;
use crate::keys::Key;
use crate::mini::{Keys, Mini};
use crate::{Flip, input, screen};

enum Model {
    Flip,
    Mini(Mini),
}

fn model() -> Option<&'static Model> {
    static MODEL: OnceLock<Option<Model>> = OnceLock::new();
    MODEL.get_or_init(|| if Flip::is_this() { Some(Model::Flip) } else { Mini::find().map(Model::Mini) }).as_ref()
}

fn mini() -> Option<&'static Mini> {
    match model() {
        Some(Model::Mini(mini)) => Some(mini),
        _ => None,
    }
}

pub struct Miyoo;

impl Miyoo {
    /// None if it isn't one we know.
    pub fn name() -> Option<&'static str> {
        model().map(|m| match m {
            Model::Flip => Flip::NAME,
            Model::Mini(mini) => mini.name(),
        })
    }

    /// The folder in Yinz with the programs for it.
    pub fn programs() -> &'static str {
        if mini().is_some() { "arm32" } else { "arm64" }
    }

    /// The file in Yinz with RetroArch's settings for its screen and sound.
    pub fn retroarch() -> &'static str {
        if mini().is_some() { "mini.cfg" } else { "flip.cfg" }
    }

    pub fn libraries() -> &'static str {
        if mini().is_some() { Mini::LIBRARIES } else { Flip::LIBRARIES }
    }

    /// Get the hardware ready. Stock's own menu normally does this.
    pub fn start() {
        match mini() {
            Some(mini) => mini.start(),
            None => Flip::start(),
        }
    }

    pub fn has_wifi() -> bool {
        mini().is_none_or(Mini::has_wifi)
    }

    pub(crate) fn wifi_on(card: &Path) {
        if mini().is_some() { Mini::wifi_on(card) } else { Flip::wifi_power(true) }
    }

    pub(crate) fn wifi_off() {
        if mini().is_some() { Mini::wifi_off() } else { Flip::wifi_power(false) }
    }

    pub(crate) fn unblock_wifi() {
        if mini().is_none() {
            Flip::unblock_wifi();
        }
    }

    /// The handheld's own.
    pub(crate) fn wpa_supplicant() -> Command {
        if mini().is_some() { Mini::wpa_supplicant() } else { Command::new("wpa_supplicant") }
    }

    /// 1 to 10.
    pub fn set_brightness(level: u8) {
        if mini().is_some() { Mini::set_brightness(level) } else { Flip::set_brightness(level) }
    }

    /// Whether they are plugged in, where it is up to us to move the sound.
    pub fn headphones() -> bool {
        mini().is_none() && Flip::headphones()
    }

    pub fn lid_closed() -> bool {
        if mini().is_some() { Mini::lid_closed() } else { Flip::lid_closed() }
    }

    /// Set the volume, 0 to 20, and choose the speaker or headphones.
    pub fn set_volume(level: u8) {
        if mini().is_some() { Mini::set_volume(level) } else { Flip::set_volume(level) }
    }

    pub fn change_volume(from: u8, to: u8) {
        if mini().is_some() { Mini::set_volume(to) } else { Flip::change_volume(from, to) }
    }

    /// A game is about to start (true) or has ended.
    pub fn playing(on: bool) {
        if mini().is_some() {
            Mini::fast(on);
        }
    }

    /// Does everything else keep running while it sleeps?
    pub fn only_naps() -> bool {
        mini().is_some()
    }

    /// Sleep until the power button or lid wakes it. Says whether it slept.
    pub fn sleep() -> bool {
        mini().map_or_else(Flip::sleep, Mini::nap)
    }

    pub fn off_command() -> &'static str {
        mini().map_or("poweroff", Mini::off_command)
    }

    /// Percent, and whether it is charging.
    pub fn battery() -> (Option<u8>, bool) {
        mini().map_or_else(Flip::battery, Mini::battery)
    }

    pub fn firmware() -> String {
        if mini().is_some() { Mini::firmware() } else { Flip::firmware() }
    }
}

pub enum Screen {
    Flip(Box<screen::Screen>),
    Mini(Framebuffer),
}

impl Screen {
    pub fn open() -> io::Result<Self> {
        match mini() {
            Some(mini) => Framebuffer::open(Path::new("/dev/fb0"), mini.wide).map(Self::Mini),
            None => screen::Screen::open(Path::new(Flip::SCREEN)).map(|s| Self::Flip(Box::new(s))),
        }
    }

    pub fn size(&self) -> (u32, u32) {
        match self {
            Self::Flip(screen) => screen.size(),
            Self::Mini(screen) => screen.size(),
        }
    }

    /// Show a picture: four bytes a pixel, red first.
    pub fn show(&mut self, rgba: &[u8]) -> io::Result<()> {
        match self {
            Self::Flip(screen) => screen.show(rgba),
            Self::Mini(screen) => screen.show(rgba),
        }
    }
}

pub enum Input {
    Flip(input::Input),
    Mini(Keys),
}

impl Input {
    pub fn open() -> io::Result<Self> {
        if mini().is_some() { Keys::open().map(Self::Mini) } else { input::Input::open(Flip::PAD).map(Self::Flip) }
    }

    /// Wait up to `ms` for buttons to be pressed (true) or let go (false).
    pub fn wait(&mut self, ms: u64) -> io::Result<Vec<(Key, bool)>> {
        match self {
            Self::Flip(input) => input.wait(ms),
            Self::Mini(keys) => keys.wait(ms),
        }
    }
}
