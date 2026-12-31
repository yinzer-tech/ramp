//! cargo run -p preview                  a window at 640x480
//! cargo run -p preview -- 752x560       at the larger size
//! cargo run -p preview -- /path/to/card with a real card's folder; it saves there
//! cargo run -p preview -- shots         draw the pictures in shots/ again

use std::path::{Path, PathBuf};
use std::time::Instant;
use std::{fs, mem, ptr};

use minifb::{Key, KeyRepeat, Window, WindowOptions};
use ui::{Action, App, Button, Canvas, Status, Watching};

const KEYS: [(Key, Button); 10] = [
    (Key::Up, Button::Up),
    (Key::Down, Button::Down),
    (Key::Left, Button::Left),
    (Key::Right, Button::Right),
    (Key::A, Button::A),
    (Key::Enter, Button::A),
    (Key::B, Button::B),
    (Key::Backspace, Button::B),
    (Key::Escape, Button::B),
    (Key::X, Button::X),
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut size = (640, 480);
    let mut card: Option<PathBuf> = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "shots" => {
                let folder = root.join("shots");
                fs::create_dir_all(&folder)?;
                let shots = preview::shots(&root.join("build/shot-cards"))?;
                for (name, picture) in &shots {
                    picture.save_png(folder.join(name))?;
                }
                println!("{} pictures in shots/", shots.len());
                return Ok(());
            }
            "640x480" => {}
            "752x560" => size = (752, 560),
            path if Path::new(path).is_dir() => card = Some(path.into()),
            other => return Err(format!("{other} is not a size or a folder").into()),
        }
    }
    let card = match card {
        Some(card) => card,
        None => {
            let card = root.join("build/card");
            preview::sample_card(&card)?;
            card
        }
    };

    let (width, height) = size;
    let mut window = Window::new(
        "Yinz: arrows, A, B, X. Close the window to quit",
        width as usize,
        height as usize,
        WindowOptions::default(),
    )?;
    window.set_target_fps(60);
    let mut canvas = Canvas::new(width, height);
    let mut app = App::new(&card, preview::about());
    let mut pixels = vec![0; (width * height) as usize];
    let start = Instant::now();
    let mut off = false;
    while window.is_open() {
        let ms = start.elapsed().as_millis() as u64;
        for (key, button) in KEYS {
            if !off && window.is_key_pressed(key, KeyRepeat::Yes) {
                match app.press(button, ms) {
                    Some(Action::PowerOff) => off = true,
                    Some(action) => println!("{action:?}"),
                    None => {}
                }
            }
        }
        if app.watching() != Watching::Nothing {
            app.set_online(preview::online());
        }
        if off {
            app.draw_goodbye(&mut canvas);
        } else {
            app.draw(&mut canvas, &now(), ms);
        }
        for (to, from) in pixels.iter_mut().zip(canvas.pixmap.pixels()) {
            *to = u32::from_be_bytes([0, from.red(), from.green(), from.blue()]);
        }
        window.update_with_buffer(&pixels, width as usize, height as usize)?;
    }
    Ok(())
}

fn now() -> Status {
    // SAFETY: both calls only fill in the values they are given.
    let time = unsafe {
        let mut time: libc::tm = mem::zeroed();
        let seconds = libc::time(ptr::null_mut());
        libc::localtime_r(&seconds, &mut time);
        time
    };
    Status { hour: time.tm_hour as u8, minute: time.tm_min as u8, battery: Some(87), charging: false }
}
