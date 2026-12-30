//! The gamepad, read straight from the kernel.

use std::io;
use std::os::fd::AsRawFd;
use std::thread::sleep;
use std::time::{Duration, Instant};

use evdev::Device;

use crate::keys::{Key, Pad};

pub struct Input {
    device: Device,
    pad: Pad,
}

impl Input {
    /// Open the gamepad with this name, waiting a little for it to appear.
    pub fn open(name: &str) -> io::Result<Self> {
        let start = Instant::now();
        loop {
            if let Some((_, device)) = evdev::enumerate().find(|(_, d)| d.name() == Some(name)) {
                device.set_nonblocking(true)?;
                return Ok(Self { device, pad: Pad::default() });
            }
            if start.elapsed() > Duration::from_secs(5) {
                return Err(io::Error::new(io::ErrorKind::NotFound, format!("no gamepad called {name}")));
            }
            sleep(Duration::from_millis(50));
        }
    }

    /// Wait up to `ms` for buttons to be pressed (true) or let go (false).
    pub fn wait(&mut self, ms: u64) -> io::Result<Vec<(Key, bool)>> {
        let mut fd = libc::pollfd { fd: self.device.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd, and the count says one.
        if unsafe { libc::poll(&mut fd, 1, ms as libc::c_int) } <= 0 {
            return Ok(Vec::new());
        }
        let events = match self.device.fetch_events() {
            Ok(events) => events,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let pad = &mut self.pad;
        Ok(events.flat_map(|e| pad.event(e.event_type().0, e.code(), e.value())).collect())
    }
}
