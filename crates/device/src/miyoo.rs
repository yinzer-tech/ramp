//! Whichever handheld this is. The card works in all of them, so it is found
//! out when starting, not when building.

use std::io;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

use crate::a30::{A30, Buttons};
use crate::bluetooth::Report;
use crate::framebuffer::Framebuffer;
use crate::keys::Key;
use crate::mini::{self, Keys, Mini};
use crate::{Flip, Slept, input, screen};

enum Model {
    Flip,
    Mini(Mini),
    A30,
}

/// One we don't know is treated as a Flip, which only ever happens in a test.
fn model() -> &'static Model {
    known().unwrap_or(&Model::Flip)
}

fn known() -> Option<&'static Model> {
    static MODEL: OnceLock<Option<Model>> = OnceLock::new();
    let find = || {
        if Flip::is_this() {
            Some(Model::Flip)
        } else if A30::is_this() {
            Some(Model::A30)
        } else {
            Mini::find().map(Model::Mini)
        }
    };
    MODEL.get_or_init(find).as_ref()
}

pub struct Miyoo;

impl Miyoo {
    /// None if it isn't one we know.
    pub fn name() -> Option<&'static str> {
        known().map(|m| match m {
            Model::Flip => Flip::NAME,
            Model::Mini(mini) => mini.name(),
            Model::A30 => A30::NAME,
        })
    }

    /// The folder in Yinz with the programs for it.
    pub fn programs() -> &'static str {
        if matches!(model(), Model::Flip) { "arm64" } else { "arm32" }
    }

    /// The file in Yinz with RetroArch's settings for its screen and sound.
    pub fn retroarch() -> &'static str {
        if matches!(model(), Model::Flip) { "flip.cfg" } else { "mini.cfg" }
    }

    pub fn libraries() -> &'static str {
        match model() {
            Model::Flip => Flip::LIBRARIES,
            Model::Mini(_) => Mini::LIBRARIES,
            Model::A30 => A30::LIBRARIES,
        }
    }

    /// The port of a stick that our own code in RetroArch must read.
    pub fn stick() -> Option<&'static str> {
        matches!(model(), Model::A30).then_some(A30::STICK)
    }

    /// Get the hardware ready. Stock's own menu normally does this.
    pub fn start() {
        match model() {
            Model::Flip => Flip::start(),
            Model::Mini(mini) => mini.start(),
            Model::A30 => A30::start(),
        }
    }

    pub fn has_wifi() -> bool {
        match model() {
            Model::Mini(mini) => mini.has_wifi(),
            _ => true,
        }
    }

    pub(crate) fn wifi_on(card: &Path) {
        match model() {
            Model::Flip => Flip::wifi_on(),
            Model::Mini(_) => Mini::wifi_on(card),
            Model::A30 => wlan0("up"),
        }
    }

    pub(crate) fn wifi_off() {
        match model() {
            Model::Flip => Flip::wifi_off(),
            Model::Mini(_) => Mini::wifi_off(),
            Model::A30 => wlan0("down"),
        }
    }

    pub(crate) fn unblock_wifi() {
        if matches!(model(), Model::Flip) {
            Flip::unblock("wlan");
        }
    }

    /// Only the Flip has a radio for it that is known to work.
    pub fn has_bluetooth() -> bool {
        matches!(model(), Model::Flip)
    }

    pub(crate) fn bluetooth_on() -> io::Result<()> {
        Flip::bluetooth_on()
    }

    pub(crate) fn bluetooth_off() {
        Flip::bluetooth_off();
    }

    pub(crate) fn bluetooth_works() -> io::Result<()> {
        Flip::bluetooth_works()
    }

    /// The handheld's own.
    pub(crate) fn wpa_supplicant() -> Command {
        match model() {
            Model::Mini(_) => Mini::wpa_supplicant(),
            _ => Command::new("wpa_supplicant"),
        }
    }

    /// 1 to 10.
    pub fn set_brightness(level: u8) {
        match model() {
            Model::Flip => Flip::set_brightness(level),
            Model::Mini(_) => Mini::set_brightness(level),
            Model::A30 => A30::set_brightness(level),
        }
    }

    /// Whether they are plugged in, where it is up to us to move the sound.
    pub fn headphones() -> bool {
        match model() {
            Model::Flip => Flip::headphones(),
            Model::Mini(mini) => mini.headphones(),
            Model::A30 => false,
        }
    }

    /// The address of Bluetooth headphones that sound can go to. Where sound goes is
    /// chosen when a game starts.
    pub fn bluetooth_headphones() -> Option<String> {
        Self::has_bluetooth().then(Report::read)?.headphones().map(str::to_owned)
    }

    /// Where a Bluetooth controller comes among the gamepads, if there is one.
    pub fn controller() -> Option<usize> {
        Self::has_bluetooth().then(|| input::other_pad(Flip::PAD))?
    }

    pub fn has_volume_keys() -> bool {
        match model() {
            Model::Mini(mini) => mini.has_volume_keys(),
            _ => true,
        }
    }

    pub fn lid_closed() -> bool {
        match model() {
            Model::Flip => Flip::lid_closed(),
            Model::Mini(_) => Mini::lid_closed(),
            Model::A30 => false,
        }
    }

    /// Set the volume, 0 to 20, and choose the speaker or headphones.
    pub fn set_volume(level: u8) {
        match model() {
            Model::Flip => Flip::set_volume(level),
            Model::Mini(mini) => mini.set_volume(level),
            Model::A30 => A30::set_volume(level),
        }
    }

    pub fn change_volume(from: u8, to: u8) {
        match model() {
            Model::Flip => Flip::change_volume(from, to),
            _ => Self::set_volume(to),
        }
    }

    /// A game is about to start (true) or has ended.
    pub fn playing(on: bool) {
        match model() {
            Model::Flip => {}
            Model::Mini(_) => Mini::fast(on),
            Model::A30 => A30::fast(on),
        }
    }

    /// Does everything else keep running while it sleeps?
    pub fn only_naps() -> bool {
        matches!(model(), Model::Mini(_))
    }

    /// Sleep until the power button or lid wakes it.
    pub fn sleep() -> Slept {
        let slept = match model() {
            Model::Flip => Flip::sleep(),
            Model::Mini(mini) => return mini.nap(),
            Model::A30 => A30::sleep(),
        };
        if slept { Slept::Woken } else { Slept::Failed }
    }

    pub fn off_command() -> &'static str {
        match model() {
            Model::Mini(mini) => mini.off_command(),
            _ => "poweroff",
        }
    }

    /// Percent, and whether it is charging.
    pub fn battery() -> (Option<u8>, bool) {
        match model() {
            Model::Flip => Flip::battery(),
            Model::Mini(mini) => mini.battery(),
            Model::A30 => A30::battery(),
        }
    }

    pub fn firmware() -> String {
        match model() {
            Model::Flip => Flip::firmware(),
            Model::Mini(_) => Mini::firmware(),
            Model::A30 => A30::firmware(),
        }
    }
}

