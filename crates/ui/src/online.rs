//! The Wi-Fi, keyboard and Send Games screens.

use crate::*;

/// How a network and this handheld get on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Standing {
    /// In range, never joined.
    New,
    /// Its kind of lock can't be opened.
    Unsupported,
    Saved,
    /// Saved, but not in range.
    Away,
    Joining,
    Joined,
    /// Joining failed, most likely over the password.
    Refused,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    /// What it is told apart by. Not always text.
    pub ssid: Vec<u8>,
    pub name: String,
    pub locked: bool,
    pub standing: Standing,
}

impl Network {
    fn is_saved(&self) -> bool {
        !matches!(self.standing, Standing::New | Standing::Unsupported)
    }
}

/// How far Send Games is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Sending {
    /// Not on a network yet.
    #[default]
    Waiting,
    Ready {
        address: String,
        code: String,
    },
    /// Too many wrong codes.
    Closed,
}

/// How far an update is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Update {
    /// Not on a network yet.
    #[default]
    Waiting,
    Checking,
    /// There is nothing newer.
    Newest,
    Found {
        version: String,
        notes: String,
        megabytes: u64,
    },
    /// In percent.
    Downloading(u8),
    Installing(u8),
    /// It is on the card. Yinz has to start again.
    Ready,
    /// What went wrong, and what to do about it.
    Failed(&'static str, &'static str),
}

/// What the device reports while one of these screens is open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Online {
    pub networks: Vec<Network>,
    pub sending: Sending,
    /// Files that arrived.
    pub received: u32,
    /// The one arriving now, in percent.
    pub arriving: Option<(String, u8)>,
    pub update: Update,
    pub radio: Radio,
    /// Bluetooth ones.
    pub devices: Vec<Device>,
}

/// What `Online` is needed for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Watching {
    Nothing,
    Networks,
    Sending,
    Update,
    Devices,
}

/// A password being typed.
#[derive(Default)]
pub(crate) struct Typing {
    ssid: Vec<u8>,
    name: String,
    pub text: String,
    layer: usize,
}

pub(crate) const KEYS: usize = 50;
const KEY_COLS: usize = 10;
/// The last row holds five keys, each two columns wide.
const WIDE: usize = 40;
const LAYERS: [&str; 3] = [
    "1234567890qwertyuiopasdfghjkl-zxcvbnm._@",
    "1234567890QWERTYUIOPASDFGHJKL-ZXCVBNM._@",
    // With the four above, every character a password can have.
    "1234567890!\"#$%&'()*+,/:;<=>?[\\]^`{|}~-_",
];
const SHORTEST: usize = 8;
const LONGEST: usize = 63;

impl App {
    /// What to pass to `set_online`, and whether to ask at all.
    pub fn watching(&self) -> Watching {
        match self.view().screen {
            Screen::Wifi | Screen::Keyboard if self.settings.wifi => Watching::Networks,
            Screen::Bluetooth if self.settings.bluetooth => Watching::Devices,
            Screen::Send => Watching::Sending,
            Screen::Update if self.settings.wifi => Watching::Update,
            _ => Watching::Nothing,
        }
    }

    /// Says whether anything on the screen changed.
    pub fn set_online(&mut self, online: Online) -> bool {
        if self.online == online {
            return false;
        }
        let n = self.view().cursor.checked_sub(1);
        let network = n.and_then(|n| self.online.networks.get(n)).map(|n| n.ssid.clone());
        let device = n.and_then(|n| self.online.devices.get(n)).map(|d| d.address.clone());
        self.online = online;
        if matches!(self.view().screen, Screen::Wifi | Screen::Bluetooth) {
            // The list changes order all the time; stay on the same one.
            let at = if self.view().screen == Screen::Wifi {
                network.and_then(|ssid| self.online.networks.iter().position(|n| n.ssid == ssid))
            } else {
                device.and_then(|address| self.online.devices.iter().position(|d| d.address == address))
            };
            if let Some(at) = at {
                self.views.last_mut().expect("a screen is always open").cursor = at + 1;
            }
            self.keep_in_view();
        }
        true
    }

    /// The selected network. The first row is the switch.
    fn network(&self) -> Option<&Network> {
        let cursor = self.view().cursor;
        self.online.networks.get(cursor.checked_sub(1)?).filter(|_| self.settings.wifi)
    }

