//! Ramp's screens. `App` holds what is open and selected. The caller sends it
//! button presses, carries out the `Action` it returns, and asks it to draw.

mod bluetooth;
mod canvas;
mod library;
mod online;
mod store;
mod theme;

use std::path::{Path, PathBuf};

pub use bluetooth::{Device, DeviceKind, Link, Radio};
pub use canvas::{Align, Canvas};
pub use library::{CONSOLES, Console, Game};
pub use online::{Network, Online, Sending, Standing, Update, Watching};
pub use resvg::tiny_skia::{Color, Pixmap};
use serde::{Deserialize, Serialize};
pub use store::{Level, Settings, TIME_ZONES};
pub use theme::THEMES;

use library::App as CardApp;
use online::Typing;
use theme::Palette;

const TOP: f32 = 60.0;
const BOTTOM: f32 = 420.0;
const MARGIN: f32 = 20.0;
const LIST_TOP: f32 = 66.0;
const ROW: f32 = 37.0;
const LIST_ROWS: usize = 9;
const APP_ROW: f32 = 63.0;
const APP_ROWS: usize = 5;
const GRID_COLS: usize = 4;
const GRID_ROWS: usize = 2;
const ART: f32 = 280.0;
const MAX_RECENTS: usize = 50;
/// How long a volume or brightness bar stays.
const LEVEL_MS: u64 = 1500;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    X,
}

/// Something only the device can do.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Play(Game),
    /// Run launch.sh in this folder.
    RunApp(PathBuf),
    /// Settings changed: apply them all.
    Apply(Settings),
    /// Join a network, with a password if it is new and needs one.
    Join {
        ssid: Vec<u8>,
        password: Option<String>,
    },
    Forget(Vec<u8>),
    /// For a Bluetooth device with this address. Connecting pairs it if needed.
    Connect(String),
    Disconnect(String),
    Unpair(String),
    /// Get the new version, or look for one again.
    Update,
    PowerOff,
}

/// What the top bar shows.
#[derive(Clone, Default, PartialEq)]
pub struct Status {
    pub hour: u8,
    pub minute: u8,
    /// Percent, if known.
    pub battery: Option<u8>,
    pub charging: bool,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
enum Screen {
    Home,
    Recents,
    /// The same games as Recents, one at a time, each with where it was left.
    Switcher,
    Favorites,
    Systems,
    /// Index into `App::systems`.
    Games(usize),
    Apps,
    Send,
    Settings,
    Wifi,
    Bluetooth,
    Keyboard,
    Update,
    About,
}

const HOME: [(&str, &str, Screen); 5] = [
    ("Recents", "home-recent", Screen::Recents),
    ("Favorites", "home-favorite", Screen::Favorites),
    ("Games", "home-game", Screen::Systems),
    ("Apps", "home-app", Screen::Apps),
    ("Settings", "home-setting", Screen::Settings),
];

const SETTINGS: [&str; 9] = [
    "Volume",
    "Brightness",
    "Theme",
    "Wi-Fi",
    "Bluetooth",
    "Time Zone",
    "Check for Updates",
    "About This Device",
    "Power Off",
];

#[derive(Deserialize, Serialize)]
struct View {
    screen: Screen,
    cursor: usize,
    /// First row on the screen.
    top: usize,
}

pub struct App {
    card: PathBuf,
    settings: Settings,
    palette: Palette,
    recents: Vec<Game>,
    favorites: Vec<Game>,
    systems: Vec<(&'static Console, Vec<Game>)>,
    /// The consoles this handheld can play.
    consoles: Vec<&'static Console>,
    apps: Vec<CardApp>,
    about: Vec<(String, String)>,
    /// Open screens, the visible one last. Never empty.
    views: Vec<View>,
    /// When the selection last moved, in the caller's milliseconds.
    moved_at: u64,
    /// The bar on top of everything, and when it was last changed.
    level: Option<(Level, u64)>,
    online: Online,
    typing: Typing,
    /// The rows of the Settings screen.
    rows: Vec<&'static str>,
}

impl App {
    /// `card` is the SD card's folder. `about` is what About This Device lists.
    pub fn new(card: &Path, about: Vec<(String, String)>) -> Self {
        let settings: Settings = Settings::load(card);
        let games = |name: &str| -> Vec<Game> {
            let files: Vec<String> = store::load(&card.join("Saves/Yinz").join(name));
            files.iter().filter_map(|f| Game::from_file(f)).collect()
        };
        let consoles: Vec<_> = CONSOLES.iter().collect();
        Self {
            palette: theme::palette(&settings.theme),
            recents: games("recents.json"),
            favorites: games("favorites.json"),
            systems: library::games(&card.join("Roms"), &consoles),
            consoles,
            apps: library::apps(&card.join("Apps")),
            views: vec![View { screen: Screen::Home, cursor: 0, top: 0 }],
            card: card.to_owned(),
            moved_at: 0,
            level: None,
            online: Online::default(),
            typing: Typing::default(),
            rows: SETTINGS.into(),
            settings,
            about,
        }
    }

