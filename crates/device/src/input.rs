//! The buttons, read straight from the kernel.

use std::io;
use std::os::fd::AsRawFd;
use std::thread::sleep;
use std::time::{Duration, Instant};

use evdev::{Device, KeyCode};

use crate::keys::{Key, Pad};

pub struct Input {
    /// The gamepad, then whatever has the volume keys and power button.
    devices: Vec<Device>,
    pad: Pad,
}

impl Input {
    /// Open the gamepad with this name, waiting a little for it to appear.
    pub fn open(name: &str) -> io::Result<Self> {
        let start = Instant::now();
        loop {
            let mut devices: Vec<Device> = evdev::enumerate()
                .map(|(_, d)| d)
                .filter(|d| {
                    let has = |key| d.supported_keys().is_some_and(|keys| keys.contains(key));
                    d.name() == Some(name) || has(KeyCode::KEY_VOLUMEUP) || has(KeyCode::KEY_POWER)
                })
                .collect();
            devices.sort_by_key(|d| d.name() != Some(name));
            if devices.first().is_some_and(|d| d.name() == Some(name)) {
                for device in &devices {
                    device.set_nonblocking(true)?;
                }
                return Ok(Self { devices, pad: Pad::default() });
            }
            if start.elapsed() > Duration::from_secs(5) {
                return Err(io::Error::new(io::ErrorKind::NotFound, format!("no gamepad called {name}")));
            }
            sleep(Duration::from_millis(50));
        }
    }

    /// Wait up to `ms` for buttons to be pressed (true) or let go (false).
    pub fn wait(&mut self, ms: u64) -> io::Result<Vec<(Key, bool)>> {
        let mut fds: Vec<_> =
            self.devices.iter().map(|d| libc::pollfd { fd: d.as_raw_fd(), events: libc::POLLIN, revents: 0 }).collect();
        // SAFETY: the pointer and count describe one vector, which outlives the call.
        if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, ms as libc::c_int) } <= 0 {
            return Ok(Vec::new());
        }
        let mut keys = Vec::new();
        for (device, _) in self.devices.iter_mut().zip(&fds).filter(|(_, fd)| fd.revents != 0) {
            match device.fetch_events() {
                Ok(events) => keys.extend(events.flat_map(|e| self.pad.event(e.event_type().0, e.code(), e.value()))),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
        }
        Ok(keys)
    }
}