    pub(crate) fn open_network(&mut self) -> Option<Action> {
        if self.view().cursor == 0 {
            self.settings.wifi = !self.settings.wifi;
            self.online = Online::default();
            self.settings.save(&self.card);
            return Some(Action::Apply(self.settings.clone()));
        }
        let network = self.network()?.clone();
        match network.standing {
            Standing::New | Standing::Refused if network.locked => {
                self.typing = Typing { ssid: network.ssid, name: network.name, ..Typing::default() };
                self.views.push(View { screen: Screen::Keyboard, cursor: KEY_COLS, top: 0 });
                None
            }
            Standing::New | Standing::Refused | Standing::Saved => {
                Some(Action::Join { ssid: network.ssid, password: None })
            }
            _ => None,
        }
    }

    pub(crate) fn forget_network(&mut self) -> Option<Action> {
        let network = self.network().filter(|n| n.is_saved())?;
        Some(Action::Forget(network.ssid.clone()))
    }

    pub(crate) fn type_key(&mut self, cursor: usize) -> Option<Action> {
        let typing = &mut self.typing;
        let key = match cursor.checked_sub(WIDE).map(|n| n / 2) {
            None => LAYERS[typing.layer].chars().nth(cursor)?,
            Some(0) => {
                typing.layer = usize::from(typing.layer != 1);
                return None;
            }
            Some(1) => {
                typing.layer = if typing.layer == 2 { 0 } else { 2 };
                return None;
            }
            Some(2) => ' ',
            Some(3) => {
                typing.text.pop();
                return None;
            }
            Some(_) if typing.text.len() < SHORTEST => return None,
            Some(_) => {
                let typed = std::mem::take(typing);
                self.views.pop();
                return Some(Action::Join { ssid: typed.ssid, password: Some(typed.text) });
            }
        };
        if typing.text.len() < LONGEST {
            typing.text.push(key);
        }
        None
    }

    pub(crate) fn delete_key(&mut self) {
        self.typing.text.pop();
    }

    pub(crate) fn step_key(cursor: usize, button: Button) -> usize {
        let (row, col) = (cursor / KEY_COLS, cursor % KEY_COLS);
        let by = if cursor >= WIDE { 2 } else { 1 };
        let last = KEYS / KEY_COLS - 1;
        let (row, col) = match button {
            Button::Up => (if row == 0 { last } else { row - 1 }, col),
            Button::Down => (if row == last { 0 } else { row + 1 }, col),
            Button::Left => (row, (col + KEY_COLS - by) % KEY_COLS),
            _ => (row, (col + by) % KEY_COLS),
        };
        row * KEY_COLS + if row == last { col / 2 * 2 } else { col }
    }

    pub(crate) fn online_hints(&self) -> Vec<(&'static str, &'static str)> {
        let View { screen, cursor, .. } = *self.view();
        let mut hints = Vec::new();
        match screen {
            Screen::Wifi if cursor == 0 => {
                hints.push(("A", if self.settings.wifi { "Turn Off" } else { "Turn On" }));
            }
            Screen::Wifi => match self.network().map(|n| n.standing) {
                Some(Standing::New | Standing::Saved) => hints.push(("A", "Join")),
                Some(Standing::Refused) => hints.push(("A", "Try Again")),
                _ => {}
            },
            Screen::Keyboard => hints.push(("A", "Type")),
            Screen::Update => match self.online.update {
                Update::Found { .. } => hints.push(("A", "Update")),
                Update::Failed(..) => hints.push(("A", "Try Again")),
                Update::Installing(_) | Update::Ready => return hints,
                _ => {}
            },
            _ => {}
        }
        hints.push(("B", "Back"));
        match screen {
            Screen::Keyboard => hints.push(("X", "Delete")),
            Screen::Wifi if self.network().is_some_and(Network::is_saved) => hints.push(("X", "Forget")),
            _ => {}
        }
        hints
    }

