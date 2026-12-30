//! The menu on the handheld's own screen.

use std::error::Error;
use std::path::Path;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};
use std::{fs, mem, ptr};

use device::keys::{Key, Repeat};
use device::{Flip, Input, Screen};
use ui::{Action, App, Button, Canvas, Settings, Status};

use crate::supervisor::{Next, PLACE};

/// How often the clock and battery are looked at.
const STATUS_MS: u64 = 2000;
/// Between frames while something slides, and between looks at a held button.
const FRAME_MS: u64 = 16;

pub fn run(card: &Path) -> Result<(), Box<dyn Error>> {
    let mut screen = Screen::open(Path::new(Flip::SCREEN))?;
    let (width, height) = screen.size();
    let mut canvas = Canvas::new(width, height);
    let mut app = App::new(card, about());
    if let Ok(place) = fs::read_to_string(PLACE) {
        app.restore(&place);
    }
    apply(app.settings());

    let start = Instant::now();
    let now = || start.elapsed().as_millis() as u64;
    let mut status = status();
    let mut status_at = 0;
    app.draw(&mut canvas, &status, 0);
    screen.show(canvas.pixmap.data())?;

    // After the first picture, because the gamepad may take a moment to appear.
    let mut input = Input::open(Flip::PAD)?;
    let mut repeat = Repeat::default();
    loop {
        let quick = canvas.moving || repeat.holding();
        let keys = input.wait(if quick { FRAME_MS } else { STATUS_MS })?;
        let ms = now();
        let mut pressed = Vec::new();
        for (key, down) in keys {
            repeat.key(key, down, ms);
            if down {
                pressed.push(key);
            }
        }
        pressed.extend(repeat.due(ms));

        let mut changed = canvas.moving || !pressed.is_empty();
        for button in pressed.into_iter().filter_map(button) {
            match app.press(button, ms) {
                None => {}
                Some(Action::Apply(settings)) => apply(&settings),
                Some(Action::Play(game)) => return leave(&app, &Next::Play(game.file)),
                Some(Action::RunApp(folder)) => return leave(&app, &Next::App(folder)),
                Some(Action::PowerOff) => {
                    app.draw_goodbye(&mut canvas);
                    screen.show(canvas.pixmap.data())?;
                    power_off();
                }
            }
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

fn button(key: Key) -> Option<Button> {
    Some(match key {
        Key::Up => Button::Up,
        Key::Down => Button::Down,
        Key::Left => Button::Left,
        Key::Right => Button::Right,
        Key::A => Button::A,
        Key::B => Button::B,
        Key::X => Button::X,
        Key::Menu => return None,
    })
}

fn leave(app: &App, next: &Next) -> Result<(), Box<dyn Error>> {
    fs::write(PLACE, app.place())?;
    next.leave()?;
    Ok(())
}

fn apply(settings: &Settings) {
    Flip::set_brightness(settings.brightness);
    Flip::set_volume(settings.volume);
}

fn about() -> Vec<(String, String)> {
    let row = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    vec![
        row("Device", Flip::NAME),
        row("Yinz version", env!("CARGO_PKG_VERSION")),
        row("Miyoo firmware", &Flip::firmware()),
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
    let (battery, charging) = Flip::battery();
    Status { hour: time.tm_hour as u8, minute: time.tm_min as u8, battery, charging }
}

/// Doesn't return: the picture must stay up until the power goes.
fn power_off() -> ! {
    // SAFETY: takes nothing and can't fail.
    unsafe { libc::sync() };
    if let Err(e) = Command::new("poweroff").status() {
        eprintln!("Can't power off: {e}");
    }
    loop {
        sleep(Duration::from_secs(60));
    }
}
