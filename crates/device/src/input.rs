//! The buttons, read straight from the kernel.

use std::os::fd::AsRawFd;
use std::thread::sleep;
use std::time::{Duration, Instant};
use std::{fs, io};

use evdev::{Device, KeyCode};

use crate::keys::{Key, Pad};

const FOLDER: &str = "/dev/input";
/// Between looks for a controller that came.
const LOOK: Duration = Duration::from_secs(1);

pub struct Input {
    name: &'static str,
    /// The gamepad, then whatever has the volume keys and power button, and
    /// Bluetooth controllers.
    devices: Vec<(Device, Pad)>,
    /// How many there were of any kind, to notice one that comes.
    count: usize,
    look_at: Instant,
}

fn has(device: &Device, key: KeyCode) -> bool {
    device.supported_keys().is_some_and(|keys| keys.contains(key))
}

fn count() -> usize {
    fs::read_dir(FOLDER).map_or(0, Iterator::count)
}

/// Where a gamepad that isn't this one comes among all gamepads. SDL numbers them
/// in the same order.
pub fn other_pad(name: &str) -> Option<usize> {
    let number =
        |path: &std::path::Path| path.to_string_lossy().trim_start_matches(|c: char| !c.is_ascii_digit()).parse();
    let mut pads: Vec<(u32, bool)> = evdev::enumerate()
        .filter(|(_, d)| has(d, KeyCode::BTN_SOUTH))
        .map(|(path, d)| (number(&path).unwrap_or(u32::MAX), d.name() == Some(name)))
        .collect();
    pads.sort_unstable();
    pads.iter().position(|(_, ours)| !ours)
}

impl Input {
    /// Open the gamepad with this name, waiting a little for it to appear.
    pub fn open(name: &'static str) -> io::Result<Self> {
        let start = Instant::now();
        loop {
            let count = count();
            let mut devices: Vec<Device> = evdev::enumerate()
                .map(|(_, d)| d)
                .filter(|d| {
                    let keys = [KeyCode::KEY_VOLUMEUP, KeyCode::KEY_POWER, KeyCode::BTN_SOUTH];
                    d.name() == Some(name) || keys.into_iter().any(|key| has(d, key))
                })
                .collect();
            devices.sort_by_key(|d| d.name() != Some(name));
            if devices.first().is_some_and(|d| d.name() == Some(name)) {
                for device in &devices {
                    device.set_nonblocking(true)?;
                }
                let devices = devices.into_iter().map(|d| (d, Pad::default())).collect();
                return Ok(Self { name, devices, count, look_at: Instant::now() + LOOK });
            }
            if start.elapsed() > Duration::from_secs(5) {
                return Err(io::Error::new(io::ErrorKind::NotFound, format!("no gamepad called {name}")));
            }
            sleep(Duration::from_millis(50));
        }
    }

    /// Wait up to `ms` for buttons to be pressed (true) or let go (false).
    pub fn wait(&mut self, ms: u64) -> io::Result<Vec<(Key, bool)>> {
        let mut keys = Vec::new();
        if Instant::now() >= self.look_at {
            self.look_at = Instant::now() + LOOK;
            if count() != self.count {
                let old = std::mem::replace(self, Self::open(self.name)?);
                keys.extend(old.devices.into_iter().flat_map(|(_, pad)| pad.gone()));
            }
        }
        let mut fds: Vec<_> = self
            .devices
            .iter()
            .map(|(d, _)| libc::pollfd { fd: d.as_raw_fd(), events: libc::POLLIN, revents: 0 })
            .collect();
        // SAFETY: the pointer and count describe one vector, which outlives the call.
        if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, ms as libc::c_int) } <= 0 {
            return Ok(keys);
        }
        for n in (0..fds.len()).rev().filter(|n| fds[*n].revents != 0) {
            let (device, pad) = &mut self.devices[n];
            let ours = n == 0;
            let gone = match device.fetch_events() {
                Ok(events) => {
                    for e in events {
                        let (kind, code, value) = (e.event_type().0, e.code(), e.value());
                        if ours {
                            keys.extend(pad.event(kind, code, value));
                        } else {
                            keys.extend(pad.other_event(kind, code, value));
                        }
                    }
                    false
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => false,
                Err(e) if ours => return Err(e),
                // A controller that was switched off.
                Err(_) => true,
            };
            if gone {
                keys.extend(self.devices.remove(n).1.gone());
            }
        }
        Ok(keys)
    }
}
