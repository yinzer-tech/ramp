use std::fs;
use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

/// A card in a temporary folder, removed afterwards.
struct Card(PathBuf);

impl Card {
    fn new(files: &[&str]) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let card = Self(std::env::temp_dir().join(format!("ramp-test-{}-{n}", std::process::id())));
        fs::create_dir_all(&card.0).unwrap();
        for file in files {
            card.write(file, "");
        }
        card
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn app(&self) -> App {
        App::new(&self.0, vec![("Version".into(), "1".into())])
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn press(app: &mut App, buttons: &[Button]) -> Option<Action> {
    buttons.iter().map(|b| app.press(*b, 0)).last().flatten()
}

use Button::*;

#[test]
fn lists_only_playable_games() {
    let card = Card::new(&[
        "Roms/GB/b.gb",
        "Roms/GB/A.GB",
        "Roms/GB/._A.gb",
        "Roms/GB/notes.txt",
        "Roms/GB/Imgs/A.png",
        "Roms/PS/Disc/c.cue",
        "Roms/PS/Disc/c.bin",
        "Roms/UNKNOWN/d.gb",
    ]);
    let app = card.app();
    let names: Vec<_> =
        app.systems.iter().map(|(c, g)| (c.folder, g.iter().map(|g| g.name.as_str()).collect::<Vec<_>>())).collect();
    assert_eq!(names, [("GB", vec!["A", "b"]), ("PS", vec!["c"])]);
    assert!(app.systems[0].1[0].art(&card.0.join("Roms")).is_some());
    assert!(app.systems[0].1[1].art(&card.0.join("Roms")).is_none());
}

#[test]
fn short_names_get_titles() {
    let card = Card::new(&[
        "Roms/NGP/Card Duel.ngc",
        "Roms/NEOGEO/mslug.zip",
        "Roms/NEOGEO/MSLUG2.ZIP",
        "Roms/NEOGEO/mine.zip",
        "Roms/NEOGEO/neogeo.zip",
        "Roms/NEOGEO/Imgs/mslug.png",
        "Roms/ARCADE/pacman.zip",
        "Roms/ARCADE/neogeo.zip",
        "Roms/ARCADE/pgm.zip",
        "Roms/GB/mslug.zip",
    ]);
    let app = card.app();
    let names: Vec<_> =
        app.systems.iter().map(|(c, g)| (c.folder, g.iter().map(|g| g.name.as_str()).collect::<Vec<_>>())).collect();
    let metal = "Metal Slug - Super Vehicle-001";
    assert_eq!(
        names,
        [
            ("GB", vec!["mslug"]),
            ("NGP", vec!["Card Duel"]),
            ("NEOGEO", vec![metal, "Metal Slug 2 - Super Vehicle-001/II", "mine"]),
            ("ARCADE", vec!["Pac-Man (Midway)"]),
        ]
    );
    // What belongs to a game still goes by its file, as RetroArch has it.
    let game = &app.systems[2].1[0];
    assert!(game.art(&card.0.join("Roms")).is_some());
    assert_eq!(game.save(Path::new("/c")), Path::new("/c/Saves/Games/NEOGEO/mslug.srm"));
    assert_eq!(game.state(Path::new("/c"), "auto"), Path::new("/c/Saves/States/NEOGEO/mslug.state.auto"));
    let dotted = Game::from_file("GB/Dr. Who v1.1.gb").unwrap();
    assert_eq!(dotted.save(Path::new("/c")), Path::new("/c/Saves/Games/GB/Dr. Who v1.1.srm"));
}

#[test]
fn consoles_it_cannot_play_are_hidden() {
    let card = Card::new(&["Roms/GB/a.gb", "Roms/N64/Kart.z64"]);
    let mut app = card.app();
    let folders = |app: &App| app.systems.iter().map(|(c, _)| c.folder).collect::<Vec<_>>();
    assert_eq!(folders(&app), ["GB", "N64"]);
    app.only_consoles(CONSOLES.iter().filter(|c| c.folder != "N64").collect());
    assert_eq!(folders(&app), ["GB"]);
    // Leaving Send Games looks for games again.
    card.write("Roms/GBA/b.gba", "");
    app.views.push(View { screen: Screen::Send, cursor: 0, top: 0 });
    press(&mut app, &[B]);
    assert_eq!(folders(&app), ["GB", "GBA"]);
}

#[test]
fn playing_a_game_puts_it_first_in_recents() {
    let card = Card::new(&["Roms/GB/a.gb", "Roms/GB/b.gb"]);
    let mut app = card.app();
    let Some(Action::Play(a)) = press(&mut app, &[Right, Right, A, A, A]) else { panic!("no game") };
    assert_eq!(a.file, "GB/a.gb");
    press(&mut app, &[Down, A]);
    let files: Vec<_> = card.app().recents.iter().map(|g| g.file.clone()).collect();
    assert_eq!(files, ["GB/b.gb", "GB/a.gb"]);
    // Playing from Recents reorders it under the selection.
    let mut app = card.app();
    press(&mut app, &[A, Down, A]);
    assert_eq!((app.view().cursor, app.recents[0].file.as_str()), (0, "GB/a.gb"));
}

#[test]
fn favorites_are_kept_and_removed() {
    let card = Card::new(&["Roms/GB/a.gb"]);
    press(&mut card.app(), &[Right, Right, A, A, X]);
    let mut app = card.app();
    assert_eq!(app.favorites.len(), 1);
    press(&mut app, &[Right, A, X]);
    assert!(app.favorites.is_empty());
    assert_eq!(press(&mut app, &[A]), None);
    assert!(card.app().favorites.is_empty());
}

#[test]
fn a_damaged_file_gives_defaults_and_is_kept() {
    let card = Card::new(&[]);
    card.write("Saves/Yinz/settings.json", "{\"theme\": \"Yin");
    card.write("Saves/Yinz/favorites.json", "[1, 2]");
    let app = card.app();
    assert_eq!(*app.settings(), Settings::default());
    assert!(app.favorites.is_empty());
    assert!(card.0.join("Saves/Yinz/settings.broken").is_file());
}

#[test]
fn settings_change_within_limits_and_are_kept() {
    let card = Card::new(&[]);
    let mut app = card.app();
    press(&mut app, &[Left, A]);
    press(&mut app, &[Right; 30]);
    assert_eq!(app.settings().volume, Level::Volume.max());
    assert_eq!(press(&mut app, &[Right]), None);
    press(&mut app, &[Down]);
    press(&mut app, &[Left; 30]);
    assert_eq!(app.settings().brightness, 1, "the screen never goes fully dark");
    press(&mut app, &[Down, A]);
    assert_eq!(app.settings().theme, "Yinz Light");
    assert_eq!(card.app().settings(), app.settings());
}

#[test]
fn selection_stays_on_the_screen() {
    let files: Vec<String> = (0..25).map(|n| format!("Roms/GB/{n:02}.gb")).collect();
    let card = Card::new(&files.iter().map(String::as_str).collect::<Vec<_>>());
    let mut app = card.app();
    press(&mut app, &[Right, Right, A, A]);
    for button in [Up, Down, Right, Right, Right, Down, Left, Up, Left, Left, Left, Up, Up] {
        press(&mut app, &[button]);
        let view = app.view();
        assert!(view.cursor < 25 && (view.top..view.top + LIST_ROWS).contains(&view.cursor), "{button:?}");
    }
}

#[test]
fn a_place_is_restored_if_it_still_fits() {
    let card = Card::new(&["Roms/GB/a.gb", "Roms/GB/b.gb"]);
    let mut app = card.app();
    press(&mut app, &[Right, Right, A, A, Down]);
    let place = app.place();
    let mut again = card.app();
    again.restore(&place);
    assert_eq!(again.place(), place);
    // One of the two games is gone.
    fs::remove_file(card.0.join("Roms/GB/b.gb")).unwrap();
    let mut fewer = card.app();
    fewer.restore(&place);
    assert_eq!(fewer.view().cursor, 0);
    // All of them are.
    fs::remove_file(card.0.join("Roms/GB/a.gb")).unwrap();
    let mut none = card.app();
    for bad in [&place, "", "[]", "nonsense"] {
        none.restore(bad);
        assert!(none.view().screen == Screen::Home);
    }
}

#[test]
fn the_switcher_starts_with_the_last_game_and_goes_round() {
    let card = Card::new(&["Roms/GB/a.gb", "Roms/PS/Disc/b.cue"]);
    card.write("Saves/Yinz/recents.json", r#"["PS/Disc/b.cue", "GB/a.gb"]"#);
    let mut app = card.app();
    app.open_switcher();
    press(&mut app, &[Right, Up, Down]);
    let Some(Action::Play(game)) = press(&mut app, &[A]) else { panic!("no game") };
    assert_eq!(game.file, "GB/a.gb");
    app.open_switcher();
    press(&mut app, &[Left]);
    assert_eq!(app.view().cursor, 1);
    press(&mut app, &[Right]);
    assert_eq!(app.view().cursor, 0);
    press(&mut app, &[B]);
    assert!(app.view().screen == Screen::Home);
    // RetroArch sorts what it saves by the folder the game is in.
    let disc = Game::from_file("PS/Disc/b.cue").unwrap();
    assert_eq!(disc.state(&card.0, "auto.png"), card.0.join("Saves/States/Disc/b.state.auto.png"));
    assert_eq!(disc.save(&card.0), card.0.join("Saves/Games/Disc/b.srm"));
}

#[test]
fn volume_keys_work_on_any_screen_and_are_kept() {
    let card = Card::new(&[]);
    let mut app = card.app();
    let mut canvas = Canvas::new(640, 480);
    app.step_level(Level::Volume, true, 1000);
    app.step_level(Level::Brightness, false, 1000);
    app.draw(&mut canvas, &Status::default(), 1100);
    assert!(canvas.moving, "the bar has to be taken away again");
    app.draw(&mut canvas, &Status::default(), 1000 + LEVEL_MS);
    assert!(!canvas.moving);
    let kept = Settings::load(&card.0);
    assert_eq!((kept.volume, kept.brightness), (11, 6));
}

#[test]
fn every_screen_survives_every_button() {
    let full = Card::new(&[
        "Roms/GB/a.gb",
        "Roms/GBC/a.gbc",
        "Roms/GBA/a.gba",
        "Roms/FC/a.nes",
        "Roms/SFC/a.sfc",
        "Roms/MD/a.md",
        "Apps/RetroArch/launch.sh",
    ]);
    for card in [Card::new(&[]), full] {
        let mut canvas = Canvas::new(640, 480);
        for start in 0..HOME.len() {
            // Every sequence of four buttons after opening each home item.
            for code in 0..7usize.pow(4) {
                let mut app = App { views: vec![View { screen: Screen::Home, cursor: start, top: 0 }], ..quick(&card) };
                app.press(A, 0);
                for n in 0..4 {
                    app.press([Up, Down, Left, Right, A, B, X][code / 7usize.pow(n) % 7], 0);
                }
                let count = app.count(app.view().screen);
                assert!(app.view().cursor < count.max(1));
                if code % 97 == 0 {
                    app.draw(&mut canvas, &Status::default(), 0);
                }
            }
        }
    }
}

/// An app that saves nowhere, so thousands of them don't wear the disk.
fn quick(card: &Card) -> App {
    use std::cell::RefCell;
    type Kept = (PathBuf, Vec<(&'static Console, Vec<Game>)>, Vec<CardApp>);
    thread_local!(static KEPT: RefCell<Option<Kept>> = const { RefCell::new(None) });
    KEPT.with_borrow_mut(|kept| {
        if kept.as_ref().is_none_or(|k| k.0 != card.0) {
            let app = card.app();
            *kept = Some((card.0.clone(), app.systems, app.apps));
        }
        let (_, systems, apps) = kept.as_ref().unwrap();
        App {
            card: PathBuf::from("/dev/null"),
            settings: Settings::default(),
            palette: theme::palette("Yinz"),
            recents: Vec::new(),
            favorites: Vec::new(),
            systems: systems.clone(),
            apps: apps.clone(),
            consoles: CONSOLES.iter().collect(),
            about: Vec::new(),
            views: Vec::new(),
            moved_at: 0,
            level: None,
            online: Online::default(),
            typing: Typing::default(),
            rows: SETTINGS.into(),
        }
    })
}

fn network(name: &str, locked: bool, standing: Standing) -> Network {
    Network { ssid: name.as_bytes().to_vec(), name: name.into(), locked, standing }
}

fn near(networks: &[Network]) -> Online {
    Online { networks: networks.to_vec(), ..Online::default() }
}

/// An app with Wi-Fi on, showing its screen.
fn wifi_screen(card: &Card) -> App {
    let mut app = card.app();
    press(&mut app, &[Left, A, Down, Down, Down, A]);
    assert_eq!(app.watching(), Watching::Nothing, "it is off");
    let Some(Action::Apply(settings)) = press(&mut app, &[A]) else { panic!("not turned on") };
    assert!(settings.wifi && Settings::load(&card.0).wifi);
    assert_eq!(app.watching(), Watching::Networks);
    app
}

#[test]
fn joining_and_forgetting_networks() {
    let card = Card::new(&[]);
    let mut app = wifi_screen(&card);
    let home = network("Home", true, Standing::Saved);
    let cafe = network("Cafe", false, Standing::New);
    let new = network("New", true, Standing::New);
    let office = network("Office", true, Standing::Unsupported);
    app.set_online(near(&[home.clone(), cafe.clone(), new.clone(), office.clone()]));
    let join = |name: &str| Some(Action::Join { ssid: name.into(), password: None });
    assert_eq!(press(&mut app, &[Down, A]), join("Home"));
    assert_eq!(press(&mut app, &[X]), Some(Action::Forget("Home".into())));
    assert_eq!(press(&mut app, &[Down, A]), join("Cafe"));
    assert_eq!(press(&mut app, &[X]), None, "nothing to forget");
    assert_eq!(press(&mut app, &[Down, Down, A]), None);
    assert!(app.view().screen == Screen::Wifi);
    // The selection follows a network that moves, and survives one that goes.
    assert!(app.set_online(near(&[office.clone(), new])));
    assert_eq!(app.view().cursor, 1);
    assert!(app.set_online(near(&[])));
    assert_eq!(app.view().cursor, 0);
    assert!(!app.set_online(near(&[])));
    // Turned off, no network is listed.
    app.set_online(near(&[office]));
    press(&mut app, &[A]);
    assert_eq!((app.count(Screen::Wifi), app.watching()), (1, Watching::Nothing));
}

#[test]
fn a_password_is_typed() {
    let card = Card::new(&[]);
    let mut app = wifi_screen(&card);
    app.set_online(near(&[network("Home", true, Standing::Refused)]));
    press(&mut app, &[Down, A]);
    assert!(app.view().screen == Screen::Keyboard);
    // q, W, then "!", a space, and one deleted.
    let to = |app: &mut App, cursor: usize| {
        app.views.last_mut().unwrap().cursor = cursor;
        press(app, &[A])
    };
    for key in [10, 40, 11, 42, 10, 44, 10, 46] {
        assert_eq!(to(&mut app, key), None);
    }
    assert_eq!(app.typing.text, "qW! ");
    assert_eq!(to(&mut app, 48), None, "too short");
    for _ in 0..4 {
        to(&mut app, 0);
    }
    app.press(X, 0);
    to(&mut app, 1);
    assert_eq!(to(&mut app, 48), Some(Action::Join { ssid: "Home".into(), password: Some("qW! 1112".into()) }));
    assert!(app.view().screen == Screen::Wifi);
    press(&mut app, &[A]);
    assert_eq!(app.typing.text, "", "not kept");
    for _ in 0..80 {
        to(&mut app, 10);
    }
    assert_eq!(app.typing.text.len(), 63);
    app.draw(&mut Canvas::new(640, 480), &Status::default(), 0);
}

#[test]
fn the_keyboard_has_every_character_and_no_dead_ends() {
    let mut app = quick(&Card::new(&[]));
    let mut found: Vec<char> = Vec::new();
    for layer in [[].as_slice(), &[40], &[42]] {
        app.typing = Typing::default();
        for key in layer.iter().copied().chain((0..40).chain([44])) {
            app.type_key(key);
            found.extend(app.typing.text.pop());
        }
    }
    found.sort();
    found.dedup();
    assert_eq!(found.into_iter().collect::<String>(), (' '..='~').collect::<String>());
    for cursor in (0..40).chain([40, 42, 44, 46, 48]) {
        for (there, back) in [(Up, Down), (Left, Right)] {
            let next = App::step_key(cursor, there);
            assert!(next < online::KEYS && (next < 40 || next.is_multiple_of(2)));
            let again = App::step_key(next, back);
            assert!(again == cursor || next >= 40 && again + 1 == cursor, "{cursor} {there:?}");
        }
    }
}

#[test]
fn sent_games_are_listed_at_once() {
    let card = Card::new(&[]);
    let mut app = card.app();
    press(&mut app, &[Left, Left, A, A]);
    assert_eq!(app.watching(), Watching::Sending);
    card.write("Roms/GB/new.gb", "");
    press(&mut app, &[A, X, Up, Left, B]);
    assert!(app.view().screen == Screen::Apps);
    assert_eq!(app.systems.len(), 1);
    // Coming back from an app doesn't open it by itself.
    press(&mut app, &[A]);
    let place = app.place();
    let mut again = card.app();
    again.restore(&place);
    assert!(again.view().screen == Screen::Home);
}

#[test]
fn time_zones_are_kept() {
    let card = Card::new(&[]);
    let mut app = card.app();
    assert_eq!(app.settings().tz(), "EST5EDT,M3.2.0,M11.1.0");
    press(&mut app, &[Left, A, Down, Down, Down, Down, Down, Left]);
    assert_eq!(app.settings().time_zone, "US Central");
    assert_eq!(Settings::load(&card.0), *app.settings());
}

#[test]
fn without_wifi() {
    let card = Card::new(&[]);
    let mut app = card.app();
    app.hide_wifi();
    assert!(!app.rows.contains(&"Wi-Fi") && app.apps.iter().all(|a| a.name != "Send Games"));
    // The rows after it still do what they say.
    press(&mut app, &[Button::Left, Button::A, Button::Up]);
    assert_eq!(app.press(Button::A, 0), Some(Action::PowerOff));
}

#[test]
fn bluetooth_devices() {
    let card = Card::new(&[]);
    let mut app = card.app();
    press(&mut app, &[Left, A, Down, Down, Down, Down, A]);
    assert!(app.view().screen == Screen::Bluetooth);
    assert_eq!(app.watching(), Watching::Nothing, "it is off");
    let Some(Action::Apply(settings)) = press(&mut app, &[A]) else { panic!("not turned on") };
    assert!(settings.bluetooth && !settings.wifi && Settings::load(&card.0).bluetooth);
    assert_eq!(app.watching(), Watching::Devices);
    let device = |name: &str, link| Device { address: name.into(), name: name.into(), kind: DeviceKind::Unknown, link };
    let [buds, pad, new, busy] = [
        device("buds", Link::Connected),
        device("pad", Link::Saved),
        device("new", Link::New),
        device("busy", Link::Connecting),
    ];
    let with = |devices: &[Device]| Online { radio: Radio::On, devices: devices.to_vec(), ..Online::default() };
    app.set_online(with(&[buds.clone(), pad.clone(), new.clone(), busy]));
    assert_eq!(press(&mut app, &[Down, A]), Some(Action::Disconnect("buds".into())));
    assert_eq!(press(&mut app, &[X]), Some(Action::Unpair("buds".into())));
    assert_eq!(press(&mut app, &[Down, A]), Some(Action::Connect("pad".into())));
    assert_eq!(press(&mut app, &[Down, A]), Some(Action::Connect("new".into())));
    assert_eq!(press(&mut app, &[X]), None, "nothing to forget");
    assert_eq!((press(&mut app, &[Down, A]), press(&mut app, &[X])), (None, None), "it is busy");
    // The selection follows a device that moves.
    press(&mut app, &[Up]);
    app.set_online(with(&[new, buds, pad]));
    assert_eq!(app.view().cursor, 1);
    press(&mut app, &[Up, A]);
    assert_eq!((app.count(Screen::Bluetooth), app.watching()), (1, Watching::Nothing));
    let mut other = card.app();
    other.hide_bluetooth();
    assert!(!other.rows.contains(&"Bluetooth") && other.rows.contains(&"Wi-Fi"));
}
