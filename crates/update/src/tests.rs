use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::{fs, thread};

use sha2::{Digest, Sha256};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::names::{addresses, question};
use crate::web::newest;
use crate::*;

struct Card(PathBuf);

impl Card {
    /// With version 0.1.0-5 on it, and things that must not change.
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let card = Self(std::env::temp_dir().join(format!("ramp-update-{}-{n}", std::process::id())));
        for (file, text) in [
            ("Yinz/version", "0.1.0-5\n"),
            ("Yinz/start.sh", "old"),
            ("Yinz/arm64/gone", "old"),
            (".tmp_update/updater", "start"),
            ("miyoo355/app/MainUI", "before"),
            ("Roms/GB/a.gb", "game"),
            ("Saves/Games/GB/a.srm", "save"),
            ("Bios/b.bin", "bios"),
        ] {
            card.write(file, text);
        }
        card
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Every file, with what is in it.
    fn files(&self) -> Vec<(String, String)> {
        fn walk(folder: &Path, out: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(folder).unwrap().flatten() {
                if entry.path().is_dir() { walk(&entry.path(), out) } else { out.push(entry.path()) }
            }
        }
        let mut out = Vec::new();
        walk(&self.0, &mut out);
        let name = |p: &PathBuf| p.strip_prefix(&self.0).unwrap().to_string_lossy().into_owned();
        let mut out: Vec<_> =
            out.iter().map(|p| (name(p), String::from_utf8_lossy(&fs::read(p).unwrap()).into_owned())).collect();
        out.sort();
        out
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.0.join(file)).unwrap_or_else(|e| e.to_string())
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(io::Cursor::new(Vec::new()));
    for (name, data) in files {
        if name.ends_with('/') {
            zip.add_directory(*name, SimpleFileOptions::default()).unwrap();
        } else {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
    }
    zip.finish().unwrap().into_inner()
}

/// A new version, with two megabytes that don't get smaller.
fn new_version() -> Vec<u8> {
    let mut n = 1u32;
    let big: Vec<u8> = std::iter::repeat_with(|| {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (n >> 24) as u8
    })
    .take(2_000_000)
    .collect();
    zip(&[
        ("Yinz/start.sh", b"new"),
        ("Yinz/version", b"trial"),
        ("Yinz/arm64/yinz", &big),
        (".tmp_update/updater", b"start"),
        ("miyoo355/app/MainUI", b"after"),
        ("Roms/PSP/Imgs/", b""),
        ("Roms/GB/Imgs/", b""),
        ("Roms/GB/a.gb", b"not wanted"),
        ("Saves/x", b"not wanted"),
    ])
}

fn hash(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// A pretend GitHub. It hangs up after `most` bytes of a file, `breaks` times.
/// Returns its address and the first byte each request for the file asked for.
fn github(data: Vec<u8>, sha256: &str, breaks: u32, most: usize) -> (String, Arc<Mutex<Vec<usize>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let list = format!(
        r#"[{{"tag_name":"0.1.0-6","draft":false,"body":"Faster","assets":[{{"name":"ramp.zip","size":{},
        "browser_download_url":"{address}/go","digest":"sha256:{sha256}"}}]}}]"#,
        data.len()
    );
    let (at, log, mut breaks) = (address.clone(), asked.clone(), breaks);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
            let Some(first) = lines.next() else { continue };
            let mut from = 0;
            for line in lines.by_ref().take_while(|l| !l.is_empty()) {
                let line = line.to_ascii_lowercase();
                if let Some(range) = line.strip_prefix("range: bytes=") {
                    from = range.trim_end_matches('-').parse().unwrap();
                }
            }
            let end = "Connection: close\r\n\r\n";
            if first.contains("/list") {
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n{end}{list}", list.len());
            } else if first.contains("/go") {
                // GitHub sends everyone on to another server.
                let _ = write!(stream, "HTTP/1.1 302 Found\r\nLocation: {at}/file\r\nContent-Length: 0\r\n{end}");
            } else {
                log.lock().unwrap().push(from);
                let (part, size) = (&data[from..], data.len());
                let _ = write!(
                    stream,
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{size}\r\nContent-Length: {}\r\n{end}",
                    size - 1,
                    part.len()
                );
                let part = if breaks > 0 { &part[..most.min(part.len())] } else { part };
                breaks = breaks.saturating_sub(1);
                let _ = stream.write_all(part);
            }
        }
    });
    (format!("{address}/list"), asked)
}