    /// For a handheld that can't play them all.
    pub fn only_consoles(&mut self, consoles: Vec<&'static Console>) {
        self.systems.retain(|(console, _)| consoles.contains(console));
        self.consoles = consoles;
    }

    /// For a handheld without Wi-Fi: leave out what needs it.
    pub fn hide_wifi(&mut self) {
        self.rows.retain(|r| !matches!(*r, "Wi-Fi" | "Check for Updates"));
        self.apps.retain(|a| !a.folder.as_os_str().is_empty());
    }

    /// For a handheld without Bluetooth.
    pub fn hide_bluetooth(&mut self) {
        self.rows.retain(|r| *r != "Bluetooth");
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Which screens are open, for `restore` after a game.
    pub fn place(&self) -> String {
        serde_json::to_string(&self.views).expect("plain data")
    }

    /// Go back to a place. Anything that no longer fits is ignored.
    pub fn restore(&mut self, place: &str) {
        let Ok(views) = serde_json::from_str::<Vec<View>>(place) else { return };
        let fits = |v: &View| match v.screen {
            Screen::Games(n) => n < self.systems.len(),
            // They need more than their place.
            Screen::Keyboard | Screen::Send | Screen::Update => false,
            _ => true,
        };
        if !views.is_empty() && views.iter().all(fits) {
            self.views = views;
            self.keep_in_view();
        }
    }

    /// Open the game switcher, on the game played last. B goes to Home.
    pub fn open_switcher(&mut self) {
        self.views = [Screen::Home, Screen::Switcher].map(|screen| View { screen, cursor: 0, top: 0 }).into();
    }

    /// The volume keys: one step, shown for a moment on any screen.
    pub fn step_level(&mut self, level: Level, up: bool, ms: u64) {
        self.level = Some((level, ms));
        let before = self.settings.clone();
        self.settings.step(level, up);
        if self.settings != before {
            self.settings.save(&self.card);
        }
    }

    fn view(&self) -> &View {
        self.views.last().expect("a screen is always open")
    }

    /// The games a screen lists.
    fn games(&self, screen: Screen) -> &[Game] {
        match screen {
            Screen::Recents | Screen::Switcher => &self.recents,
            Screen::Favorites => &self.favorites,
            Screen::Games(n) => &self.systems[n].1,
            _ => &[],
        }
    }

    fn count(&self, screen: Screen) -> usize {
        match screen {
            Screen::Home => HOME.len(),
            Screen::Recents | Screen::Switcher | Screen::Favorites | Screen::Games(_) => self.games(screen).len(),
            Screen::Systems => self.systems.len(),
            Screen::Apps => self.apps.len(),
            Screen::Settings => self.rows.len(),
            Screen::About => self.about.len(),
            Screen::Wifi if self.settings.wifi => 1 + self.online.networks.len(),
            Screen::Wifi => 1,
            Screen::Bluetooth if self.settings.bluetooth => 1 + self.online.devices.len(),
            Screen::Bluetooth => 1,
            Screen::Keyboard => online::KEYS,
            Screen::Send | Screen::Update => 0,
        }
    }

    fn title(&self, screen: Screen) -> &'static str {
        match screen {
            Screen::Home => "Yinz",
            Screen::Recents => "Recents",
            Screen::Switcher => "Switch Game",
            Screen::Favorites => "Favorites",
            Screen::Systems => "Games",
            Screen::Games(n) => self.systems[n].0.name,
            Screen::Apps => "Apps",
            Screen::Settings => "Settings",
            Screen::Wifi | Screen::Keyboard => "Wi-Fi",
            Screen::Bluetooth => "Bluetooth",
            Screen::Send => "Send Games",
            Screen::Update => "Updates",
            Screen::About => "About This Device",
        }
    }

