//! A made-up card, and the pictures taken of it.

use std::fs;
use std::path::{Path, PathBuf};

use ui::{
    Align, App, Button, Canvas, Color, Device, DeviceKind, Level, Link, Network, Online, Pixmap, Radio, Sending,
    Standing, Status, THEMES, Update,
};

const GAMES: [(&str, &str, &[&str]); 14] = [
    (
        "GB",
        "gb",
        &[
            "Allegheny Quest",
            "Block Drop",
            "Incline Runner",
            "No Box Art Here",
            "Pierogi Panic",
            "Steel Valley",
            "The Extremely Long Adventure of the Last Streetcar to Mount Washington (USA, Europe) (Rev 1)",
            "Three Rivers Racing",
            "Zelienople",
            "ポケットの冒険",
            "口袋冒險",
        ],
    ),
    ("GBC", "gbc", &["Color Caves", "Fern Hollow"]),
    ("GBA", "gba", &["Advance Bridge", "Fort Pitt Tactics", "Golden Triangle"]),
    ("FC", "nes", &["Brick Alley", "River Raiders"]),
    ("SFC", "sfc", &["Star Smelter", "Super Tunnel"]),
    ("MD", "md", &["Blast Furnace", "Turbo Trolley"]),
    ("MS", "sms", &["Master of the Mon"]),
    ("GG", "gg", &["Pocket Parkway"]),
    ("PS", "chd", &["City of Bridges", "Smoke and Iron"]),
    ("NGP", "ngc", &["Card Table Kings"]),
    ("NEOGEO", "zip", &["Steel City Brawl"]),
    ("ARCADE", "zip", &["Coke Oven Run"]),
    ("N64", "z64", &["Kennywood Racer"]),
    ("PSP", "iso", &["Incline Runner"]),
];