#[test]
fn versions_have_an_order() {
    let versions = ["0.0.9", "0.1.0-5", "0.1.0-6", "0.1.0-10", "0.1.0", "v0.1.1-1", "0.2.0-1", "1.0.0"];
    assert!(versions.windows(2).all(|w| order(w[0]).unwrap() < order(w[1]).unwrap()));
    for not in ["", "trial", "0.1", "0.1.0.1", "0.1.0-", "0.1.0-rc1", "a.b.c"] {
        assert_eq!(order(not), None, "{not}");
    }
}

#[test]
fn only_a_newer_complete_release_is_offered() {
    let release = |tag: &str, draft: bool, name: &str, digest: &str| {
        format!(
            r#"{{"tag_name":"{tag}","draft":{draft},"prerelease":true,"body":null,"assets":[{{"name":"{name}",
            "size":5,"browser_download_url":"https://x/y","digest":{digest}}}]}}"#
        )
    };
    let good = r#""sha256:AB""#;
    let list = [
        release("0.1.0-5", false, "ramp.zip", good),
        release("0.1.0-7", false, "ramp.zip", good),
        release("0.1.0-9", true, "ramp.zip", good),
        release("0.1.0-10", false, "other.zip", good),
        release("0.1.0-11", false, "ramp.zip", "null"),
        release("nightly", false, "ramp.zip", good),
    ];
    let list = format!("[{}]", list.join(","));
    let found = |installed| newest(&list, installed).unwrap().map(|r| r.version);
    assert_eq!(found("0.1.0-5").as_deref(), Some("0.1.0-7"));
    assert_eq!(found("trial").as_deref(), Some("0.1.0-7"));
    assert_eq!(found("0.1.0-7"), None);
    assert_eq!(found("0.1.0"), None);
    assert!(newest("[]", "").unwrap().is_none());
    assert!(newest("{\"message\": \"slow down\"}", "").is_err());
}

#[test]
fn names_are_looked_up() {
    let asked = question(0x1234, "api.github.com").unwrap();
    assert_eq!(&asked[12..], b"\x03api\x06github\x03com\0\0\x01\0\x01");
    assert!(question(1, "a..b").is_none());
    let mut answer = asked.clone();
    (answer[2], answer[3], answer[7]) = (0x81, 0x80, 2);
    // Another name for it, then its address.
    answer.extend(b"\xC0\x0C\0\x05\0\x01\0\0\0\x3C\0\x02\xC0\x10");
    answer.extend(b"\xC0\x10\0\x01\0\x01\0\0\0\x3C\0\x04\x8C\x52\x79\x06");
    assert_eq!(addresses(&answer, &asked), Some(vec![Ipv4Addr::new(140, 82, 121, 6)]));
    // Cut short anywhere, it is refused and nothing worse.
    for n in 0..answer.len() {
        assert_eq!(addresses(&answer[..n], &asked), None);
    }
    for (at, value) in [(0, 0), (2, 0x01), (3, 0x83), (13, b'b')] {
        let mut wrong = answer.clone();
        wrong[at] = value;
        assert_eq!(addresses(&wrong, &asked), None, "{at}");
    }
}

