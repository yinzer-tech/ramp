//! Wi-Fi with the handheld's own wpa_supplicant and udhcpc, and networks kept
//! on the card. This half needs no device: the file of networks, talking to
//! wpa_supplicant, and what the networks nearby mean. `keeper.rs` runs it.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io;
use std::net::Ipv4Addr;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use std::{fs, str};

/// In memory. The socket in it is wpa_supplicant's.
const SOCKETS: &str = "/tmp/yinz/wpa";
pub const INTERFACE: &str = "wlan0";
/// The keeper of it, as in `yinz wifi CARD`.
pub const NAME: &str = "wifi";

/// A network on the card.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    /// A network's name is bytes, not always text.
    pub ssid: Vec<u8>,
    /// None for an open network.
    pub password: Option<String>,
}

/// Can this be a password? WPA allows 8 to 63 plain characters.
pub fn is_password(text: &str) -> bool {
    (8..=63).contains(&text.len()) && text.bytes().all(|b| (b' '..=b'~').contains(&b))
}

pub fn file(card: &Path) -> PathBuf {
    card.join("Saves/Yinz/wifi.conf")
}

/// The networks on the card, the one joined last first.
pub fn load(card: &Path) -> Vec<Saved> {
    fs::read(file(card)).map(|bytes| parse_file(&String::from_utf8_lossy(&bytes))).unwrap_or_default()
}

pub fn save(card: &Path, networks: &[Saved]) -> io::Result<()> {
    let path = file(card);
    fs::create_dir_all(path.parent().expect("a file in a folder"))?;
    let temp = path.with_extension("tmp");
    let text = write_file(networks);
    let mut out = fs::File::create(&temp)?;
    io::Write::write_all(&mut out, text.as_bytes())?;
    out.sync_all()?;
    fs::rename(temp, path)
}

/// In wpa_supplicant's own format, which reads it straight from the card. Names
/// are in hex, so nothing in one can be taken for something else.
fn write_file(networks: &[Saved]) -> String {
    let mut out = format!("ctrl_interface={SOCKETS}\n");
    for (n, network) in networks.iter().enumerate() {
        let hex = network.ssid.iter().fold(String::new(), |mut hex, b| {
            let _ = write!(hex, "{b:02x}");
            hex
        });
        // wpa_supplicant takes a password up to the last quote on its line.
        let secret = match &network.password {
            Some(password) => format!("psk=\"{password}\""),
            None => "key_mgmt=NONE".into(),
        };
        let priority = networks.len() - n;
        let _ = write!(
            out,
            "\n# {}\nnetwork={{\n\tssid={hex}\n\t{secret}\n\tpriority={priority}\n}}\n",
            name(&network.ssid)
        );
    }
    out
}

fn parse_file(text: &str) -> Vec<Saved> {
    let mut out: Vec<Saved> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(hex) = line.strip_prefix("ssid=") {
            let byte = |pair: &[u8]| u8::from_str_radix(str::from_utf8(pair).ok()?, 16).ok();
            if let Some(ssid) = hex.as_bytes().chunks(2).map(byte).collect() {
                out.push(Saved { ssid, password: None });
            }
        } else if let Some(password) = line.strip_prefix("psk=\"").and_then(|p| p.strip_suffix('"'))
            && let Some(network) = out.last_mut()
        {
            network.password = Some(password.to_owned());
        }
    }
    out
}

/// A network's name to show: no line breaks or other surprises.
pub fn name(ssid: &[u8]) -> String {
    String::from_utf8_lossy(ssid).chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// Ask the running wpa_supplicant something. An error if it isn't running.
pub fn ask(command: &str) -> io::Result<String> {
    ask_at(&Path::new(SOCKETS).join(INTERFACE), command)
}

fn ask_at(socket: &Path, command: &str) -> io::Result<String> {
    /// Its answers go to a socket of ours, which must have a name.
    struct Ours(PathBuf);
    impl Drop for Ours {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let ours = Ours(std::env::temp_dir().join(format!("yinz-wpa-{}-{n}", std::process::id())));
    let _ = fs::remove_file(&ours.0);
    let link = UnixDatagram::bind(&ours.0)?;
    link.set_read_timeout(Some(Duration::from_millis(300)))?;
    link.set_write_timeout(Some(Duration::from_millis(300)))?;
    link.connect(socket)?;
    link.send(command.as_bytes())?;
    let mut answer = vec![0; 16 * 1024];
    let length = link.recv(&mut answer)?;
    Ok(String::from_utf8_lossy(&answer[..length]).into_owned())
}

/// How the connection is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Link {
    /// The network it is on, or is joining.
    pub ssid: Option<Vec<u8>>,
    /// The radio part is done. An address may still be to come.
    pub joined: bool,
    pub address: Option<Ipv4Addr>,
    /// Busy proving the password. Looking around now would get in the way.
    pub joining: bool,
}

pub fn link() -> Link {
    ask("STATUS").map(|text| parse_status(&text)).unwrap_or_default()
}

fn parse_status(text: &str) -> Link {
    let value = |name: &str| text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix('='));
    let state = value("wpa_state").unwrap_or_default();
    let joined = state == "COMPLETED";
    let joining =
        matches!(state, "AUTHENTICATING" | "ASSOCIATING" | "ASSOCIATED" | "4WAY_HANDSHAKE" | "GROUP_HANDSHAKE");
    Link {
        ssid: value("ssid").filter(|_| joined || joining).map(unescape),
        joined,
        address: value("ip_address").filter(|_| joined).and_then(|a| a.parse().ok()),
        joining,
    }
}

