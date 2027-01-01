//! The Miyoo Mini family on its stock system: Mini, Mini Plus and Mini Flip.
//! Everything here is best effort: a menu without a battery level beats no menu.

use std::fs::{self, File, OpenOptions};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::keys::Key;
use crate::write;

pub struct Mini {
    /// The Plus and Flip have a power chip, which knows the battery well.
    power_chip: bool,
    /// The Flip, and later Minis, have more pixels than stock uses.
    pub wide: bool,
}

/// Its program for that chip, only there if the chip is.
const POWER_CHIP: &str = "/customer/app/axp_test";
/// The Wi-Fi chip's driver, as the kernel calls it.
const WIFI_DRIVER: &str = "8188fu";
const PWM: &str = "/sys/class/pwm/pwmchip0";
/// Brightness 1 to 10. Stock's range ends at 100, though the period is longer.
const BACKLIGHT: [u8; 10] = [4, 6, 9, 12, 17, 25, 35, 50, 70, 100];
const FRAMEBUFFER: &str = "/proc/mi_modules/fb/mi_fb0";
const SOUND: &str = "/proc/mi_modules/mi_ao/mi_ao0";
/// Our sound driver for RetroArch reads this when a game starts.
const VOLUME: &str = "/tmp/yinz/volume";
const GOVERNOR: &str = "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor";
/// 1 while something charges the Mini, which has no power chip to ask.
const CHARGER: &str = "/sys/class/gpio/gpio59/value";
const LID: &str = "/sys/devices/soc0/soc/soc:hall-mh248/hallvalue";

impl Mini {
    pub const LIBRARIES: &str = "/config/lib:/customer/lib:/lib";

    pub fn find() -> Option<Self> {
        Path::new("/customer/app").is_dir().then(|| Self {
            power_chip: Path::new(POWER_CHIP).exists(),
            wide: fs::read_to_string("/sys/class/graphics/fb0/modes").is_ok_and(|m| m.contains("752x560")),
        })
    }

    pub fn name(&self) -> &'static str {
        match (self.power_chip, self.wide) {
            (false, false) => "Miyoo Mini",
            (false, true) => "Miyoo Mini V4",
            (true, false) => "Miyoo Mini Plus",
            (true, true) => "Miyoo Mini Flip",
        }
    }

    pub fn start(&self) {
        // Stock's start program, which would end us; its handling of the volume
        // and power buttons, which is ours now; what holds the sound output; and
        // a way in over Wi-Fi without a password.
        for name in ["main", "keymon", "audioserver", "audio_all_test", "telnetd"] {
            let _ = Command::new("killall").args(["-9", name]).stderr(Stdio::null()).status();
        }
        let _ = Command::new("ifconfig").args(["lo", "127.0.0.1", "up"]).status();
        if !Path::new(PWM).join("pwm0").exists() {
            write(&format!("{PWM}/export"), "0");
            write(&format!("{PWM}/pwm0/period"), "800");
        }
        write(&format!("{PWM}/pwm0/enable"), "1");
        // Reading this wakes the screen up.
        let _ = fs::read("/proc/ls");
        if !self.power_chip && !Path::new(CHARGER).exists() {
            write("/sys/class/gpio/export", "59");
            write("/sys/class/gpio/gpio59/direction", "in");
        }
    }

    pub fn set_brightness(level: u8) {
        let duty = BACKLIGHT[usize::from(level.clamp(1, 10)) - 1];
        write(&format!("{PWM}/pwm0/duty_cycle"), &duty.to_string());
    }

    /// 0 to 20. The chip moves the sound to headphones by itself.
    pub fn set_volume(level: u8) {
        let loudness = decibels(level);
        write(VOLUME, &loudness.to_string());
        // Only there while something has the sound output open.
        if Path::new(SOUND).exists() {
            let mute = u8::from(level == 0);
            for command in [
                format!("set_ao_volume 0 {loudness}dB\n"),
                format!("set_ao_volume 1 {loudness}dB\n"),
                format!("set_ao_mute {mute}\n"),
            ] {
                write(SOUND, &command);
            }
        }
    }

    /// The same models have both chips.
    pub fn has_wifi(&self) -> bool {
        self.power_chip
    }

    /// The power chip feeds the Wi-Fi chip, which then appears as if plugged in.
    pub fn wifi_power(on: bool) {
        if on {
            load_wifi_driver();
        } else {
            let _ = Command::new("ifconfig").args(["wlan0", "down"]).stderr(Stdio::null()).status();
        }
        let switch = if on { "wifion" } else { "wifioff" };
        let result = Command::new(POWER_CHIP)
            .arg(switch)
            .env("LD_LIBRARY_PATH", Self::LIBRARIES)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status();
        if let Err(e) = result {
            eprintln!("Can't run {POWER_CHIP} {switch}: {e}");
        }
    }

    pub fn wpa_supplicant() -> Command {
        let stock = "/customer/app/wpa_supplicant";
        let mut command = Command::new(if Path::new(stock).exists() { stock } else { "wpa_supplicant" });
        command.env("LD_LIBRARY_PATH", Self::LIBRARIES);
        command
    }

    /// All the speed there is for a game; as needed otherwise.
    pub fn fast(on: bool) {
        write(GOVERNOR, if on { "performance" } else { "ondemand" });
    }

    pub fn lid_closed() -> bool {
        fs::read_to_string(LID).is_ok_and(|v| v.trim() == "0")
    }

    /// These can't really sleep. The screen goes off and the processor slows
    /// down until the power button is pressed or the lid opens.
    pub fn nap(&self) -> bool {
        let Ok(mut keys) = Keys::open() else { return false };
        let before = fs::read_to_string(GOVERNOR).unwrap_or_default();
        write(FRAMEBUFFER, "GUI_SHOW 0 off");
        write(&format!("{PWM}/pwm0/enable"), "0");
        write(GOVERNOR, "powersave");
        let mut closed = Self::lid_closed();
        // Only what is pressed from here on wakes it.
        while keys.wait(0).is_ok_and(|keys| !keys.is_empty()) {}
        loop {
            if keys.wait(500).is_ok_and(|keys| keys.contains(&(Key::Power, true))) {
                break;
            }
            let was_closed = std::mem::replace(&mut closed, Self::lid_closed());
            if was_closed && !closed {
                break;
            }
        }
        if !before.trim().is_empty() {
            write(GOVERNOR, before.trim());
        }
        write(FRAMEBUFFER, "GUI_SHOW 0 on");
        write(&format!("{PWM}/pwm0/enable"), "1");
        true
    }

    /// Percent, and whether it is plugged in.
    pub fn battery(&self) -> (Option<u8>, bool) {
        if self.power_chip {
            let percent = power_chip(0xB9).map(|v| (v & 0x7F).min(100));
            // One bit for each way in for power.
            return (percent, power_chip(0x00).is_some_and(|v| v & 0xA0 != 0));
        }
        let charging = fs::read_to_string(CHARGER).is_ok_and(|v| v.trim() == "1");
        (battery_voltage().map(percent), charging)
    }

    pub fn firmware() -> String {
        let settings = Command::new("/etc/fw_printenv").stdin(Stdio::null()).stderr(Stdio::null()).output();
        let settings = settings.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        settings.lines().find_map(|l| l.strip_prefix("miyoo_version=")).unwrap_or_default().trim().to_owned()
    }

    /// The Mini has nothing that can cut its own power: stock makes it restart,
    /// and it stays off because nobody holds the button.
    pub fn off_command(&self) -> &'static str {
        if self.power_chip { "poweroff" } else { "reboot" }
    }
}