    /// Handle a button. `ms` is any clock that only goes forward.
    pub fn press(&mut self, button: Button, ms: u64) -> Option<Action> {
        self.moved_at = ms;
        let View { screen, cursor, .. } = *self.view();
        match button {
            Button::A => return self.open(screen, cursor),
            // Too late to stop.
            Button::B
                if screen == Screen::Update && matches!(self.online.update, Update::Installing(_) | Update::Ready) => {}
            Button::B => {
                if self.views.len() > 1 {
                    self.views.pop();
                }
                if screen == Screen::Send {
                    self.systems = library::games(&self.card.join("Roms"), &self.consoles);
                }
            }
            Button::X if screen == Screen::Wifi => return self.forget_network(),
            Button::X if screen == Screen::Bluetooth => return self.unpair_device(),
            Button::X if screen == Screen::Keyboard => self.delete_key(),
            Button::X => {
                if let Some(game) = self.games(screen).get(cursor).cloned() {
                    self.toggle_favorite(game);
                }
            }
            Button::Left | Button::Right if screen == Screen::Settings => {
                return self.adjust(cursor, button == Button::Right);
            }
            _ => self.step(button),
        }
        self.keep_in_view();
        None
    }

    fn open(&mut self, screen: Screen, cursor: usize) -> Option<Action> {
        let next = match screen {
            Screen::Home => HOME[cursor].2,
            Screen::Systems if cursor < self.systems.len() => Screen::Games(cursor),
            Screen::Recents | Screen::Switcher | Screen::Favorites | Screen::Games(_) => {
                let game = self.games(screen).get(cursor)?.clone();
                self.recents.retain(|g| g.file != game.file);
                self.recents.insert(0, game.clone());
                self.recents.truncate(MAX_RECENTS);
                self.save_games("recents.json", &self.recents);
                if matches!(screen, Screen::Recents | Screen::Switcher) {
                    // The game moved to the top; follow it.
                    let view = self.views.last_mut().expect("a screen is always open");
                    (view.cursor, view.top) = (0, 0);
                }
                return Some(Action::Play(game));
            }
            Screen::Apps if self.apps.get(cursor)?.folder.as_os_str().is_empty() => {
                self.online = Online::default();
                Screen::Send
            }
            Screen::Apps => return self.apps.get(cursor).map(|a| Action::RunApp(a.folder.clone())),
            Screen::Settings => match self.rows[cursor] {
                "Theme" | "Time Zone" => return self.adjust(cursor, true),
                "Wi-Fi" => Screen::Wifi,
                "Bluetooth" => Screen::Bluetooth,
                "Check for Updates" => {
                    self.online = Online::default();
                    Screen::Update
                }
                "About This Device" => Screen::About,
                "Power Off" => return Some(Action::PowerOff),
                _ => return None,
            },
            Screen::Wifi => return self.open_network(),
            Screen::Bluetooth => return self.open_device(),
            Screen::Keyboard => return self.type_key(cursor),
            Screen::Update => {
                let asks = matches!(self.online.update, Update::Found { .. } | Update::Failed(..));
                return (asks && self.settings.wifi).then_some(Action::Update);
            }
            _ => return None,
        };
        self.views.push(View { screen: next, cursor: 0, top: 0 });
        None
    }

    fn adjust(&mut self, row: usize, up: bool) -> Option<Action> {
        let before = self.settings.clone();
        match self.rows[row] {
            "Volume" => self.settings.step(Level::Volume, up),
            "Brightness" => self.settings.step(Level::Brightness, up),
            "Theme" => {
                let now = THEMES.iter().position(|t| *t == before.theme).unwrap_or(0);
                let by = if up { 1 } else { THEMES.len() - 1 };
                self.settings.theme = THEMES[(now + by) % THEMES.len()].to_owned();
                self.palette = theme::palette(&self.settings.theme);
            }
            "Time Zone" => {
                let now = TIME_ZONES.iter().position(|(name, _)| *name == before.time_zone).unwrap_or(0);
                let by = if up { 1 } else { TIME_ZONES.len() - 1 };
                self.settings.time_zone = TIME_ZONES[(now + by) % TIME_ZONES.len()].0.to_owned();
            }
            _ => {}
        }
        if self.settings == before {
            return None;
        }
        self.settings.save(&self.card);
        Some(Action::Apply(self.settings.clone()))
    }

