//! The Miyoo Flip and Flip V2 on their stock system. Everything here is best
//! effort: a menu without a battery level beats no menu.

use std::fs;
use std::io;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::{btkeeper, keeper, wifi, write};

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

    pub fn headphones() -> bool {
        fs::read_to_string(HEADPHONES).is_ok_and(|v| v.trim() == "0")
    }

    pub fn lid_closed() -> bool {
        fs::read_to_string("/sys/devices/platform/hall-mh248/hallvalue").is_ok_and(|v| v.trim() == "0")
    }

    /// Set the volume, 0 to 20, and choose the speaker or headphones.
    pub fn set_volume(level: u8) {
        mixer(&route_script(level, Self::headphones()));
        btkeeper::set_volume(level);
    }

    /// From one volume to another without the short silence of `set_volume`.
    pub fn change_volume(from: u8, to: u8) {
        if from == 0 || to == 0 {
            return Self::set_volume(to);
        }
        mixer(&format!("cset numid=5 {}\n", loudness(to)));
        btkeeper::set_volume(to);
    }

    /// Sleep until the power button or lid wakes it. Says whether it slept.
    pub fn sleep() -> bool {
        write("/sys/power/mem_sleep", "deep");
        write("/sys/power/state", "mem")
    }

    pub fn wifi_on() {
        radio_power(true);
    }

    pub fn wifi_off() {
        // Bluetooth is on the same chip.
        if keeper::running(btkeeper::NAME) {
            let _ = Command::new("ifconfig").args([wifi::INTERFACE, "down"]).stderr(Stdio::null()).status();
        } else {
            radio_power(false);
        }
    }

    pub fn bluetooth_on() -> io::Result<()> {
        radio_power(true);
        if !Path::new("/sys/module/rtk_btusb").exists() {
            Command::new("insmod").arg("/lib/modules/rtk_btusb.ko").status()?;
        }
        let start = Instant::now();
        while Self::bluetooth_works().is_err() {
            if start.elapsed() > Duration::from_secs(15) {
                return Self::bluetooth_works();
            }
            thread::sleep(Duration::from_millis(200));
        }
        Self::unblock("bluetooth");
        Ok(())
    }

    /// Call after the keeper has stopped.
    pub fn bluetooth_off() {
        let _ = Command::new("hciconfig").args(["hci0", "down"]).stderr(Stdio::null()).status();
        if !keeper::running(wifi::NAME) {
            radio_power(false);
        }
    }

    pub fn bluetooth_works() -> io::Result<()> {
        let there = Path::new("/sys/class/bluetooth/hci0").exists();
        if there { Ok(()) } else { Err(io::Error::other("the radio isn't there")) }
    }

    /// Undo a software block, which the chip can come up with. Wi-Fi is "wlan".
    pub fn unblock(radio: &str) {
        for switch in fs::read_dir("/sys/class/rfkill").into_iter().flatten().flatten() {
            let switch = switch.path();
            if fs::read_to_string(switch.join("type")).is_ok_and(|t| t.trim() == radio) {
                write(&switch.join("soft").to_string_lossy(), "0");
            }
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

/// The chip that has both Wi-Fi and Bluetooth.
fn radio_power(on: bool) {
    write("/sys/class/rkwifi/wifi_power", if on { "1" } else { "0" });
}

fn loudness(level: u8) -> u32 {
    u32::from(level.min(20)) * 5
}

fn mixer(script: &str) {
    let mixer = Command::new("amixer").args(["-q", "-s"]).stdin(Stdio::piped()).spawn();
    let result = mixer.and_then(|mut m| {
        m.stdin.take().expect("piped").write_all(script.as_bytes())?;
        m.wait()
    });
    if let Err(e) = result {
        eprintln!("Can't set the volume: {e}");
    }
}

/// Commands for the sound chip: control 2 is where sound goes (0 nowhere, 2 the
/// speaker, 3 headphones) and control 5 how loud it is.
fn route_script(level: u8, headphones: bool) -> String {
    if level == 0 {
        return "cset numid=2 0\n".into();
    }
    let loudness = loudness(level);
    // The driver ignores a loudness it thinks is already set, though choosing
    // an output resets it. So set another one first while nothing plays.
    let other = if loudness == 100 { 95 } else { 100 };
    let output = if headphones { 3 } else { 2 };
    format!("cset numid=2 0\ncset numid=5 {other}\ncset numid=2 {output}\ncset numid=5 {loudness}\n")
}