/// Stock normally has it loaded. If not, load the handheld's own copy.
fn load_wifi_driver() {
    if fs::read_to_string("/proc/modules").is_ok_and(|m| m.lines().any(|l| l.starts_with(WIFI_DRIVER))) {
        return;
    }
    let name = format!("{WIFI_DRIVER}.ko");
    let Some(file) = ["/config", "/customer", "/lib/modules"].iter().find_map(|f| find(Path::new(f), &name)) else {
        return eprintln!("Wi-Fi: its driver isn't loaded, and there is no {name} on this handheld");
    };
    println!("Wi-Fi: loading {}", file.display());
    if let Err(e) = Command::new("insmod").arg(&file).status() {
        eprintln!("Can't run insmod: {e}");
    }
}

/// A file by its name, anywhere in a folder. Links are not followed.
fn find(folder: &Path, name: &str) -> Option<PathBuf> {
    fs::read_dir(folder).ok()?.flatten().find_map(|entry| match entry.file_type() {
        Ok(kind) if kind.is_dir() => find(&entry.path(), name),
        Ok(kind) if kind.is_file() && entry.file_name() == name => Some(entry.path()),
        _ => None,
    })
}

/// Steps that sound even: from almost nothing to as loud as is clean.
fn decibels(level: u8) -> i32 {
    ((f32::from(level.min(20)) + 1.0).log10() / 21f32.log10() * 60.0 - 60.0).round() as i32
}

/// One of the power chip's registers.
fn power_chip(register: u8) -> Option<u8> {
    #[repr(C)]
    struct Message {
        address: u16,
        flags: u16,
        length: u16,
        data: *mut u8,
    }
    #[repr(C)]
    struct Messages {
        messages: *mut Message,
        count: u32,
    }
    const ADDRESS: u16 = 0x34;
    const READ: u16 = 1;
    const TRANSFER: u32 = 0x0707;
    let bus = OpenOptions::new().read(true).write(true).open("/dev/i2c-1").ok()?;
    let (mut register, mut value) = (register, 0u8);
    let mut messages = [
        Message { address: ADDRESS, flags: 0, length: 1, data: &mut register },
        Message { address: ADDRESS, flags: READ, length: 1, data: &mut value },
    ];
    let mut transfer = Messages { messages: messages.as_mut_ptr(), count: 2 };
    // SAFETY: the messages and the bytes they point at outlive the call.
    let done = unsafe { libc::ioctl(bus.as_raw_fd(), TRANSFER as _, &mut transfer) };
    (done >= 0).then_some(value)
}