fn wlan0(how: &str) {
    if let Err(e) = Command::new("ifconfig").args(["wlan0", how]).status() {
        eprintln!("Can't run ifconfig: {e}");
    }
}

pub enum Screen {
    Flip(Box<screen::Screen>),
    Plain(Framebuffer),
}

impl Screen {
    pub fn open() -> io::Result<Self> {
        let plain = |wide| Framebuffer::open(Path::new("/dev/fb0"), wide).map(Self::Plain);
        match model() {
            Model::Flip => screen::Screen::open(Path::new(Flip::SCREEN)).map(|s| Self::Flip(Box::new(s))),
            Model::Mini(mini) => plain(mini.wide),
            Model::A30 => plain(false),
        }
    }

    pub fn size(&self) -> (u32, u32) {
        match self {
            Self::Flip(screen) => screen.size(),
            Self::Plain(screen) => screen.size(),
        }
    }

    /// Show a picture: four bytes a pixel, red first.
    pub fn show(&mut self, rgba: &[u8]) -> io::Result<()> {
        match self {
            Self::Flip(screen) => screen.show(rgba),
            Self::Plain(screen) => screen.show(rgba),
        }
    }
}

pub enum Input {
    Flip(input::Input),
    Mini(Keys),
    A30(Buttons),
}

impl Input {
    /// `game` leaves a stick to RetroArch, if only one program can read it.
    pub fn open(game: bool) -> io::Result<Self> {
        match model() {
            Model::Flip => input::Input::open(Flip::PAD).map(Self::Flip),
            Model::Mini(_) => Keys::open(&[mini::BUTTONS]).map(Self::Mini),
            Model::A30 => Buttons::open(!game).map(Self::A30),
        }
    }

    /// Wait up to `ms` for buttons to be pressed (true) or let go (false).
    pub fn wait(&mut self, ms: u64) -> io::Result<Vec<(Key, bool)>> {
        match self {
            Self::Flip(input) => input.wait(ms),
            Self::Mini(keys) => keys.wait(ms),
            Self::A30(buttons) => buttons.wait(ms),
        }
    }
}