    fn toggle_favorite(&mut self, game: Game) {
        if self.is_favorite(&game) {
            self.favorites.retain(|g| g.file != game.file);
        } else {
            self.favorites.push(game);
            self.favorites.sort_by_cached_key(|g| g.name.to_lowercase());
        }
        self.save_games("favorites.json", &self.favorites);
    }

    fn is_favorite(&self, game: &Game) -> bool {
        self.favorites.iter().any(|g| g.file == game.file)
    }

    fn save_games(&self, name: &str, games: &[Game]) {
        self.save(name, &games.iter().map(|g| &g.file).collect::<Vec<_>>());
    }

    fn save<T: serde::Serialize>(&self, name: &str, value: &T) {
        // A full or locked card must not stop anyone playing.
        if let Err(error) = store::save(&self.card.join("Saves/Yinz").join(name), value) {
            eprintln!("Can't save {name}: {error}");
        }
    }

    /// Move the selection with the direction buttons.
    fn step(&mut self, button: Button) {
        let View { screen, cursor, .. } = *self.view();
        let count = self.count(screen);
        if count == 0 {
            return;
        }
        let last = count - 1;
        let to = match (screen, button) {
            (Screen::Keyboard, _) => Self::step_key(cursor, button),
            (Screen::Switcher, Button::Left) => (cursor + last) % count,
            (Screen::Switcher, Button::Right) => (cursor + 1) % count,
            (Screen::Switcher, _) => cursor,
            (Screen::Home, Button::Left) | (_, Button::Up) if screen != Screen::Systems && cursor == 0 => {
                if screen == Screen::Home && button == Button::Up { 0 } else { last }
            }
            (Screen::Home, Button::Left) => cursor - 1,
            (Screen::Home, Button::Right) => (cursor + 1) % count,
            (Screen::Home, _) => cursor,
            (Screen::Systems, Button::Left) => cursor.saturating_sub(1),
            (Screen::Systems, Button::Right) => (cursor + 1).min(last),
            (Screen::Systems, Button::Up) => cursor.checked_sub(GRID_COLS).unwrap_or(cursor),
            // Into a short last row, land on its last item.
            (Screen::Systems, _) if cursor / GRID_COLS < last / GRID_COLS => (cursor + GRID_COLS).min(last),
            (Screen::Systems, _) => cursor,
            (_, Button::Up) => cursor - 1,
            (_, Button::Down) => (cursor + 1) % count,
            (_, Button::Left) => cursor.saturating_sub(self.rows(screen)),
            (_, _) => (cursor + self.rows(screen)).min(last),
        };
        self.views.last_mut().expect("a screen is always open").cursor = to;
    }

    fn rows(&self, screen: Screen) -> usize {
        if screen == Screen::Apps { APP_ROWS } else { LIST_ROWS }
    }

    fn keep_in_view(&mut self) {
        let screen = self.view().screen;
        let count = self.count(screen);
        let rows = self.rows(screen);
        let view = self.views.last_mut().expect("a screen is always open");
        view.cursor = view.cursor.min(count.saturating_sub(1));
        let (row, rows) = match screen {
            Screen::Systems => (view.cursor / GRID_COLS, GRID_ROWS),
            _ => (view.cursor, rows),
        };
        view.top = view.top.clamp((row + 1).saturating_sub(rows), row);
    }

