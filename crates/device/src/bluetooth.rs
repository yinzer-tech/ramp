//! Bluetooth with the handheld's own BlueZ. This half needs no device: reading what
//! bluetoothctl says, the file of pairings, and the report that `btkeeper.rs`
//! leaves for the menu and for games.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};
use std::{fs, io};

/// In memory: how things are, rewritten whenever that changes.
pub const REPORT: &str = "/tmp/yinz/bluetooth.txt";
/// In memory: what sends sound to the headphones, for ALSA.
pub const SOUND: &str = "/tmp/yinz/asound.conf";
/// How RetroArch and amixer are told to read that after stock's own.
pub const SOUND_SETTINGS: (&str, &str) = ("ALSA_CONFIG_PATH", "/usr/share/alsa/alsa.conf:/tmp/yinz/asound.conf");

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Headphones,
    Controller,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Standing {
    /// In range, never paired.
    New,
    Saved,
    Connecting,
    /// Ready to use: for headphones, sound can go to them.
    Connected,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// Six pairs of hex digits with colons.
    pub address: String,
    pub name: String,
    pub kind: Kind,
    pub standing: Standing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Radio {
    #[default]
    Starting,
    On,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub radio: Radio,
    pub devices: Vec<Device>,
}

const RADIOS: [(Radio, &str); 3] = [(Radio::Starting, "starting"), (Radio::On, "on"), (Radio::Failed, "failed")];
const KINDS: [(Kind, &str); 3] =
    [(Kind::Headphones, "headphones"), (Kind::Controller, "controller"), (Kind::Unknown, "unknown")];
const STANDINGS: [(Standing, &str); 5] = [
    (Standing::New, "new"),
    (Standing::Saved, "saved"),
    (Standing::Connecting, "connecting"),
    (Standing::Connected, "connected"),
    (Standing::Failed, "failed"),
];

fn word<T: PartialEq>(words: &[(T, &'static str)], value: &T) -> &'static str {
    words.iter().find(|(v, _)| v == value).map_or("", |(_, word)| word)
}

fn meaning<T: Copy>(words: &[(T, &str)], word: &str) -> Option<T> {
    words.iter().find(|(_, w)| *w == word).map(|(v, _)| *v)
}

impl Report {
    /// As it was left last. Nothing is there while Bluetooth is off.
    pub fn read() -> Self {
        fs::read_to_string(REPORT).map(|text| Self::parse(&text)).unwrap_or_default()
    }

    pub fn write(&self) -> String {
        let mut out = format!("{}\n", word(&RADIOS, &self.radio));
        for d in &self.devices {
            let (kind, standing) = (word(&KINDS, &d.kind), word(&STANDINGS, &d.standing));
            let _ = writeln!(out, "{}\t{kind}\t{standing}\t{}", d.address, d.name);
        }
        out
    }

    fn parse(text: &str) -> Self {
        let mut lines = text.lines();
        let device = |line: &str| {
            let mut parts = line.splitn(4, '\t');
            Some(Device {
                address: parts.next().filter(|a| is_address(a))?.to_owned(),
                kind: meaning(&KINDS, parts.next()?)?,
                standing: meaning(&STANDINGS, parts.next()?)?,
                name: parts.next()?.to_owned(),
            })
        };
        Self {
            radio: lines.next().and_then(|w| meaning(&RADIOS, w)).unwrap_or_default(),
            devices: lines.filter_map(device).collect(),
        }
    }

    /// The address of the headphones that sound can go to.
    pub fn headphones(&self) -> Option<&str> {
        let ready = |d: &&Device| d.kind == Kind::Headphones && d.standing == Standing::Connected;
        self.devices.iter().find(ready).map(|d| d.address.as_str())
    }
}

/// These end up in commands and settings, so nothing else may pass for one.
pub fn is_address(text: &str) -> bool {
    text.len() == 17
        && text.bytes().enumerate().all(|(n, b)| if n % 3 == 2 { b == b':' } else { b.is_ascii_hexdigit() })
}

/// What `bluetoothctl devices` lists: addresses and names. Something that has not
/// said its name is listed under its address, which helps nobody.
pub fn parse_devices(text: &str) -> Vec<(String, String)> {
    let device = |line: &str| {
        let (address, name) = line.trim_end().strip_prefix("Device ")?.split_once(' ')?;
        let name: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        (is_address(address) && name.replace('-', ":") != address && !name.trim().is_empty())
            .then(|| (address.to_owned(), name))
    };
    text.lines().filter_map(device).collect()
}

/// What `bluetoothctl info` says about one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub paired: bool,
    pub connected: bool,
    /// None for what can't be used here, such as a phone.
    pub kind: Option<Kind>,
}

pub fn parse_info(text: &str) -> Info {
    let value = |name: &str| text.lines().find_map(|l| l.trim().strip_prefix(name)?.strip_prefix(": "));
    // The service of things that play music sent to them.
    let plays = text.lines().any(|l| l.contains("0000110b-0000-1000-8000-00805f9b34fb"));
    let kind = match value("Icon") {
        Some("input-gaming") => Some(Kind::Controller),
        Some(icon) if icon.starts_with("audio-") || plays => Some(Kind::Headphones),
        Some(_) => None,
        None if plays => Some(Kind::Headphones),
        None => Some(Kind::Unknown),
    };
    Info { paired: value("Paired") == Some("yes"), connected: value("Connected") == Some("yes"), kind }
}

/// amixer's number for how loud the headphones are, from `amixer controls`.
pub fn volume_control(controls: &str) -> Option<u32> {
    let line = controls.lines().find(|l| l.contains("A2DP") && l.contains("Playback Volume"))?;
    line.trim().strip_prefix("numid=")?.split(',').next()?.parse().ok()
}

/// ALSA's settings with these headphones as where sound goes, or with none.
pub fn sound_settings(address: Option<&str>) -> String {
    let mut out = "ctl.yinz {\n\ttype bluealsa\n}\n".to_owned();
    if let Some(address) = address {
        let _ = write!(
            out,
            "pcm.!default {{\n\ttype plug\n\tslave.pcm {{\n\t\ttype bluealsa\n\t\tdevice \"{address}\"\n\
             \t\tprofile \"a2dp\"\n\t\tdelay 64\n\t}}\n}}\n"
        );
    }
    out
}

/// Pairings by the path that BlueZ keeps them at. Its paths have colons in them,
/// which a card can't have, so they are kept there as one file.
pub type Pairings = BTreeMap<String, String>;

pub fn file(card: &Path) -> PathBuf {
    card.join("Saves/Yinz/bluetooth.conf")
}

/// All that BlueZ has written in this folder, but for what it only noticed nearby.
pub fn gather(folder: &Path) -> Pairings {
    fn walk(top: &Path, folder: &Path, out: &mut Pairings) {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if entry.file_name() != "cache" {
                    walk(top, &path, out);
                }
            } else if let (Ok(text), Ok(name)) = (fs::read_to_string(&path), path.strip_prefix(top)) {
                out.insert(name.to_string_lossy().into_owned(), text);
            }
        }
    }
    let mut out = Pairings::new();
    walk(folder, folder, &mut out);
    out
}

/// Put them where BlueZ looks for them.
pub fn spread(pairings: &Pairings, folder: &Path) -> io::Result<()> {
    for (name, text) in pairings {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().expect("a file in a folder"))?;
        fs::write(path, text)?;
    }
    Ok(())
}