/// wpa_supplicant writes names as C would: \" \\ \n and \xf0 for a byte.
fn unescape(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((&first, more)) = rest.split_first() {
        rest = more;
        if first != b'\\' {
            out.push(first);
            continue;
        }
        let Some((&kind, more)) = rest.split_first() else { break };
        rest = more;
        match kind {
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'e' => out.push(0x1b),
            b'x' => {
                let byte = rest.get(..2).and_then(|h| u8::from_str_radix(str::from_utf8(h).ok()?, 16).ok());
                if let Some(byte) = byte {
                    out.push(byte);
                    rest = &rest[2..];
                }
            }
            other => out.push(other),
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Standing {
    /// In range, never joined.
    New,
    /// It needs more than a password, or only WPA3.
    Unsupported,
    Saved,
    /// On the card but not in range.
    Away,
    Joining,
    Joined,
    /// Joining failed, which is nearly always the password.
    Refused,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    pub ssid: Vec<u8>,
    pub locked: bool,
    pub standing: Standing,
}

/// The networks to list: the one in use, then those in range from strong to
/// weak, then the rest of the card's.
pub fn networks(saved: &[Saved], link: &Link) -> Vec<Network> {
    let results = ask("SCAN_RESULTS").unwrap_or_default();
    let known = ask("LIST_NETWORKS").unwrap_or_default();
    list(saved, link, &results, &known)
}

fn list(saved: &[Saved], link: &Link, results: &str, known: &str) -> Vec<Network> {
    // Lines are: number, name, address, flags.
    let refused: Vec<Vec<u8>> = known
        .lines()
        .skip(1)
        .filter(|l| l.contains("[TEMP-DISABLED]"))
        .filter_map(|l| l.split('\t').nth(1).map(unescape))
        .collect();
    // Lines are: address, frequency, signal, flags, name. A network can have
    // many senders; the strongest counts.
    let mut strongest: BTreeMap<Vec<u8>, (i32, &str)> = BTreeMap::new();
    for line in results.lines().skip(1) {
        let parts: Vec<&str> = line.splitn(5, '\t').collect();
        let [_, _, signal, flags, ssid] = parts[..] else { continue };
        let ssid = unescape(ssid);
        // One that hides its name has none, or only zeros.
        if ssid.iter().all(|b| *b == 0) {
            continue;
        }
        let signal = signal.parse().unwrap_or(-100);
        let best = strongest.entry(ssid).or_insert((signal, flags));
        if signal > best.0 {
            *best = (signal, flags);
        }
    }
    let standing = |ssid: &[u8], otherwise| {
        if link.ssid.as_deref() == Some(ssid) && link.joined {
            Standing::Joined
        } else if refused.iter().any(|r| r == ssid) {
            Standing::Refused
        } else if link.ssid.as_deref() == Some(ssid) {
            Standing::Joining
        } else {
            otherwise
        }
    };
    let mut near: Vec<(i32, Network)> = strongest
        .into_iter()
        .map(|(ssid, (signal, flags))| {
            let open = !["WPA", "RSN", "WEP", "SAE", "OWE"].iter().any(|f| flags.contains(f));
            let otherwise = if saved.iter().any(|s| s.ssid == ssid) {
                Standing::Saved
            } else if open || flags.contains("PSK") {
                Standing::New
            } else {
                Standing::Unsupported
            };
            (signal, Network { standing: standing(&ssid, otherwise), locked: !open, ssid })
        })
        .collect();
    near.sort_by_key(|(signal, n)| (n.standing != Standing::Joined, -signal));
    let mut out: Vec<Network> = near.into_iter().map(|(_, n)| n).collect();
    for s in saved {
        if !out.iter().any(|n| n.ssid == s.ssid) {
            out.push(Network {
                standing: standing(&s.ssid, Standing::Away),
                locked: s.password.is_some(),
                ssid: s.ssid.clone(),
            });
        }
    }
    out.sort_by_key(|n| n.standing != Standing::Joined);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_passwords_survive_the_file() {
        let network = |ssid: &str, password: Option<&str>| Saved {
            ssid: ssid.as_bytes().to_vec(),
            password: password.map(str::to_owned),
        };
        let mut all = vec![
            network("Home", Some("pierogies")),
            network(r#"The "Best" Wi-Fi \ here"#, Some(r#" "quoted" \#psk="}"#)),
            network("Café ☕ 🌉", Some("        ")),
            network("}\nnetwork={\n\tssid=00", None),
        ];
        all.push(Saved { ssid: vec![0xff, 0, 0x7f], password: None });
        let text = write_file(&all);
        assert_eq!(parse_file(&text), all);
        assert_eq!(text.lines().filter(|l| l.starts_with("network=")).count(), all.len());
        assert!(parse_file("nonsense\npsk=\"x\"\nssid=zz\nssid=é").is_empty());
    }

    #[test]
    fn passwords_are_checked() {
        for good in ["12345678", "a b\"c\\d#e", &"x".repeat(63)] {
            assert!(is_password(good), "{good}");
        }
        for bad in ["1234567", "pass\nword", "pässword", &"x".repeat(64)] {
            assert!(!is_password(bad), "{bad}");
        }
    }

    #[test]
    fn reads_how_it_is_doing() {
        let text = "bssid=02:00:00:00:01:00\nfreq=2437\nssid=Caf\\xc3\\xa9 \\\"1\\\"\nid=0\nmode=station\n\
                    wpa_state=COMPLETED\nip_address=192.168.1.23\naddress=02:00:00:00:00:00\n";
        let link = parse_status(text);
        assert_eq!(link.ssid.as_deref(), Some("Café \"1\"".as_bytes()));
        assert!(link.joined && !link.joining);
        assert_eq!(link.address, Some(Ipv4Addr::new(192, 168, 1, 23)));
        assert!(parse_status("wpa_state=4WAY_HANDSHAKE\nssid=Home\n").joining);
        assert_eq!(parse_status("wpa_state=SCANNING\naddress=02:00:00:00:00:00\n"), Link::default());
        assert_eq!(unescape(r"a\\b\"), b"a\\b");
        assert_eq!(unescape(r"\xzz\x1"), b"zz1");
    }

    #[test]
    fn lists_what_is_near() {
        let saved = [
            Saved { ssid: b"Home".to_vec(), password: Some("pierogies".into()) },
            Saved { ssid: b"Cabin".to_vec(), password: Some("pierogies".into()) },
            Saved { ssid: b"Work".to_vec(), password: Some("wrong password".into()) },
        ];
        let results = "bssid / frequency / signal level / flags / ssid\n\
            02:00:00:00:00:01\t2437\t-80\t[WPA2-PSK-CCMP][ESS]\tHome\n\
            02:00:00:00:00:02\t5180\t-55\t[WPA2-PSK-CCMP][ESS]\tHome\n\
            02:00:00:00:00:03\t2412\t-40\t[ESS]\tCoffee \\xe2\\x98\\x95\n\
            02:00:00:00:00:04\t2412\t-50\t[WPA2-EAP-CCMP][ESS]\tOffice\n\
            02:00:00:00:00:05\t2412\t-45\t[WPA2-PSK-CCMP][ESS]\tWork\n\
            02:00:00:00:00:06\t2412\t-30\t[WPA2-PSK-CCMP][ESS]\t\n\
            02:00:00:00:00:07\t2412\t-31\t[WPA2-PSK-CCMP][ESS]\t\\x00\\x00\n\
            02:00:00:00:00:08\t2412\t-70\t[WPA2-SAE-CCMP][ESS]\tNew\n\
            02:00:00:00:00:09\t2412\t-71\t[WPA2-PSK+SAE-CCMP][ESS]\tMixed\n";
        let known = "network id / ssid / bssid / flags\n0\tHome\tany\t[CURRENT]\n1\tCabin\tany\t\n\
            2\tWork\tany\t[TEMP-DISABLED]\n";
        let link = Link { ssid: Some(b"Home".to_vec()), joined: true, ..Link::default() };
        let out: Vec<_> =
            list(&saved, &link, results, known).into_iter().map(|n| (name(&n.ssid), n.locked, n.standing)).collect();
        let want = [
            ("Home", true, Standing::Joined),
            ("Coffee ☕", false, Standing::New),
            ("Work", true, Standing::Refused),
            ("Office", true, Standing::Unsupported),
            ("New", true, Standing::Unsupported),
            ("Mixed", true, Standing::New),
            ("Cabin", true, Standing::Away),
        ];
        assert_eq!(out, want.map(|(n, l, s)| (n.to_owned(), l, s)));
        assert!(list(&[], &Link::default(), "", "").is_empty());
    }

    #[test]
    fn talks_to_a_socket() {
        let path = std::env::temp_dir().join(format!("yinz-test-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        assert!(ask_at(&path, "PING").is_err(), "nobody there");
        let server = UnixDatagram::bind(&path).unwrap();
        let answering = std::thread::spawn(move || {
            let mut question = [0; 64];
            let (n, from) = server.recv_from(&mut question).unwrap();
            assert_eq!(&question[..n], b"PING");
            server.send_to(b"PONG\n", from.as_pathname().unwrap()).unwrap();
            server
        });
        assert_eq!(ask_at(&path, "PING").unwrap(), "PONG\n");
        let _server = answering.join().unwrap();
        assert!(ask_at(&path, "PING").is_err(), "no answer is given up on");
        fs::remove_file(path).unwrap();
    }
}