/// The Mini's own measure of its battery.
fn battery_voltage() -> Option<i32> {
    #[repr(C)]
    struct Reading {
        channel: i32,
        value: i32,
    }
    const START: u32 = 0x6100;
    const READ: u32 = 0x6101;
    let meter = File::open("/dev/sar").ok()?;
    let mut reading = Reading { channel: 0, value: 0 };
    // SAFETY: the first takes nothing; the second fills in `reading`.
    let done = unsafe {
        libc::ioctl(meter.as_raw_fd(), START as _, 0);
        libc::ioctl(meter.as_raw_fd(), READ as _, &mut reading)
    };
    (done >= 0 && reading.value > 0).then_some(reading.value)
}

/// The battery empties slowly at first and quickly at the end.
fn percent(reading: i32) -> u8 {
    let percent = match reading {
        578.. => 100.0,
        528..=577 => f64::from(reading) - 478.0,
        512..=527 => f64::from(reading) * 2.125 - 1068.0,
        480..=511 => f64::from(reading) * 0.51613 - 243.742,
        _ => 0.0,
    };
    percent.clamp(0.0, 100.0) as u8
}

/// The buttons, which the kernel presents as one keyboard.
pub struct Keys(File);

impl Keys {
    pub fn open() -> std::io::Result<Self> {
        use std::os::unix::fs::OpenOptionsExt;
        let start = Instant::now();
        loop {
            match OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open("/dev/input/event0") {
                Err(_) if start.elapsed() < Duration::from_secs(5) => thread::sleep(Duration::from_millis(50)),
                result => return result.map(Self),
            }
        }
    }

    /// Wait up to `ms` for buttons to be pressed (true) or let go (false).
    pub fn wait(&mut self, ms: u64) -> std::io::Result<Vec<(Key, bool)>> {
        use std::io::Read;
        let mut fd = libc::pollfd { fd: self.0.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one entry, which outlives the call.
        if unsafe { libc::poll(&mut fd, 1, ms as libc::c_int) } <= 0 {
            return Ok(Vec::new());
        }
        let mut events = [0u8; EVENT * 32];
        match self.0.read(&mut events) {
            // Never on a handheld, but a test uses an ordinary file.
            Ok(0) => {
                thread::sleep(Duration::from_millis(ms));
                Ok(Vec::new())
            }
            Ok(length) => Ok(events[..length].as_chunks().0.iter().filter_map(key).collect()),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }
}

/// The size of an event from a 32-bit kernel: 8 bytes of time, then kind, code
/// and value.
const EVENT: usize = 16;

fn key(event: &[u8; EVENT]) -> Option<(Key, bool)> {
    let short = |at: usize| u16::from_le_bytes([event[at], event[at + 1]]);
    let value = i32::from_le_bytes([event[12], event[13], event[14], event[15]]);
    // 2 is the kernel's own repeat, which we do ourselves.
    if short(8) != 1 || value > 1 {
        return None;
    }
    let key = match short(10) {
        103 => Key::Up,
        108 => Key::Down,
        105 => Key::Left,
        106 => Key::Right,
        57 => Key::A,
        29 => Key::B,
        42 => Key::X,
        1 => Key::Menu,
        114 => Key::VolumeDown,
        115 => Key::VolumeUp,
        116 => Key::Power,
        _ => return None,
    };
    Some((key, value == 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_percent() {
        assert_eq!([400, 480, 511, 512, 527, 528, 577, 600].map(percent), [0, 4, 20, 20, 51, 50, 99, 100]);
    }

    #[test]
    fn finds_a_driver() {
        let folder = std::env::temp_dir().join(format!("yinz-find-{}", std::process::id()));
        fs::create_dir_all(folder.join("a/b")).unwrap();
        fs::write(folder.join("a/b/x.ko"), "").unwrap();
        assert_eq!(find(&folder, "x.ko"), Some(folder.join("a/b/x.ko")));
        assert_eq!(find(&folder, "y.ko"), None);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn volume_in_decibels() {
        assert_eq!([0, 1, 10, 20, 99].map(decibels), [-60, -46, -13, 0, 0]);
    }

    #[test]
    fn events() {
        let event = |kind: u16, code: u16, value: i32| {
            let mut event = [0u8; EVENT];
            event[8..10].copy_from_slice(&kind.to_le_bytes());
            event[10..12].copy_from_slice(&code.to_le_bytes());
            event[12..].copy_from_slice(&value.to_le_bytes());
            key(&event)
        };
        assert_eq!(event(1, 57, 1), Some((Key::A, true)));
        assert_eq!(event(1, 57, 0), Some((Key::A, false)));
        assert_eq!(event(1, 57, 2), None, "the kernel's own repeat");
        assert_eq!(event(0, 0, 0), None);
        assert_eq!(event(1, 28, 1), None, "Start does nothing in the menu");
    }
}
