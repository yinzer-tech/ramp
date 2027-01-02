//! The menu on the handheld's own screen.

use std::error::Error;
use std::path::Path;
use std::{env, fs, mem, ptr};

use device::keys::{Key, Press};
use device::{Miyoo, Screen, btkeeper};
use ui::{Action, App, Button, Canvas, Level, Settings, Status, Update, Watching};

use crate::game;
use crate::handheld::{Event, Handheld};
use crate::network::{self, Network};
use crate::power;
use crate::supervisor::{Next, PLACE, version};

/// How often the clock and battery are looked at.
const STATUS_MS: u64 = 2000;
/// How often Wi-Fi is asked how it is doing, while a screen shows it.
const ONLINE_MS: u64 = 1000;
/// Between looks at the lid and headphones.
const IDLE_MS: u64 = 500;
/// A new version that has run for this long works.
const WORKS_MS: u64 = 60_000;
/// Between frames while something slides, and between looks at a held button.
const FRAME_MS: u64 = 16;

/// `switcher` opens the game switcher, otherwise it opens where it was.
pub fn run(card: &Path, switcher: bool) -> Result<(), Box<dyn Error>> {
    let mut screen = Screen::open()?;
    let (width, height) = screen.size();
    let mut canvas = Canvas::new(width, height);
    let mut app = App::new(card, about(card));
    app.only_consoles(game::consoles(card));
    if !Miyoo::has_wifi() {
        app.hide_wifi();
    }
    if !Miyoo::has_bluetooth() {
        app.hide_bluetooth();
    }
    if switcher {
        app.open_switcher();
    } else if let Ok(place) = fs::read_to_string(PLACE) {
        app.restore(&place);
    }
    apply(app.settings());

    let mut status = status();
    let mut status_at = 0;
    app.draw(&mut canvas, &status, 0);
    screen.show(canvas.pixmap.data())?;

    // After the first picture, because the gamepad may take a moment to appear.
    let mut handheld = Handheld::open(false)?;
    let mut network = Network::new(card);
    let (mut wifi, mut bluetooth) = (app.settings().wifi, app.settings().bluetooth);
    let mut online_at = 0;
    let mut watched = Watching::Nothing;
    let mut works = false;
    // Asked to sleep while a file was arriving.
    let mut sleep_later = false;
    loop {
        let events = handheld.wait(if canvas.moving || handheld.holding() { FRAME_MS } else { IDLE_MS })?;
        let ms = handheld.ms();
        let mut changed = canvas.moving || !events.is_empty();
        for event in events {
            let action = match event {
                Event::Press(Press::Key(key)) => button(key).and_then(|b| app.press(b, ms)),
                Event::Press(Press::Volume(up)) => {
                    let before = app.settings().volume;
                    app.step_level(Level::Volume, up, ms);
                    Miyoo::change_volume(before, app.settings().volume);
                    None
                }
                Event::Press(Press::Brightness(up)) => {
                    app.step_level(Level::Brightness, up, ms);
                    Miyoo::set_brightness(app.settings().brightness);
                    None
                }
                Event::Press(Press::Sleep) => {
                    sleep_later = true;
                    None
                }
                Event::Press(Press::PowerOff) => Some(Action::PowerOff),
                Event::Press(Press::MenuTap | Press::MenuHold) => None,
                Event::Headphones | Event::Bluetooth(_) => {
                    Miyoo::set_volume(app.settings().volume);
                    None
                }
            };
            // It can be seen and used, or nobody would have chosen that.
            if !works && action.is_some() {
                works = true;
                update::confirm(card);
            }
            match action {
                None => {}
                Some(Action::Apply(settings)) => {
                    apply(&settings);
                    if settings.wifi != wifi {
                        wifi = settings.wifi;
                        network::switch(card, wifi);
                    }
                    if settings.bluetooth != bluetooth {
                        bluetooth = settings.bluetooth;
                        network::switch_bluetooth(card, bluetooth);
                    }
                }
                Some(Action::Connect(address)) => btkeeper::connect(&address),
                Some(Action::Disconnect(address)) => btkeeper::disconnect(&address),
                Some(Action::Unpair(address)) => btkeeper::forget(&address),
                Some(Action::Join { ssid, password }) => network.join(ssid, password),
                Some(Action::Forget(ssid)) => network.forget(&ssid),
                Some(Action::Update) => network.update(),
                Some(Action::Play(game)) => return leave(&app, &Next::Play(game.file)),
                Some(Action::RunApp(folder)) => return leave(&app, &Next::App(folder)),
                Some(Action::PowerOff) => {
                    app.draw_goodbye(&mut canvas);
                    screen.show(canvas.pixmap.data())?;
                    power::off();
                }
            }
        }
        if sleep_later && !network.busy() {
            sleep_later = false;
            if !power::sleep(card, app.settings()) {
                power::off();
            }
            handheld.woke();
            changed = true;
        }
        if !works && ms >= WORKS_MS {
            works = true;
            update::confirm(card);
        }
        let watching = app.watching();
        if watching != watched || watching != Watching::Nothing && ms >= online_at + ONLINE_MS {
            (watched, online_at) = (watching, ms);
            let online = network.look(watching, ms);
            if online.update == Update::Ready {
                return leave(&app, &Next::Restart);
            }
            changed |= app.set_online(online);
        }
        if ms >= status_at + STATUS_MS {
            status_at = ms;
            let new = self::status();
            changed |= new != status;
            status = new;
        }
        if changed {
            app.draw(&mut canvas, &status, ms);
            screen.show(canvas.pixmap.data())?;
        }
    }
}

/// The picture for switching off from a game. Keep what it returns: the picture
/// goes when that does.
pub fn goodbye(card: &Path) -> std::io::Result<Screen> {
    let mut screen = Screen::open()?;
    let (width, height) = screen.size();
    let mut canvas = Canvas::new(width, height);
    App::new(card, Vec::new()).draw_goodbye(&mut canvas);
    screen.show(canvas.pixmap.data())?;
    Ok(screen)
}

fn button(key: Key) -> Option<Button> {
    Some(match key {
        Key::Up => Button::Up,
        Key::Down => Button::Down,
        Key::Left => Button::Left,
        Key::Right => Button::Right,
        Key::A => Button::A,
        Key::B => Button::B,
        Key::X => Button::X,
        Key::Menu | Key::VolumeUp | Key::VolumeDown | Key::Power => return None,
    })
}

fn leave(app: &App, next: &Next) -> Result<(), Box<dyn Error>> {
    fs::write(PLACE, app.place())?;
    next.leave()?;
    Ok(())
}

fn apply(settings: &Settings) {
    // SAFETY: only this thread reads the clock through the C library, and all
    // other reading of variables goes through Rust's, which waits its turn.
    unsafe { env::set_var("TZ", settings.tz()) };
    Miyoo::set_brightness(settings.brightness);
    Miyoo::set_volume(settings.volume);
}

fn about(card: &Path) -> Vec<(String, String)> {
    let row = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    vec![
        row("Device", Miyoo::name().unwrap_or_default()),
        row("Yinz version", &version(card)),
        row("Miyoo firmware", &Miyoo::firmware()),
    ]
}

fn status() -> Status {
    // SAFETY: both calls only fill in the values they are given.
    let time = unsafe {
        let mut time: libc::tm = mem::zeroed();
        let seconds = libc::time(ptr::null_mut());
        libc::localtime_r(&seconds, &mut time);
        time
    };
    let (battery, charging) = Miyoo::battery();
    Status { hour: time.tm_hour as u8, minute: time.tm_min as u8, battery, charging }
}
