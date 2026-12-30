//! The Miyoo Flip and Flip V2 on their stock system. Everything here is best
//! effort: a menu without a battery level beats no menu.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

pub struct Flip;

const PAD: &str = "MIYOO Player1";
/// What the backlight is set to for brightness 1 to 10, out of 255.
const BACKLIGHT: [u8; 10] = [20, 35, 45, 60, 80, 100, 120, 150, 180, 220];
/// 0 while headphones are plugged in.
const HEADPHONES: &str = "/sys/class/gpio/gpio150/value";
const BATTERY: &str = "/sys/class/power_supply/battery";

impl Flip {
    pub const NAME: &str = "Miyoo Flip";
    pub const SCREEN: &str = "/dev/dri/card0";
    pub const PAD: &str = PAD;
    /// Where stock keeps its libraries, the graphics driver among them.
    pub const LIBRARIES: &str = "/usr/miyoo/lib:/usr/lib:/lib";

    /// Is this a Flip? Its chip is the only one here with Cortex-A55 cores.
    pub fn is_this() -> bool {
        fs::read_to_string("/proc/cpuinfo").is_ok_and(|t| t.contains("0xd05"))
    }

    /// Get the hardware ready. Stock's own menu normally does this.
    pub fn start() {
        // The gamepad only exists while Miyoo's program for it runs.
        let pads = fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
        if !pads.contains(PAD) {
            let started = Command::new("/usr/miyoo/bin/miyoo_inputd")
                .env("LD_LIBRARY_PATH", Self::LIBRARIES)
                .current_dir("/")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            if let Err(e) = started {
                eprintln!("Can't start miyoo_inputd: {e}");
            }
        }
        // Buttons as a gamepad, not as a keyboard.
        write("/sys/class/miyooio_chr_dev/joy_type", "-1");
        if !Path::new(HEADPHONES).exists() {
            write("/sys/class/gpio/export", "150");
            write("/sys/class/gpio/gpio150/direction", "in");
        }
        // RetroArch takes commands over the loopback network.
        let _ = Command::new("ifconfig").args(["lo", "127.0.0.1", "up"]).status();
    }

    /// 1 to 10.
    pub fn set_brightness(level: u8) {
        let level = BACKLIGHT[usize::from(level.clamp(1, 10)) - 1];
        write("/sys/class/backlight/backlight/brightness", &level.to_string());
    }

    /// 0 to 20.
    pub fn set_volume(level: u8) {
        let headphones = fs::read_to_string(HEADPHONES).is_ok_and(|v| v.trim() == "0");
        let mixer = Command::new("amixer").args(["-q", "-s"]).stdin(Stdio::piped()).spawn();
        let result = mixer.and_then(|mut m| {
            m.stdin.take().expect("piped").write_all(mixer_script(level, headphones).as_bytes())?;
            m.wait()
        });
        if let Err(e) = result {
            eprintln!("Can't set the volume: {e}");
        }
    }

    /// Percent, and whether it is charging.
    pub fn battery() -> (Option<u8>, bool) {
        let read = |name: &str| fs::read_to_string(format!("{BATTERY}/{name}")).unwrap_or_default();
        // "Full" means plugged in with nothing left to charge.
        (read("capacity").trim().parse().ok(), matches!(read("status").trim(), "Charging" | "Full"))
    }

    pub fn firmware() -> String {
        fs::read_to_string("/usr/miyoo/version").unwrap_or_default().trim().to_owned()
    }
}

/// Commands for the sound chip: control 2 is where sound goes (0 nowhere, 2 the
/// speaker, 3 headphones) and control 5 how loud it is.
fn mixer_script(level: u8, headphones: bool) -> String {
    if level == 0 {
        return "cset numid=2 0\n".into();
    }
    let loudness = u32::from(level.min(20)) * 5;
    // The driver ignores a loudness it thinks is already set, though choosing
    // an output resets it. So set another one first while nothing plays.
    let other = if loudness == 100 { 95 } else { 100 };
    let output = if headphones { 3 } else { 2 };
    format!("cset numid=2 0\ncset numid=5 {other}\ncset numid=2 {output}\ncset numid=5 {loudness}\n")
}

fn write(path: &str, value: &str) {
    if let Err(e) = fs::write(path, value) {
        eprintln!("Can't write {path}: {e}");
    }
}
