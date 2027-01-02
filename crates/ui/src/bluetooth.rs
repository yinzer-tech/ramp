//! The Bluetooth screen.

use crate::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Radio {
    #[default]
    Starting,
    On,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DeviceKind {
    Headphones,
    Controller,
    Unknown,
}

/// How a device and this handheld get on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Link {
    New,
    Saved,
    Connecting,
    Connected,
    /// The last try didn't work.
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub address: String,
    pub name: String,
    pub kind: DeviceKind,
    pub link: Link,
}

impl App {
    /// The selected device. The first row is the switch.
    fn device(&self) -> Option<&Device> {
        let cursor = self.view().cursor;
        self.online.devices.get(cursor.checked_sub(1)?).filter(|_| self.settings.bluetooth)
    }

    pub(crate) fn open_device(&mut self) -> Option<Action> {
        if self.view().cursor == 0 {
            self.settings.bluetooth = !self.settings.bluetooth;
            self.online = Online::default();
            self.settings.save(&self.card);
            return Some(Action::Apply(self.settings.clone()));
        }
        let device = self.device()?;
        match device.link {
            Link::New | Link::Saved | Link::Failed => Some(Action::Connect(device.address.clone())),
            Link::Connected => Some(Action::Disconnect(device.address.clone())),
            Link::Connecting => None,
        }
    }

    pub(crate) fn unpair_device(&mut self) -> Option<Action> {
        let device = self.device().filter(|d| !matches!(d.link, Link::New | Link::Connecting))?;
        Some(Action::Unpair(device.address.clone()))
    }

    pub(crate) fn bluetooth_hints(&self) -> Vec<(&'static str, &'static str)> {
        let link = self.device().map(|d| d.link);
        let a = match link {
            None if self.view().cursor > 0 => None,
            None => Some(if self.settings.bluetooth { "Turn Off" } else { "Turn On" }),
            Some(Link::New) => Some("Pair"),
            Some(Link::Saved) => Some("Connect"),
            Some(Link::Failed) => Some("Try Again"),
            Some(Link::Connected) => Some("Disconnect"),
            Some(Link::Connecting) => None,
        };
        let mut hints: Vec<_> = a.map(|a| ("A", a)).into_iter().collect();
        hints.push(("B", "Back"));
        if matches!(link, Some(Link::Saved | Link::Failed | Link::Connected)) {
            hints.push(("X", "Forget"));
        }
        hints
    }

    pub(crate) fn draw_bluetooth(&self, c: &mut Canvas, ms: u64) {
        let p = &self.palette;
        let view = self.view();
        let right = c.width - MARGIN;
        for n in (view.top..self.count(Screen::Bluetooth)).take(LIST_ROWS) {
            let y = LIST_TOP + (n - view.top) as f32 * ROW;
            let middle = y + ROW / 2.0;
            let selected = n == view.cursor;
            if selected {
                self.draw_selection(c, y, c.width, ROW);
            }
            let color = if selected { p.text } else { p.quiet };
            let Some(device) = n.checked_sub(1).map(|n| &self.online.devices[n]) else {
                c.text("Bluetooth", MARGIN, middle, 22.0, color, Align::Left);
                let on = if self.settings.bluetooth { "On" } else { "Off" };
                c.text(on, right, middle, 22.0, color, Align::Right);
                continue;
            };
            let (note, note_color) = match device.link {
                Link::New => ("", p.quiet),
                Link::Saved => ("Saved", p.quiet),
                Link::Connecting => ("Connecting…", p.quiet),
                Link::Connected => ("Connected", p.good),
                Link::Failed => ("Didn't connect", p.bad),
            };
            let drawing = match device.kind {
                DeviceKind::Headphones => Some("headphones"),
                DeviceKind::Controller => Some("home-game"),
                DeviceKind::Unknown => None,
            };
            if let Some(drawing) = drawing {
                c.icon(drawing, if selected { p.quiet } else { p.muted }, MARGIN + 11.0, middle, 22.0, 3.4);
            }
            c.text(note, right, middle, 18.0, note_color, Align::Right);
            let x = MARGIN + 34.0;
            let room = right - c.measure(note, 18.0) - 16.0 - x;
            let slide = selected.then(|| ms.saturating_sub(self.moved_at));
            c.text_in(&device.name, x, middle, 22.0, color, room, slide);
        }
        if !self.settings.bluetooth {
            return self.draw_empty(c, "Bluetooth is off", "Turn it on to use wireless headphones or a controller");
        }
        if self.online.radio == Radio::Failed {
            self.draw_empty(c, "Bluetooth didn't start", "Turn it off and on again");
        } else if self.online.devices.is_empty() {
            let starting = self.online.radio == Radio::Starting;
            let title = if starting { "Starting Bluetooth…" } else { "Looking for devices…" };
            self.draw_empty(c, title, "Put the headphones or controller in pairing mode");
        }
        let sounding = |d: &Device| d.kind == DeviceKind::Headphones && d.link == Link::Connected;
        if self.settings.wifi && self.online.devices.iter().any(sounding) {
            c.text("Wi-Fi can make sound stutter", right, 450.0, 16.0, p.quiet, Align::Right);
        }
    }
}