    pub(crate) fn draw_wifi(&self, c: &mut Canvas, ms: u64) {
        let p = &self.palette;
        let view = self.view();
        let right = c.width - MARGIN;
        for n in (view.top..self.count(Screen::Wifi)).take(LIST_ROWS) {
            let y = LIST_TOP + (n - view.top) as f32 * ROW;
            let middle = y + ROW / 2.0;
            let selected = n == view.cursor;
            if selected {
                self.draw_selection(c, y, c.width, ROW);
            }
            let color = if selected { p.text } else { p.quiet };
            let Some(network) = n.checked_sub(1).map(|n| &self.online.networks[n]) else {
                c.text("Wi-Fi", MARGIN, middle, 22.0, color, Align::Left);
                c.text(if self.settings.wifi { "On" } else { "Off" }, right, middle, 22.0, color, Align::Right);
                continue;
            };
            let (note, note_color) = match network.standing {
                Standing::New => ("", p.quiet),
                Standing::Unsupported => ("Not supported", p.quiet),
                Standing::Saved => ("Saved", p.quiet),
                Standing::Away => ("Not in range", p.quiet),
                Standing::Joining => ("Joining…", p.quiet),
                Standing::Joined => ("Connected", p.good),
                Standing::Refused => ("Wrong password?", p.bad),
            };
            let mut end = right;
            if network.locked {
                c.icon("lock", if selected { p.quiet } else { p.muted }, right - 9.0, middle, 20.0, 3.4);
                end -= 28.0;
            }
            c.text(note, end, middle, 18.0, note_color, Align::Right);
            let room = end - c.measure(note, 18.0) - 16.0 - MARGIN;
            let slide = selected.then(|| ms.saturating_sub(self.moved_at));
            c.text_in(&network.name, MARGIN, middle, 22.0, color, room, slide);
        }
        if self.settings.wifi && self.online.networks.is_empty() {
            self.draw_empty(c, "Looking for networks…", "This can take a few seconds");
        } else if !self.settings.wifi {
            self.draw_empty(c, "Wi-Fi is off", "Turn it on to send games and set the clock");
        }
    }

    pub(crate) fn draw_keyboard(&self, c: &mut Canvas) {
        let p = &self.palette;
        let typing = &self.typing;
        let cursor = self.view().cursor;
        let room = c.width - MARGIN * 2.0;
        c.text_in(&format!("Password for {}", typing.name), MARGIN, 82.0, 18.0, p.quiet, room, None);
        c.panel([MARGIN, 100.0, room, 46.0], 10.0, p.panel, None);
        // The end of a long one is what is being typed.
        let mut shown = typing.text.as_str();
        while c.measure(shown, 22.0) > room - 32.0 {
            shown = &shown[1..];
        }
        c.text(shown, MARGIN + 14.0, 123.0, 22.0, p.text, Align::Left);
        // measure() leaves out a space at the end, so measure with something after it.
        let width = c.measure(&format!("{shown}."), 22.0) - c.measure(".", 22.0);
        c.rect(MARGIN + 16.0 + width, 111.0, 2.0, 24.0, p.accent);

        let column = room / KEY_COLS as f32;
        let mut key = |n: usize, columns: f32, label: &str, drawing: Option<&str>, able: bool| {
            let x = MARGIN + (n % KEY_COLS) as f32 * column + 2.0;
            let y = 156.0 + (n / KEY_COLS) as f32 * 52.0;
            let width = column * columns - 4.0;
            let selected = n == cursor;
            let fill = if selected { p.raised } else { p.panel };
            c.panel([x, y, width, 48.0], 8.0, fill, selected.then_some(p.accent));
            let color = if able { p.text } else { p.muted };
            let (cx, cy) = (x + width / 2.0, y + 24.0);
            match drawing {
                Some(drawing) => c.icon(drawing, color, cx, cy, 28.0, 3.0),
                None => c.text(label, cx, cy, if columns > 1.0 { 18.0 } else { 22.0 }, color, Align::Center),
            }
        };
        for (n, letter) in LAYERS[typing.layer].chars().enumerate() {
            key(n, 1.0, &letter.to_string(), None, true);
        }
        key(WIDE, 2.0, "", Some(if typing.layer == 1 { "shift-on" } else { "shift" }), true);
        key(WIDE + 2, 2.0, if typing.layer == 2 { "abc" } else { "#+=" }, None, true);
        key(WIDE + 4, 2.0, "", Some("space"), true);
        key(WIDE + 6, 2.0, "", Some("delete"), true);
        key(WIDE + 8, 2.0, "Join", None, typing.text.len() >= SHORTEST);
        if typing.text.len() < SHORTEST {
            let color = p.quiet;
            c.text("At least 8 characters", c.width - MARGIN, 450.0, 18.0, color, Align::Right);
        }
    }