    pub fn draw(&self, c: &mut Canvas, status: &Status, ms: u64) {
        let p = &self.palette;
        let view = self.view();
        let screen = view.screen;
        c.clear(p.bg);
        match screen {
            Screen::Home => self.draw_home(c),
            Screen::Switcher => self.draw_switcher(c, ms),
            Screen::Systems => self.draw_systems(c),
            Screen::Apps => self.draw_apps(c, ms),
            Screen::Send => self.draw_send(c),
            Screen::Wifi => self.draw_wifi(c, ms),
            Screen::Bluetooth => self.draw_bluetooth(c, ms),
            Screen::Keyboard => self.draw_keyboard(c),
            Screen::Update => self.draw_update(c),
            Screen::Settings | Screen::About => self.draw_settings(c),
            _ => self.draw_games(c, ms),
        }

        c.rect(0.0, TOP - 1.0, c.width, 1.0, p.line);
        c.rect(0.0, BOTTOM, c.width, 1.0, p.line);
        c.text(self.title(screen), c.width / 2.0, 30.0, 20.0, p.text, Align::Center);
        let (hour, half) = (status.hour % 12, if status.hour < 12 { "AM" } else { "PM" });
        let time = format!("{}:{:02} {half}", if hour == 0 { 12 } else { hour }, status.minute);
        c.text(&time, MARGIN, 30.0, 18.0, p.quiet, Align::Left);
        if let Some(level) = status.battery {
            c.text(&level.to_string(), c.width - MARGIN, 30.0, 18.0, p.quiet, Align::Right);
            self.draw_battery(c, level, status.charging);
        }

        let mut x = MARGIN;
        for (button, word) in self.hints() {
            c.panel([x, 438.0, 24.0, 24.0], 12.0, p.raised, None);
            c.text(button, x + 12.0, 450.0, 13.0, p.text, Align::Center);
            c.text(word, x + 30.0, 450.0, 18.0, p.quiet, Align::Left);
            x += 30.0 + c.measure(word, 18.0) + 16.0;
        }
        let count = self.count(screen);
        if count > 0
            && !matches!(screen, Screen::Home | Screen::About | Screen::Wifi | Screen::Bluetooth | Screen::Keyboard)
        {
            let total = format!("/{count}");
            let right = c.width - MARGIN;
            c.text(&total, right, 450.0, 18.0, p.muted, Align::Right);
            let at = right - c.measure(&total, 18.0);
            c.text(&(view.cursor + 1).to_string(), at, 450.0, 18.0, p.text, Align::Right);
        }
        if let Some((level, at)) = self.level
            && ms.saturating_sub(at) < LEVEL_MS
        {
            // Drawn again until it is time for it to go.
            c.moving = true;
            self.draw_level(c, level);
        }
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        let View { screen, cursor, .. } = *self.view();
        if matches!(screen, Screen::Wifi | Screen::Keyboard | Screen::Send | Screen::Update) {
            return self.online_hints();
        }
        if screen == Screen::Bluetooth {
            return self.bluetooth_hints();
        }
        let a = match screen {
            Screen::Home => "Open",
            _ if self.count(screen) == 0 => "",
            Screen::Systems | Screen::Apps => "Open",
            Screen::Recents | Screen::Switcher | Screen::Favorites | Screen::Games(_) => "Play",
            Screen::Settings => match self.rows[cursor] {
                "Theme" | "Time Zone" => "Change",
                "Wi-Fi" | "Bluetooth" | "Check for Updates" | "About This Device" => "Open",
                "Power Off" => "Turn Off",
                _ => "",
            },
            _ => "",
        };
        let mut hints = Vec::new();
        if !a.is_empty() {
            hints.push(("A", a));
        }
        if screen != Screen::Home {
            hints.push(("B", if screen == Screen::Switcher { "Home" } else { "Back" }));
        }
        if let Some(game) = self.games(screen).get(cursor) {
            hints.push(("X", if self.is_favorite(game) { "Unfavorite" } else { "Favorite" }));
        }
        hints
    }

    fn draw_battery(&self, c: &mut Canvas, level: u8, charging: bool) {
        let p = &self.palette;
        let color = if charging {
            p.good
        } else if level <= 20 {
            p.bad
        } else {
            p.quiet
        };
        let x = c.width - MARGIN - c.measure("100", 18.0) - 42.0;
        c.panel([x, 22.0, 26.0, 16.0], 4.5, color, None);
        c.panel([x + 2.0, 24.0, 22.0, 12.0], 3.0, p.bg, None);
        c.rect(x + 28.0, 27.0, 2.5, 6.0, color);
        let fill = 20.0 * f32::from(level.min(100)) / 100.0;
        if fill >= 1.0 {
            c.rect(x + 3.0, 25.0, fill, 10.0, color);
        }
        if charging {
            c.icon("bolt", p.text, x + 13.0, 30.0, 24.0, 0.0);
        }
    }