#[test]
fn an_update_arrives_and_is_put_on_the_card() {
    let (card, data) = (Card::new(), new_version());
    // The connection breaks three times.
    let (address, asked) = github(data.clone(), &hash(&data), 3, 500_000);
    let web = Web::new(&address);
    let release = web.newer(&version(&card.0).unwrap()).unwrap().unwrap();
    assert_eq!((release.version.as_str(), release.notes.as_str()), ("0.1.0-6", "Faster"));
    let mut seen = 0;
    let file = fetch(&web, &card.0, &release, |n| {
        seen = n;
        true
    });
    let file = file.unwrap().unwrap();
    assert!(seen > 1_500_000);
    let asked = asked.lock().unwrap().clone();
    // It carried on, and didn't begin again.
    assert!(asked.len() == 4 && asked[0] == 0 && asked.windows(2).all(|w| w[0] < w[1]), "{asked:?}");

    let mut last = 0;
    install(&card.0, &file, &release.version, |n| last = n).unwrap();
    assert_eq!(last, 100);
    assert_eq!(version(&card.0).as_deref(), Some("0.1.0-6"));
    assert_eq!((card.read("Yinz/start.sh"), card.read("Yinz.old/start.sh")), ("new".into(), "old".into()));
    assert_eq!(card.read("Yinz/untried"), "0.1.0-6");
    assert_eq!(card.read("miyoo355/app/MainUI"), "after");
    assert!(!card.0.join("Yinz/arm64/gone").exists() && !card.0.join("Yinz.new").exists());
    assert!(card.0.join("Roms/PSP/Imgs").is_dir());
    assert_eq!(card.read("Roms/GB/a.gb"), "game");
    assert!(!card.0.join("Saves/x").exists());
    // Not confirmed by accident, before start.sh has seen it.
    confirm(&card.0);
    assert!(card.0.join("Yinz.old").exists());
    fs::rename(card.0.join("Yinz/untried"), card.0.join("Yinz/trying")).unwrap();
    confirm(&card.0);
    let left = card.files();
    assert!(!left.iter().any(|(n, _)| n.starts_with("Yinz.") || n.contains("trying") || n.contains("update/0")));
    assert!(web.newer(&version(&card.0).unwrap()).unwrap().is_none());
}

#[test]
fn a_damaged_download_is_not_used() {
    let (card, data) = (Card::new(), new_version());
    let (address, _) = github(data, &hash(b"something else"), 0, 0);
    let web = Web::new(&address);
    let before = card.files();
    let release = web.newer("0.1.0-5").unwrap().unwrap();
    assert_eq!(fetch(&web, &card.0, &release, |_| true).unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert_eq!(card.files(), before);
}

#[test]
fn a_stopped_download_carries_on_later() {
    let (card, data) = (Card::new(), new_version());
    card.write("Saves/Yinz/update/0.1.0-4.zip", "of another version");
    let (address, asked) = github(data.clone(), &hash(&data), 0, 0);
    let web = Web::new(&address);
    let release = web.newer("").unwrap().unwrap();
    assert!(fetch(&web, &card.0, &release, |n| n < 1_000_000).unwrap().is_none());
    assert!(!card.0.join("Saves/Yinz/update/0.1.0-4.zip").exists());
    assert!(fetch(&web, &card.0, &release, |_| true).unwrap().is_some());
    assert!(asked.lock().unwrap()[1] >= 1_000_000);
}

#[test]
fn something_else_is_not_installed() {
    let card = Card::new();
    let before = card.files();
    let file = card.0.with_extension("zip");
    let mut cut = new_version();
    cut.truncate(1_000_000);
    let mut changed = new_version();
    changed[1_000_000] ^= 1;
    for (why, data) in [
        ("no Yinz in it", zip(&[("readme", b"x")])),
        ("no start files", zip(&[("Yinz/start.sh", b"x")])),
        ("a way out", zip(&[("Yinz/start.sh", b"x"), ("../out", b"x")])),
        ("cut short", cut),
        ("one bit wrong", changed),
    ] {
        fs::write(&file, data).unwrap();
        assert!(install(&card.0, &file, "0.1.0-6", |_| {}).is_err(), "{why}");
        let after: Vec<_> = card.files().into_iter().filter(|(n, _)| !n.starts_with("Yinz.new/")).collect();
        assert_eq!(after, before, "{why}");
    }
    fs::remove_file(file).unwrap();
}

/// For test/update, which cuts the power during this.
#[test]
#[ignore = "needs a card"]
fn install_on_this_card() {
    let path = |name| PathBuf::from(std::env::var(name).unwrap());
    install(&path("YINZ_CARD"), &path("YINZ_ZIP"), "0.1.0-6", |_| {}).unwrap();
}

/// For test/update: the real GitHub, and the release that was there first.
#[test]
#[ignore = "needs the internet"]
fn a_real_release_arrives() {
    let card = Card::new();
    let web = Web::default();
    let release = web.newer("0.1.0-4").unwrap().unwrap();
    println!("{} of {} bytes", release.version, release.size);
    assert!(fetch(&web, &card.0, &release, |_| true).unwrap().is_some());
}