    pub(crate) fn draw_send(&self, c: &mut Canvas) {
        let p = &self.palette;
        let middle = c.width / 2.0;
        let (address, code) = match &self.online.sending {
            _ if !self.settings.wifi => return self.draw_empty(c, "Wi-Fi is off", "Turn it on in Settings first"),
            Sending::Waiting => {
                return self.draw_empty(c, "Not on Wi-Fi yet", "Joining a saved network, or pick one in Settings");
            }
            Sending::Closed => {
                return self.draw_empty(c, "Too many wrong codes", "Go back and open Send Games again");
            }
            Sending::Ready { address, code } => (address, code),
        };
        c.text("In a browser on the same Wi-Fi, open", middle, 100.0, 18.0, p.quiet, Align::Center);
        c.text(address, middle, 136.0, 28.0, p.text, Align::Center);
        c.text("and type this code", middle, 184.0, 18.0, p.quiet, Align::Center);
        for (n, digit) in code.chars().enumerate() {
            let x = middle - 171.0 + n as f32 * 58.0;
            c.panel([x, 208.0, 52.0, 68.0], 10.0, p.panel, None);
            c.text(&digit.to_string(), x + 26.0, 242.0, 36.0, p.text, Align::Center);
        }
        let received = match self.online.received {
            0 => "Nothing sent yet".to_owned(),
            1 => "1 file is on the card".to_owned(),
            n => format!("{n} files are on the card"),
        };
        let Some((name, percent)) = &self.online.arriving else {
            return c.text(&received, middle, 340.0, 20.0, p.text, Align::Center);
        };
        let x = middle - c.measure(name, 20.0).min(360.0) / 2.0;
        c.text_in(name, x, 326.0, 20.0, p.text, 360.0, None);
        c.rect(middle - 180.0, 348.0, 360.0, 6.0, p.raised);
        if *percent > 0 {
            c.rect(middle - 180.0, 348.0, 3.6 * f32::from(*percent), 6.0, p.accent);
        }
        c.text(&received, middle, 380.0, 18.0, p.quiet, Align::Center);
    }

    pub(crate) fn draw_update(&self, c: &mut Canvas) {
        let p = &self.palette;
        let middle = c.width / 2.0;
        let (doing, percent, help) = match &self.online.update {
            _ if !self.settings.wifi => return self.draw_empty(c, "Wi-Fi is off", "Turn it on in Settings first"),
            Update::Waiting => {
                return self.draw_empty(c, "Not on Wi-Fi yet", "Joining a saved network, or pick one in Settings");
            }
            Update::Checking => return self.draw_empty(c, "Looking for a new version…", ""),
            Update::Newest => return self.draw_empty(c, "This is the newest version", "Nothing to do"),
            Update::Failed(title, help) => return self.draw_empty(c, title, help),
            Update::Ready => return self.draw_empty(c, "Starting the new version…", ""),
            Update::Found { version, notes, megabytes } => return self.draw_found(c, version, notes, *megabytes),
            Update::Downloading(percent) => ("Downloading", *percent, "Going back stops it. It carries on next time"),
            Update::Installing(percent) => ("Putting it on the card", *percent, "Please leave it on"),
        };
        c.text(doing, middle, 200.0, 22.0, p.text, Align::Center);
        c.rect(middle - 180.0, 232.0, 360.0, 6.0, p.raised);
        if percent > 0 {
            c.rect(middle - 180.0, 232.0, 3.6 * f32::from(percent.min(100)), 6.0, p.accent);
        }
        c.text(&format!("{percent}%"), middle, 262.0, 18.0, p.text, Align::Center);
        c.text(help, middle, 300.0, 18.0, p.quiet, Align::Center);
    }

    fn draw_found(&self, c: &mut Canvas, version: &str, notes: &str, megabytes: u64) {
        let p = &self.palette;
        let room = c.width - MARGIN * 2.0;
        c.text_in(&format!("Yinz {version}"), MARGIN, 96.0, 28.0, p.text, room - 120.0, None);
        c.text(&format!("{megabytes} MB"), c.width - MARGIN, 96.0, 18.0, p.quiet, Align::Right);
        c.text("Games and saves stay as they are", MARGIN, 130.0, 18.0, p.quiet, Align::Left);
        let mut y = 176.0;
        for line in notes.lines() {
            // Releases are written in Markdown.
            let line = line.trim_start_matches(['#', '*', '-', ' ']).replace(['*', '`'], "");
            let mut words = line.split_whitespace().peekable();
            while words.peek().is_some() {
                if y > BOTTOM - 16.0 {
                    return;
                }
                let mut shown = words.next().unwrap_or_default().to_owned();
                while let Some(word) = words.peek()
                    && c.measure(&format!("{shown} {word}"), 18.0) <= room
                {
                    shown = format!("{shown} {word}");
                    words.next();
                }
                c.text_in(&shown, MARGIN, y, 18.0, p.text, room, None);
                y += 27.0;
            }
        }
    }
}