    fn draw_home(&self, c: &mut Canvas) {
        let p = &self.palette;
        let column = c.width / HOME.len() as f32;
        for (n, (name, drawing, _)) in HOME.iter().enumerate() {
            let x = column * (n as f32 + 0.5);
            let selected = n == self.view().cursor;
            if selected {
                c.panel([x - 55.0, 168.0, 110.0, 110.0], 22.0, p.panel, None);
            }
            c.icon(drawing, if selected { p.accent } else { p.quiet }, x, 223.0, 74.0, 2.2);
            c.text(name, x, 298.0, 20.0, if selected { p.text } else { p.quiet }, Align::Center);
        }
    }

    fn draw_systems(&self, c: &mut Canvas) {
        let p = &self.palette;
        if self.systems.is_empty() {
            return self.draw_empty(c, "No games yet", "Put them in the Roms folder on the card");
        }
        let view = self.view();
        let column = (c.width - 20.0) / GRID_COLS as f32;
        let first = view.top * GRID_COLS;
        for (n, (console, _)) in self.systems.iter().enumerate().skip(first).take(GRID_COLS * GRID_ROWS) {
            let at = n - first;
            let x = 10.0 + column * ((at % GRID_COLS) as f32 + 0.5);
            let y = 68.0 + (at / GRID_COLS) as f32 * 176.0;
            let selected = n == view.cursor;
            if selected {
                c.panel([x - 74.0, y, 148.0, 168.0], 14.0, p.panel, Some(p.accent));
            }
            c.icon(console.drawing(), if selected { p.accent } else { p.quiet }, x, y + 72.0, 84.0, 2.0);
            c.text(console.name, x, y + 142.0, 17.0, if selected { p.text } else { p.quiet }, Align::Center);
        }
    }

    fn draw_games(&self, c: &mut Canvas, ms: u64) {
        let p = &self.palette;
        let view = self.view();
        let games = self.games(view.screen);
        if games.is_empty() {
            let (title, help) = if view.screen == Screen::Recents {
                ("Nothing played yet", "Games you play show up here")
            } else {
                ("No favorites yet", "Press X on a game to add it")
            };
            return self.draw_empty(c, title, help);
        }
        let list = c.width - ART - 10.0;
        for (n, game) in games.iter().enumerate().skip(view.top).take(LIST_ROWS) {
            let y = LIST_TOP + (n - view.top) as f32 * ROW;
            let selected = n == view.cursor;
            if selected {
                self.draw_selection(c, y, list, ROW);
            }
            let mut room = list - MARGIN * 2.0;
            if view.screen != Screen::Favorites && self.is_favorite(game) {
                room -= 22.0;
                c.icon("star", if selected { p.accent } else { p.muted }, list - 20.0, y + ROW / 2.0, 20.0, 2.6);
            }
            let color = if selected { p.text } else { p.quiet };
            let slide = selected.then(|| ms.saturating_sub(self.moved_at));
            c.text_in(&game.name, MARGIN, y + ROW / 2.0, 22.0, color, room, slide);
        }
        if let Some(art) = games[view.cursor].art(&self.card.join("Roms")) {
            c.art(&art, [list, (TOP + BOTTOM - ART) / 2.0, ART, ART]);
        }
    }

    fn draw_switcher(&self, c: &mut Canvas, ms: u64) {
        let p = &self.palette;
        let Some(game) = self.recents.get(self.view().cursor) else {
            return self.draw_empty(c, "Nothing played yet", "Games you play show up here");
        };
        let middle = c.width / 2.0;
        let area = [middle - 200.0, 74.0, 400.0, 270.0];
        let left_off = game.state(&self.card, "auto.png");
        let shown = left_off.is_file() && c.art(&left_off, area);
        if !shown && !game.art(&self.card.join("Roms")).is_some_and(|art| c.art(&art, area)) {
            c.icon(game.console.drawing(), p.quiet, middle, 209.0, 150.0, 1.6);
        }
        if self.recents.len() > 1 {
            c.icon("left", p.quiet, 50.0, 209.0, 32.0, 4.0);
            c.icon("right", p.quiet, c.width - 50.0, 209.0, 32.0, 4.0);
        }
        let room = c.width - MARGIN * 2.0;
        let x = middle - c.measure(&game.name, 22.0).min(room) / 2.0;
        c.text_in(&game.name, x, 368.0, 22.0, p.text, room, Some(ms.saturating_sub(self.moved_at)));
        c.text(game.console.name, middle, 396.0, 17.0, p.quiet, Align::Center);
    }

