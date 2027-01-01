//! The Miyoo A30 on its stock system. Everything here is best effort: a menu
//! without a battery level beats no menu.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::keys::{Key, Pad, Stick};
use crate::mini::Keys;
use crate::write;

pub struct A30;

/// What the backlight is set to for brightness 1 to 10, out of 255.
const BACKLIGHT: [u8; 10] = [3, 5, 7, 10, 15, 25, 50, 90, 150, 255];
const SUPPLY: &str = "/sys/class/power_supply";
const CORES: &str = "/sys/devices/system/cpu";

impl A30 {
    pub const NAME: &str = "Miyoo A30";
    pub const LIBRARIES: &str = "/usr/miyoo/lib:/usr/lib:/lib";
    /// The port that the stick sends its place to.
    pub const STICK: &str = "/dev/ttyS0";

    /// Its chip is an Allwinner; no other handheld here has one, or the screen
    /// driver that comes with it.
    pub fn is_this() -> bool {
        fs::read_to_string("/proc/cpuinfo").is_ok_and(|t| t.contains("sun8i")) || Path::new("/dev/disp").exists()
    }

    pub fn start() {
        // Stock's start program, which would end us; its handling of the volume
        // and power buttons, which is ours now; and its USB file sharing.
        for name in ["main", "keymon", "MtpDaemon"] {
            let _ = Command::new("killall").args(["-9", name]).stderr(Stdio::null()).status();
        }
        let _ = Command::new("ifconfig").args(["lo", "127.0.0.1", "up"]).status();
    }

    /// 1 to 10.
    pub fn set_brightness(level: u8) {
        let level = BACKLIGHT[usize::from(level.clamp(1, 10)) - 1];
        write("/sys/devices/virtual/disp/disp/attr/lcdbl", &level.to_string());
    }

    /// 0 to 20. The sound moves to headphones by itself.
    pub fn set_volume(level: u8) {
        // Stock has a second control before the chip's own. That one stays fully
        // up. It isn't there until something has played.
        mixer(&["sset", "Soft Volume Master", "100%"]);
        mixer(&["sset", "headphone volume", &format!("{}%", u32::from(level.min(20)) * 5)]);
    }

    /// All the speed there is for a game; as needed otherwise.
    pub fn fast(on: bool) {
        if on {
            // Stock turns some off to save power.
            for core in 1..4 {
                write(&format!("{CORES}/cpu{core}/online"), "1");
            }
        }
        write(&format!("{CORES}/cpu0/cpufreq/scaling_governor"), if on { "performance" } else { "ondemand" });
    }

    pub fn sleep() -> bool {
        let slept = write("/sys/power/state", "mem");
        // Sleeping cuts the sound chip's paths, and nothing else joins them again.
        for side in ["L", "R"] {
            mixer(&["cset", &format!("name=DAC{side} Mixer AIF1DA0{side} Switch"), "on"]);
        }
        slept
    }

    /// Percent, and whether it is plugged in.
    pub fn battery() -> (Option<u8>, bool) {
        let read = |name: &str| fs::read_to_string(format!("{SUPPLY}/{name}")).unwrap_or_default();
        let plugged = ["ac/online", "usb/online"].iter().any(|n| read(n).trim() == "1");
        (read("battery/capacity").trim().parse().ok(), plugged)
    }

    pub fn firmware() -> String {
        fs::read_to_string("/usr/miyoo/version").unwrap_or_default().trim().to_owned()
    }
}

fn mixer(what: &[&str]) {
    let result = Command::new("amixer").arg("-q").args(what).stdin(Stdio::null()).stderr(Stdio::null()).status();
    if let Err(e) = result {
        eprintln!("Can't run amixer: {e}");
    }
}

/// The buttons, and the stick, which works like the d-pad in the menu.
pub struct Buttons {
    keys: Keys,
    stick: Option<(File, Stick)>,
    pad: Pad,
}

impl Buttons {
    /// Only one program can read the stick, so in a game RetroArch does.
    pub fn open(with_stick: bool) -> io::Result<Self> {
        // The second has the power button.
        let keys = Keys::open(&["/dev/input/event3", "/dev/input/event0"])?;
        let stick = with_stick.then(|| open_stick(Path::new(A30::STICK)));
        let stick = stick.and_then(|s| s.inspect_err(|e| eprintln!("No stick: {e}")).ok());
        Ok(Self { keys, stick: stick.map(|s| (s, Stick::default())), pad: Pad::default() })
    }

    pub fn wait(&mut self, ms: u64) -> io::Result<Vec<(Key, bool)>> {
        let mut out = self.keys.wait_with(self.stick.as_ref().map(|(file, _)| file.as_raw_fd()), ms)?;
        if let Some((file, stick)) = &mut self.stick {
            let mut bytes = [0; 256];
            if let Ok(length) = file.read(&mut bytes)
                && let Some(place) = stick.bytes(&bytes[..length])
            {
                for (axis, value) in place.into_iter().enumerate() {
                    out.extend(self.pad.event(3, axis as u16, value));
                }
            }
        }
        Ok(out)
    }
}

fn open_stick(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK).open(path)?;
    // SAFETY: `how` is filled in before it is used, and only for an open file.
    unsafe {
        let mut how: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(file.as_raw_fd(), &mut how) == 0 {
            libc::cfmakeraw(&mut how);
            libc::cfsetspeed(&mut how, libc::B9600);
            how.c_cflag |= libc::CLOCAL | libc::CREAD;
            libc::tcsetattr(file.as_raw_fd(), libc::TCSANOW, &how);
        }
    }
    Ok(file)
}
