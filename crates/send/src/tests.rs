use std::sync::atomic::AtomicU32;

use super::*;

struct Card(PathBuf);

impl Card {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let card = Self(std::env::temp_dir().join(format!("ramp-send-{}-{n}", std::process::id())));
        fs::create_dir_all(card.0.join("Roms/GB")).unwrap();
        card
    }

    /// Every file, without the folders.
    fn files(&self) -> Vec<String> {
        fn walk(folder: &Path, out: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(folder).unwrap().flatten() {
                if entry.path().is_dir() { walk(&entry.path(), out) } else { out.push(entry.path()) }
            }
        }
        let mut out = Vec::new();
        walk(&self.0, &mut out);
        let mut out: Vec<_> =
            out.iter().map(|p| p.strip_prefix(&self.0).unwrap().to_string_lossy().into_owned()).collect();
        out.sort();
        out
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ask(server: &Server, line: &str, code: &str, length: usize, body: &[u8]) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
    write!(stream, "{line} HTTP/1.1\r\nHost: x\r\nX-Code: {code}\r\nContent-Length: {length}\r\n\r\n").unwrap();
    // It may hang up early on something it doesn't want.
    let _ = stream.write_all(body);
    let _ = stream.shutdown(Shutdown::Write);
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    let (head, body) = reply.split_once("\r\n\r\n").unwrap();
    (head.split(' ').nth(1).unwrap().parse().unwrap(), body.to_owned())
}

fn send(server: &Server, to: &str, name: &str, body: &[u8]) -> u16 {
    ask(server, &format!("POST /file?to={to}&name={name}"), server.code(), body.len(), body).0
}

#[test]
fn a_game_arrives_whole() {
    let card = Card::new();
    let server = Server::start(&card.0, &[0], ui::CONSOLES.iter().collect()).unwrap();
    let game: Vec<u8> = (0..3_000_000u32).map(|n| (n * 7 + n / 256) as u8).collect();
    assert_eq!(send(&server, "GB", "Big%20Game.gb", &game), 200);
    assert_eq!(send(&server, "GB", "Big%20Game.png", b"art"), 200);
    assert_eq!(send(&server, "GB", "empty.gb", b""), 200);
    assert!(fs::read(card.0.join("Roms/GB/Big Game.gb")).unwrap() == game);
    assert_eq!(card.files(), ["Roms/GB/Big Game.gb", "Roms/GB/Imgs/Big Game.png", "Roms/GB/empty.gb"]);
    assert_eq!(server.progress(), Progress { received: 3, ..Progress::default() });
    assert!(server.busy());
}

#[test]
fn the_page_lists_the_consoles() {
    let card = Card::new();
    let server = Server::start(&card.0, &[0], ui::CONSOLES.iter().collect()).unwrap();
    let (status, page) = ask(&server, "GET /", "", 0, b"");
    assert_eq!(status, 200);
    assert!(page.contains(r#"<option value="GB">Game Boy</option>"#) && !page.contains("{{"));
    assert!(!page.contains(server.code()));
    assert_eq!(ask(&server, "GET /Saves/Yinz/wifi.conf", server.code(), 0, b"").0, 404);
    assert_eq!(ask(&server, "DELETE /", server.code(), 0, b"").0, 405);
}

#[test]
fn nothing_is_replaced_or_put_elsewhere() {
    let card = Card::new();
    fs::write(card.0.join("Roms/GB/old.gb"), "old").unwrap();
    let server = Server::start(&card.0, &[0], ui::CONSOLES.iter().collect()).unwrap();
    assert_eq!(send(&server, "GB", "old.gb", &[1; 500_000]), 409);
    assert_eq!(ask(&server, "POST /room?to=GB&name=old.gb&size=5", server.code(), 0, b"").0, 409);
    assert_eq!(ask(&server, "POST /room?to=GB&name=new.gb&size=5", server.code(), 0, b"").0, 200);
    for (to, name) in [("GB", "..%2Fa.gb"), ("GB", "%2Fa.gb"), ("..", "a.gb"), ("GB", "a.sh"), ("GB", "%00.gb")] {
        assert_eq!(send(&server, to, name, b"x"), 400, "{to} {name}");
    }
    assert_eq!(card.files(), ["Roms/GB/old.gb"]);
    assert_eq!(fs::read(card.0.join("Roms/GB/old.gb")).unwrap(), b"old");
}

#[test]
fn too_much_is_refused_before_it_is_sent() {
    let card = Card::new();
    let server = Server::start(&card.0, &[0], ui::CONSOLES.iter().collect()).unwrap();
    let ask = |size: u64| ask(&server, &format!("POST /room?to=PS&name=a.chd&size={size}"), server.code(), 0, b"").0;
    assert_eq!(ask(1 << 32), 413);
    assert_eq!(ask(1000), 200);
    let free = place::free(&card.0).unwrap();
    if free < u64::from(u32::MAX) {
        assert_eq!(ask(free), 507);
    }
}

#[test]
fn ten_wrong_codes_close_it() {
    let card = Card::new();
    let server = Server::start(&card.0, &[0], ui::CONSOLES.iter().collect()).unwrap();
    let wrong = if server.code() == "000000" { "000001" } else { "000000" };
    for n in 1..=10 {
        let status = ask(&server, "POST /file?to=GB&name=a.gb", wrong, 1, b"x").0;
        assert_eq!(status, if n < 10 { 401 } else { 403 });
        assert_eq!(server.progress().closed, n == 10);
    }
    assert_eq!(send(&server, "GB", "a.gb", b"x"), 403, "the right code no longer helps");
    assert!(card.files().is_empty());
}

#[test]
fn a_dropped_connection_leaves_nothing() {
    let card = Card::new();
    fs::write(card.0.join("Roms/GB/.sending-1-1"), "from before").unwrap();
    let server = Server::start(&card.0, &[0], ui::CONSOLES.iter().collect()).unwrap();
    assert!(card.files().is_empty(), "cleaned at the start");
    let (status, _) = ask(&server, "POST /file?to=GB&name=a.gb", server.code(), 1000, &[1; 500]);
    assert_eq!(status, 500);
    assert!(card.files().is_empty());
    assert_eq!(server.progress(), Progress::default());

    // Closed in the middle of a file.
    let mut stream = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
    let code = server.code();
    write!(stream, "POST /file?to=GB&name=a.gb HTTP/1.1\r\nX-Code: {code}\r\nContent-Length: 1000\r\n\r\nhalf")
        .unwrap();
    while server.progress().arriving.is_none() {
        sleep(Duration::from_millis(5));
    }
    assert_eq!(server.progress().arriving, Some(("a.gb".into(), 0)));
    drop(server);
    stream.write_all(b"more").unwrap();
    let _ = stream.read_to_string(&mut String::new());
    assert!(card.files().is_empty());
}