/// Fill `card` with empty games, drawn box art and two apps.
pub fn sample_card(card: &Path) -> std::io::Result<()> {
    let mut n = 0u32;
    for (folder, extension, names) in GAMES {
        let art = card.join("Roms").join(folder).join("Imgs");
        fs::create_dir_all(&art)?;
        for name in names {
            fs::write(card.join("Roms").join(folder).join(format!("{name}.{extension}")), [0])?;
            n += 1;
            if *name == "No Box Art Here" {
                continue;
            }
            let (w, h) = [(300, 300), (220, 300), (300, 210)][n as usize % 3];
            let mut c = Canvas::new(w, h);
            // Layout units on a small canvas: 480 high, whatever its size.
            let shade = |by: u32| (70 + n * by % 90) as u8;
            c.clear(Color::from_rgba8(shade(47), shade(83), shade(29), 255));
            let (white, middle) = (Color::WHITE, c.width / 2.0);
            for (i, word) in name.split(' ').take(3).enumerate() {
                c.text(word, middle, 180.0 + 60.0 * i as f32, 46.0, white, Align::Center);
            }
            let png = c.pixmap.encode_png().map_err(std::io::Error::other)?;
            fs::write(art.join(format!("{name}.png")), png)?;
        }
    }
    for (folder, about) in [
        ("RetroArch", r#"{"description": "Emulator settings and tools"}"#),
        ("File", r#"{"name": "Files", "description": "Copy, move and delete files on the card"}"#),
    ] {
        let app = card.join("Apps").join(folder);
        fs::create_dir_all(&app)?;
        fs::write(app.join("launch.sh"), "#!/bin/sh\n")?;
        fs::write(app.join("app.json"), about)?;
    }
    Ok(())
}

pub fn about() -> Vec<(String, String)> {
    let row = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    vec![row("Device", "Preview"), row("Yinz version", env!("CARGO_PKG_VERSION"))]
}

/// Made-up networks, and files on their way.
pub fn online() -> Online {
    let network =
        |name: &str, locked, standing| Network { ssid: name.as_bytes().to_vec(), name: name.into(), locked, standing };
    let device = |name: &str, kind, link| Device { address: name.into(), name: name.into(), kind, link };
    Online {
        networks: vec![
            network("Three Rivers", true, Standing::Joined),
            network("Coffee on Carson", false, Standing::New),
            network("Primanti's Guest Network With a Very Long Name", true, Standing::New),
            network("Upstairs", true, Standing::Refused),
            network("Office", true, Standing::Unsupported),
            network("Phone ☎ café", true, Standing::Saved),
            network("Cabin", true, Standing::Away),
        ],
        sending: Sending::Ready { address: "http://192.168.1.23".into(), code: "412907".into() },
        received: 3,
        arriving: Some(("Three Rivers Racing (USA, Europe) (Rev 1).gb".into(), 40)),
        update: Update::Waiting,
        radio: Radio::On,
        devices: vec![
            device("Steel City Buds", DeviceKind::Headphones, Link::Connected),
            device("Game Pad Pro", DeviceKind::Controller, Link::Connecting),
            device("Kitchen Speaker", DeviceKind::Headphones, Link::Saved),
            device("Old Headphones With a Very Long Name From Somewhere", DeviceKind::Headphones, Link::Failed),
            device("Polish Hill Pad", DeviceKind::Controller, Link::New),
            device("Thing ☎ café", DeviceKind::Unknown, Link::New),
        ],
    }
}

/// Draw every screen at both sizes in both themes: (file name, picture).
pub fn shots(work: &Path) -> std::io::Result<Vec<(String, Pixmap)>> {
    use Button::*;
    let status = Status { hour: 8, minute: 56, battery: Some(87), charging: false };
    let mut out = Vec::new();
    for theme in THEMES {
        for (width, height) in [(640, 480), (752, 560)] {
            let card: PathBuf = work.join(format!("{theme}-{width}"));
            if card.exists() {
                fs::remove_dir_all(&card)?;
            }
            fs::create_dir_all(card.join("Saves/Yinz"))?;
            fs::write(card.join("Saves/Yinz/settings.json"), format!("{{\"theme\": \"{theme}\"}}"))?;
            let mut canvas = Canvas::new(width, height);
            let mut app = App::new(&card, about());
            let mut take = |app: &App, name: &str, status: &Status, ms: u64| {
                app.draw(&mut canvas, status, ms);
                out.push((format!("{theme} {width}x{height} {name}.png"), canvas.pixmap.clone()));
            };
            let go = |app: &mut App, buttons: &[Button]| {
                for b in buttons {
                    app.press(*b, 0);
                }
            };
            go(&mut app, &[A]);
            take(&app, "empty", &status, 0);

            sample_card(&card)?;
            let mut app = App::new(&card, about());
            take(&app, "home", &status, 0);
            go(&mut app, &[Right, Right, A]);
            take(&app, "systems", &status, 0);
            let mut more = App::new(&card, about());
            go(&mut more, &[Right, Right, A, Down, Down, Down, Down]);
            take(&more, "systems last", &status, 0);
            go(&mut app, &[A, Down, X]);
            take(&app, "games", &status, 0);
            go(&mut app, &[Down, Down]);
            take(&app, "games no art", &Status { battery: Some(12), ..status }, 0);
            go(&mut app, &[Down, Down, Down]);
            take(&app, "games long name", &Status { battery: Some(55), charging: true, ..status }, 6000);
            go(&mut app, &[Down, Down, Down, Down]);
            take(&app, "games last", &status, 0);
            go(&mut app, &[A, B, B, Left, Left, A]);
            take(&app, "recents", &status, 0);
            go(&mut app, &[B, Left, Left, A]);
            take(&app, "apps", &status, 0);
            go(&mut app, &[B, Right, A, Down]);
            take(&app, "settings", &status, 0);
            go(&mut app, &[Down, Down, A]);
            take(&app, "wifi off", &status, 0);
            go(&mut app, &[A]);
            take(&app, "wifi looking", &status, 0);
            app.set_online(online());
            go(&mut app, &[Down, Down]);
            take(&app, "wifi", &status, 0);
            go(&mut app, &[Down, A]);
            take(&app, "keyboard", &status, 0);
            go(&mut app, &[Right, Right, A, Down, A, A, Down, A, Up, Up, Up, A, Right, A, A, A, A, A, A, A]);
            take(&app, "keyboard typed", &status, 0);
            go(&mut app, &[B, B, Down, A]);
            take(&app, "bluetooth off", &status, 0);
            go(&mut app, &[A]);
            take(&app, "bluetooth starting", &status, 0);
            app.set_online(Online { radio: Radio::Failed, ..Online::default() });
            take(&app, "bluetooth failed", &status, 0);
            app.set_online(online());
            go(&mut app, &[Down]);
            take(&app, "bluetooth", &status, 0);
            go(&mut app, &[B, Down, Down, Down, A]);
            take(&app, "about", &status, 0);
            app.step_level(Level::Volume, true, 0);
            take(&app, "volume", &status, 0);

            let mut app = App::new(&card, about());
            go(&mut app, &[Left, Left, A, A]);
            take(&app, "send waiting", &status, 0);
            app.set_online(Online { received: 0, arriving: None, ..online() });
            take(&app, "send", &status, 0);
            app.set_online(online());
            take(&app, "send arriving", &status, 0);
            app.set_online(Online { sending: Sending::Closed, ..Online::default() });
            take(&app, "send closed", &status, 0);
            let mut app = App::new(&card, about());
            go(&mut app, &[Left, A, Up, Up, Up, A]);
            let notes = "## New\n\n- PSP games on the Flip and Flip V2\n- **Updates** over Wi-Fi, without taking the card \
                         out of the handheld\n\n## Fixed\n\n- Sound after waking up";
            for (name, update) in [
                ("update waiting", Update::Waiting),
                ("update newest", Update::Newest),
                ("update found", Update::Found { version: "0.1.0-7".into(), notes: notes.into(), megabytes: 48 }),
                ("update downloading", Update::Downloading(40)),
                ("update installing", Update::Installing(75)),
                ("update failed", Update::Failed("Can't reach GitHub", "Check the Wi-Fi and the time")),
            ] {
                app.set_online(Online { update, ..Online::default() });
                take(&app, name, &status, 0);
            }
            // A game with a picture of where it was left.
            let left_off = card.join("Saves/States/GB");
            fs::create_dir_all(&left_off)?;
            let mut game = Canvas::new(160, 144);
            game.clear(Color::from_rgba8(155, 188, 15, 255));
            game.rect(60.0, 340.0, 420.0, 60.0, Color::from_rgba8(48, 98, 48, 255));
            game.rect(220.0, 260.0, 80.0, 80.0, Color::from_rgba8(15, 56, 15, 255));
            fs::write(
                left_off.join("Block Drop.state.auto.png"),
                game.pixmap.encode_png().map_err(std::io::Error::other)?,
            )?;
            let recents = r#"["GB/Block Drop.gb", "GBA/Advance Bridge.gba"]"#;
            fs::write(card.join("Saves/Yinz/recents.json"), recents)?;
            let mut app = App::new(&card, about());
            app.open_switcher();
            take(&app, "switcher", &status, 0);
            app.draw_goodbye(&mut canvas);
            out.push((format!("{theme} {width}x{height} goodbye.png"), canvas.pixmap.clone()));
        }
    }
    Ok(out)
}