pub fn load(card: &Path) -> Pairings {
    fs::read_to_string(file(card)).map(|text| parse_pairings(&text)).unwrap_or_default()
}

pub fn save(card: &Path, pairings: &Pairings) -> io::Result<()> {
    let path = file(card);
    fs::create_dir_all(path.parent().expect("a file in a folder"))?;
    let temp = path.with_extension("tmp");
    let mut out = fs::File::create(&temp)?;
    io::Write::write_all(&mut out, write_pairings(pairings).as_bytes())?;
    out.sync_all()?;
    fs::rename(temp, path)
}

/// A path on a line of its own, then the file's lines, each after a tab.
fn write_pairings(pairings: &Pairings) -> String {
    let mut out = String::new();
    for (name, text) in pairings {
        let _ = writeln!(out, "{name}");
        for line in text.lines() {
            let _ = writeln!(out, "\t{line}");
        }
    }
    out
}

fn parse_pairings(text: &str) -> Pairings {
    let mut out = Pairings::new();
    let mut into: Option<&mut String> = None;
    for line in text.lines() {
        if let Some(line) = line.strip_prefix('\t') {
            if let Some(text) = &mut into {
                text.push_str(line);
                text.push('\n');
            }
        } else {
            // A card can come from anywhere: nothing outside the folder.
            let inside = Path::new(line).components().all(|c| matches!(c, Component::Normal(_)));
            into = (inside && !line.is_empty()).then(|| out.entry(line.to_owned()).or_default());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADPHONES: &str = "AA:BB:CC:00:11:22";

    #[test]
    fn reads_lists_of_devices() {
        let text = "Device AA:BB:CC:00:11:22 Steel City \u{1b}Buds\nDevice AA:BB:CC:00:11:23 AA-BB-CC-00-11-23\n\
                    [CHG] Device AA:BB:CC:00:11:24 Noise\nDevice nonsense here\nDevice AA:BB:CC:00:11:25 \n";
        assert_eq!(parse_devices(text), [(HEADPHONES.into(), "Steel City  Buds".into())]);
        for bad in ["", "AA:BB:CC:00:11:2", "AA:BB:CC:00:11:2\"", "AA-BB-CC-00-11-22", "ÀA:BB:CC:00:11:2"] {
            assert!(!is_address(bad), "{bad}");
        }
    }

    #[test]
    fn tells_what_a_device_is() {
        let info =
            |icon: &str, more: &str| parse_info(&format!("Device {HEADPHONES} (public)\n\tName: x\n{icon}{more}"));
        let headset = info("\tIcon: audio-card\n", "\tPaired: yes\n\tTrusted: yes\n\tConnected: no\n");
        assert_eq!(headset, Info { paired: true, connected: false, kind: Some(Kind::Headphones) });
        assert_eq!(info("\tIcon: input-gaming\n", "\tConnected: yes\n").kind, Some(Kind::Controller));
        assert_eq!(info("\tIcon: phone\n", "").kind, None);
        assert_eq!(info("", "").kind, Some(Kind::Unknown));
        let sink = "\tUUID: Audio Sink                (0000110b-0000-1000-8000-00805f9b34fb)\n";
        assert_eq!(info("", sink).kind, Some(Kind::Headphones));
        assert_eq!(parse_info("Device not available"), Info { kind: Some(Kind::Unknown), ..Info::default() });
    }

    #[test]
    fn finds_the_volume() {
        let controls = "numid=2,iface=MIXER,name='Steel City Buds - A2DP Playback Switch'\n\
                        numid=1,iface=MIXER,name='Steel City Buds - A2DP Playback Volume'\n";
        assert_eq!(volume_control(controls), Some(1));
        assert_eq!(volume_control("numid=5,iface=MIXER,name='SPK Playback Volume'\n"), None);
    }

    #[test]
    fn the_report_survives_its_file() {
        let device =
            |kind, standing| Device { address: HEADPHONES.into(), name: "Café ☕ Buds".into(), kind, standing };
        let mut report = Report { radio: Radio::On, devices: Vec::new() };
        for (kind, _) in KINDS {
            report.devices.extend(STANDINGS.map(|(standing, _)| device(kind, standing)));
        }
        assert_eq!(Report::parse(&report.write()), report);
        assert_eq!(report.headphones(), Some(HEADPHONES));
        report.devices.retain(|d| d.kind != Kind::Headphones || d.standing == Standing::Connecting);
        assert_eq!(report.headphones(), None);
        assert_eq!(Report::parse("nonsense\na\tb\n"), Report::default());
    }

    #[test]
    fn pairings_survive_the_card() {
        let work = std::env::temp_dir().join(format!("yinz-pairings-{}", std::process::id()));
        let (here, there) = (work.join("here"), work.join("there"));
        let mut all = Pairings::new();
        all.insert("00:00:00:00:00:01/settings".into(), "[General]\nDiscoverable=false\n".into());
        all.insert(format!("00:00:00:00:00:01/{HEADPHONES}/info"), "[LinkKey]\nKey=00\n\n[General]\n\tx=1\n".into());
        spread(&all, &here).unwrap();
        fs::create_dir_all(here.join("00:00:00:00:00:01/cache")).unwrap();
        fs::write(here.join("00:00:00:00:00:01/cache/nearby"), "x").unwrap();
        save(&work, &gather(&here)).unwrap();
        assert_eq!(load(&work), all);
        spread(&load(&work), &there).unwrap();
        assert_eq!(gather(&there), all);
        fs::remove_dir_all(&work).unwrap();
        assert!(load(&work).is_empty());
        assert!(parse_pairings("\tlost\n../up\n\tx\n/etc/passwd\n\tx\n\n\tx\n").is_empty());
    }
}