    fn draw_level(&self, c: &mut Canvas, level: Level) {
        let p = &self.palette;
        let x = c.width / 2.0 - 160.0;
        let value = self.settings.level(level);
        c.panel([x, 340.0, 320.0, 64.0], 14.0, p.raised, None);
        c.text(level.name(), x + 20.0, 360.0, 18.0, p.text, Align::Left);
        c.text(&value.to_string(), x + 300.0, 360.0, 18.0, p.text, Align::Right);
        c.rect(x + 20.0, 382.0, 280.0, 6.0, p.bg);
        if value > 0 {
            c.rect(x + 20.0, 382.0, 280.0 * f32::from(value) / f32::from(level.max()), 6.0, p.accent);
        }
    }

    fn draw_apps(&self, c: &mut Canvas, ms: u64) {
        let p = &self.palette;
        let view = self.view();
        for (n, app) in self.apps.iter().enumerate().skip(view.top).take(APP_ROWS) {
            let y = LIST_TOP + (n - view.top) as f32 * APP_ROW;
            let selected = n == view.cursor;
            if selected {
                self.draw_selection(c, y, c.width, APP_ROW);
            }
            let room = c.width - 100.0 - MARGIN;
            let slide = selected.then(|| ms.saturating_sub(self.moved_at));
            let color = if selected { p.text } else { p.quiet };
            c.icon(app.drawing, p.accent, 50.0, y + APP_ROW / 2.0, 44.0, 2.4);
            let name_y = if app.description.is_empty() { APP_ROW / 2.0 } else { 20.0 };
            c.text_in(&app.name, 100.0, y + name_y, 22.0, color, room, slide);
            c.text_in(&app.description, 100.0, y + 45.0, 17.0, p.quiet, room, slide);
        }
    }

    fn draw_settings(&self, c: &mut Canvas) {
        let p = &self.palette;
        let view = self.view();
        let right = c.width - MARGIN;
        if view.screen == Screen::About {
            for (n, (name, value)) in self.about.iter().enumerate() {
                let y = LIST_TOP + (n as f32 + 0.5) * ROW;
                c.text(name, MARGIN, y, 22.0, p.quiet, Align::Left);
                c.text(value, right, y, 22.0, p.text, Align::Right);
            }
            return;
        }
        for (n, name) in self.rows.iter().enumerate() {
            let y = LIST_TOP + n as f32 * ROW;
            let middle = y + ROW / 2.0;
            let selected = n == view.cursor;
            if selected {
                self.draw_selection(c, y, c.width, ROW);
            }
            let color = if selected { p.text } else { p.quiet };
            c.text(name, MARGIN, middle, 22.0, color, Align::Left);
            let value = match *name {
                "Volume" => self.settings.volume.to_string(),
                "Brightness" => self.settings.brightness.to_string(),
                "Theme" => self.settings.theme.clone(),
                "Time Zone" => self.settings.time_zone.clone(),
                "Wi-Fi" | "Bluetooth" => {
                    let on = if *name == "Wi-Fi" { self.settings.wifi } else { self.settings.bluetooth };
                    c.text(if on { "On" } else { "Off" }, right - 25.0, middle, 22.0, color, Align::Right);
                    continue;
                }
                _ => continue,
            };
            if selected {
                let width = c.measure(&value, 22.0);
                c.icon("right", p.quiet, right - 8.0, middle, 18.0, 4.5);
                c.icon("left", p.quiet, right - width - 42.0, middle, 18.0, 4.5);
            }
            c.text(&value, right - 25.0, middle, 22.0, color, Align::Right);
        }
    }

    fn draw_selection(&self, c: &mut Canvas, y: f32, width: f32, height: f32) {
        c.rect(0.0, y, width, height, self.palette.panel);
        c.rect(0.0, y, 4.0, height, self.palette.accent);
    }

    fn draw_empty(&self, c: &mut Canvas, title: &str, help: &str) {
        c.text(title, c.width / 2.0, 226.0, 22.0, self.palette.text, Align::Center);
        c.text(help, c.width / 2.0, 258.0, 18.0, self.palette.quiet, Align::Center);
    }

    /// Shown while the device turns off.
    pub fn draw_goodbye(&self, c: &mut Canvas) {
        c.clear(self.palette.bg);
        c.bridge(self.palette.gold, c.width / 2.0, 240.0, 320.0);
    }
}

#[cfg(test)]
mod tests;
