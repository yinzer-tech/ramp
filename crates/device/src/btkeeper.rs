//! `yinz bluetooth CARD` runs for as long as Bluetooth is on, like `yinz wifi`. It
//! starts the handheld's own programs, pairs and connects what the menu asks for,
//! calls saved devices, and keeps the pairings on the card.

use std::collections::{BTreeSet, VecDeque};
use std::ffi::CString;
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::sleep;
use std::time::{Duration, Instant};
use std::{fs, ptr};

use crate::bluetooth::{self, Device, Info, Kind, REPORT, Radio, Report, SOUND, SOUND_SETTINGS, Standing};
use crate::{Miyoo, keeper, wifi};

pub const NAME: &str = "bluetooth";
const SOCKET: &str = "/tmp/yinz/bluetooth.socket";
/// Where BlueZ keeps pairings. On stock a link to the handheld's own storage.
const STORAGE: &str = "/var/lib/bluetooth";
const SERVICE: &str = "/etc/init.d/S40bluetooth";
/// Between looks at how things are, with the screen open and otherwise.
const LOOK: Duration = Duration::from_millis(1500);
const REST: Duration = Duration::from_secs(5);
/// How often a saved device is called. After that it has to call us.
const CALLS: usize = 3;

/// Turn Bluetooth on. Returns at once; it takes some seconds.
pub fn start(card: &Path) {
    stop();
    keeper::launch(NAME, card);
}

pub fn stop() {
    if !keeper::running(NAME) {
        return;
    }
    // Says goodbye to what is connected, which just ending the programs doesn't.
    output(Command::new("bluetoothctl").args(["power", "off"]), 3);
    service("stop");
    keeper::halt(NAME);
    let _ = fs::remove_file(REPORT);
    Miyoo::bluetooth_off();
}

/// Tell the keeper something. It may not be listening yet.
fn tell(what: &str) {
    let sent = UnixDatagram::unbound().and_then(|s| s.send_to(what.as_bytes(), SOCKET));
    if let Err(e) = sent {
        eprintln!("Bluetooth isn't listening: {e}");
    }
}

/// Someone is looking at the list: look for devices. Call again every few seconds.
pub fn look() {
    if Report::read().radio == Radio::On {
        tell("look");
    }
}

/// Pair if needed, then connect.
pub fn connect(address: &str) {
    tell(&format!("connect {address}"));
}

pub fn disconnect(address: &str) {
    tell(&format!("disconnect {address}"));
}

pub fn forget(address: &str) {
    tell(&format!("forget {address}"));
}

/// How loud the headphones are, 0 to 20. Does nothing without any.
pub(crate) fn set_volume(level: u8) {
    if let Some(control) = volume_control() {
        let (control, loudness) = (format!("numid={control}"), format!("{}%", u32::from(level.min(20)) * 5));
        output(amixer().args(["-q", "cset", &control, &loudness]), 2);
    }
}

fn amixer() -> Command {
    let mut amixer = Command::new("amixer");
    amixer.args(["-D", "yinz"]).env(SOUND_SETTINGS.0, SOUND_SETTINGS.1);
    amixer
}

/// It is there once sound can go to the headphones.
fn volume_control() -> Option<u32> {
    bluetooth::volume_control(&output(amixer().arg("controls"), 2)?)
}

/// Run a program and return what it said, or None if it couldn't be run or took
/// too long. Only for those that say little.
fn output(command: &mut Command, seconds: u64) -> Option<String> {
    let spawned = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    let mut child = spawned.inspect_err(|e| eprintln!("Can't run {:?}: {e}", command.get_program())).ok()?;
    let end = Instant::now() + Duration::from_secs(seconds);
    while matches!(child.try_wait(), Ok(None)) {
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        sleep(Duration::from_millis(10));
    }
    let mut said = Vec::new();
    child.stdout.take()?.read_to_end(&mut said).ok()?;
    Some(String::from_utf8_lossy(&said).into_owned())
}

fn ctl(args: &[&str], seconds: u64) -> String {
    output(Command::new("bluetoothctl").args(args), seconds).unwrap_or_default()
}

/// The handheld's own script, which starts bluetoothd in the background. That
/// would keep a pipe open, so nothing is read from it.
fn service(how: &str) {
    let status =
        Command::new(SERVICE).arg(how).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    if let Err(e) = status {
        eprintln!("Can't run {SERVICE}: {e}");
    }
}

/// What the loop and the thread that connects both know.
#[derive(Default)]
struct Shared {
    /// What is being connected because someone asked.
    connecting: Option<String>,
    failed: BTreeSet<String>,
    /// Saved devices that are still to be called.
    waiting: VecDeque<String>,
    /// Someone is looking at the list, until then.
    looking: Option<Instant>,
    /// Something changed: look at how things are now.
    changed: bool,
}

impl Shared {
    fn looking(&self) -> bool {
        self.looking.is_some_and(|until| Instant::now() < until)
    }
}

/// A thread that stopped halfway leaves nothing in it that could be wrong.
fn open(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

/// Runs until it is stopped.
pub fn run(card: &Path) -> io::Result<()> {
    publish(&Report::default())?;
    let result = keep(card);
    publish(&Report { radio: Radio::Failed, devices: Vec::new() })?;
    result
}

fn publish(report: &Report) -> io::Result<()> {
    let temp = format!("{REPORT}.new");
    fs::write(&temp, report.write())?;
    fs::rename(temp, REPORT)
}

fn keep(card: &Path) -> io::Result<()> {
    // Stock may have started its own.
    service("stop");
    let _ = Command::new("killall").args(["-q", "bluealsa"]).stderr(Stdio::null()).status();
    let storage = cover()?;
    let mut kept = bluetooth::load(card);
    bluetooth::spread(&kept, &storage)?;
    fs::write(SOUND, bluetooth::sound_settings(None))?;

    let start = Instant::now();
    Miyoo::bluetooth_on()?;
    println!("Bluetooth: the radio is there after {} ms", start.elapsed().as_millis());
    service("start");
    wait_for("bluetoothd didn't start", || ctl(&["show"], 2).contains("Powered: "))?;
    wait_for("the radio didn't go on", || {
        ctl(&["power", "on"], 5);
        ctl(&["show"], 2).contains("Powered: yes")
    })?;
    // Or a pairing isn't kept.
    ctl(&["pairable", "on"], 5);
    println!("Bluetooth: on. For controllers the kernel has: {}", controllers());

    let _ = fs::remove_file(SOCKET);
    let socket = UnixDatagram::bind(SOCKET)?;
    socket.set_read_timeout(Some(Duration::from_millis(250)))?;
    let saved: Vec<String> = nearby().into_iter().filter(|(_, _, i)| i.paired).map(|(address, ..)| address).collect();
    let waiting = (0..CALLS).flat_map(|_| saved.clone()).collect();
    let shared = Arc::new(Mutex::new(Shared { waiting, ..Shared::default() }));
    let (ask, asked) = channel();
    let with = shared.clone();
    std::thread::spawn(move || connector(&with, &asked));

    let mut bluealsa: Option<Child> = None;
    let mut scan: Option<Child> = None;
    let mut look_at = Instant::now();
    let mut sound = Sound::default();
    let mut report = Report::default();
    loop {
        if keeper::ended(&mut bluealsa, "bluealsa") {
            bluealsa = Some(Command::new("bluealsa").args(["-p", "a2dp-source"]).stdin(Stdio::null()).spawn()?);
        }
        let mut message = [0; 64];
        if let Ok(length) = socket.recv(&mut message) {
            let message = String::from_utf8_lossy(&message[..length]).into_owned();
            if message == "look" {
                let mut shared = open(&shared);
                shared.changed |= !shared.looking();
                shared.looking = Some(Instant::now() + Duration::from_secs(4));
            } else {
                let _ = ask.send(message);
            }
        }
        let (looking, connecting, changed) = {
            let mut shared = open(&shared);
            (shared.looking(), shared.connecting.is_some(), std::mem::take(&mut shared.changed))
        };
        // Looking around gets in the way of connecting, and of sound.
        if !looking || connecting {
            if let Some(mut scan) = scan.take() {
                let _ = scan.kill();
                let _ = scan.wait();
            }
        } else if scan.as_mut().is_none_or(|s| !matches!(s.try_wait(), Ok(None))) {
            // It looks for as long as this runs.
            let mut command = Command::new("bluetoothctl");
            command.args(["--timeout", "20", "scan", "on"]);
            scan = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok();
        }
        if !changed && Instant::now() < look_at {
            continue;
        }

        Miyoo::bluetooth_works()?;
        let found = nearby();
        sound.follow(&found)?;
        look_at = Instant::now() + if looking || connecting || sound.pending.is_some() { LOOK } else { REST };
        let new = Report { radio: Radio::On, devices: list(found, &open(&shared), sound.ready.as_deref()) };
        if new != report {
            publish(&new)?;
            report = new;
        }
        let now = bluetooth::gather(&storage);
        if now != kept {
            bluetooth::save(card, &now)?;
            kept = now;
        }
    }
}

/// Headphones that sound can go to.
#[derive(Default)]
struct Sound {
    ready: Option<String>,
    /// Connected, since when, but not ready: the way for sound comes a moment later.
    pending: Option<(String, Instant)>,
}

impl Sound {
    fn follow(&mut self, found: &[Found]) -> io::Result<()> {
        let linked = |(_, _, i): &&Found| i.paired && i.connected && i.kind == Some(Kind::Headphones);
        // The ones in use stay in use if others connect.
        let in_use = found.iter().filter(linked).find(|f| Some(&f.0) == self.ready.as_ref());
        let now = in_use.or_else(|| found.iter().find(linked)).map(|f| f.0.clone());
        if now == self.ready {
            self.pending = None;
            return Ok(());
        }
        if let Some(address) = &now {
            let since = self.pending.take().filter(|(who, _)| who == address).map_or_else(Instant::now, |(_, at)| at);
            let patient = since.elapsed() < Duration::from_secs(10);
            if volume_control().is_none() && patient {
                self.pending = Some((address.clone(), since));
                return Ok(());
            }
            println!("Bluetooth: headphones are ready{}", if patient { "" } else { ", but have no volume" });
        } else {
            println!("Bluetooth: the headphones are gone");
        }
        fs::write(SOUND, bluetooth::sound_settings(now.as_deref()))?;
        (self.ready, self.pending) = (now, None);
        Ok(())
    }
}

/// An address, a name and what is known about it.
type Found = (String, String, Info);

/// Everything BlueZ knows: what is saved, and what it noticed just now.
fn nearby() -> Vec<Found> {
    let devices = bluetooth::parse_devices(&ctl(&["devices"], 5));
    let info = |(address, name): (String, String)| {
        let info = bluetooth::parse_info(&ctl(&["info", &address], 5));
        (address, name, info)
    };
    devices.into_iter().map(info).collect()
}

/// What to show: connected ones, then saved ones, then the rest by name.
fn list(found: Vec<Found>, shared: &Shared, ready: Option<&str>) -> Vec<Device> {
    let device = |(address, name, info): Found| {
        let kind = info.kind.or(info.paired.then_some(Kind::Unknown))?;
        let standing = if shared.connecting.as_ref() == Some(&address) {
            Standing::Connecting
        } else if info.paired && info.connected {
            let usable = kind != Kind::Headphones || ready == Some(&*address);
            if usable { Standing::Connected } else { Standing::Connecting }
        } else if shared.failed.contains(&address) {
            Standing::Failed
        } else if info.paired {
            Standing::Saved
        } else {
            Standing::New
        };
        Some((!info.connected, !info.paired, Device { address, name, kind, standing }))
    };
    let mut out: Vec<_> = found.into_iter().filter_map(device).collect();
    out.sort_by(|a, b| (a.0, a.1, &a.2.name, &a.2.address).cmp(&(b.0, b.1, &b.2.name, &b.2.address)));
    out.into_iter().map(|(_, _, device)| device).collect()
}

/// Does what was asked, one at a time as each can take a while, and otherwise calls
/// saved devices: those that were already on don't call by themselves.
fn connector(shared: &Mutex<Shared>, asked: &Receiver<String>) {
    let start = Instant::now();
    loop {
        match asked.recv_timeout(Duration::from_secs(2)) {
            Ok(message) => {
                if let Some((what, address)) = message.split_once(' ').filter(|(_, a)| bluetooth::is_address(a)) {
                    act(shared, what, address);
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                // They share a radio, and calling can keep Wi-Fi from joining.
                let wifi_first = keeper::running(wifi::NAME) && wifi::link().address.is_none();
                if open(shared).looking() || wifi_first && start.elapsed() < Duration::from_secs(20) {
                    continue;
                }
                let Some(address) = open(shared).waiting.pop_front() else { continue };
                let info = bluetooth::parse_info(&ctl(&["info", &address], 5));
                if info.paired && !info.connected {
                    ctl(&["connect", &address], 15);
                    open(shared).changed = true;
                }
            }
        }
    }
}

fn act(shared: &Mutex<Shared>, what: &str, address: &str) {
    {
        let mut shared = open(shared);
        shared.waiting.retain(|a| a != address);
        shared.failed.remove(address);
        if what == "connect" {
            shared.connecting = Some(address.to_owned());
            shared.changed = true;
        }
    }
    let mut failed = false;
    match what {
        "connect" => {
            failed = !pair_and_connect(address);
            println!("Bluetooth: connecting {}", if failed { "failed" } else { "worked" });
        }
        "disconnect" => drop(ctl(&["disconnect", address], 10)),
        "forget" => drop(ctl(&["remove", address], 10)),
        _ => {}
    }
    let mut shared = open(shared);
    if failed {
        shared.failed.insert(address.to_owned());
    }
    shared.connecting = None;
    shared.changed = true;
}

fn pair_and_connect(address: &str) -> bool {
    let info = || bluetooth::parse_info(&ctl(&["info", address], 5));
    // Its last line says what went wrong, without a name or address.
    let complain = |said: &str| println!("Bluetooth: {}", said.trim().lines().last().unwrap_or("no answer"));
    if !info().paired {
        let said = ctl(&["pair", address], 40);
        if !info().paired {
            complain(&said);
            return false;
        }
    }
    // So that it may connect by itself from now on.
    ctl(&["trust", address], 5);
    // Pairing alone leaves a link that soon drops.
    let said = ctl(&["connect", address], 30);
    let connected = info().connected;
    if !connected {
        complain(&said);
    }
    connected
}

fn wait_for(problem: &str, mut done: impl FnMut() -> bool) -> io::Result<()> {
    let start = Instant::now();
    while !done() {
        if start.elapsed() > Duration::from_secs(15) {
            return Err(io::Error::other(problem));
        }
        sleep(Duration::from_millis(200));
    }
    Ok(())
}

/// Put a folder in memory over the one where BlueZ keeps pairings, as that is on the
/// handheld's own storage. Only this program and those it starts see it, so it goes
/// when they do. Returns the folder.
fn cover() -> io::Result<PathBuf> {
    let storage = fs::read_link(STORAGE).unwrap_or_else(|_| STORAGE.into());
    let storage = Path::new(STORAGE).parent().expect("not the top").join(storage);
    // It may never have been made, and making it would be writing there.
    let over = storage.ancestors().find(|f| f.is_dir()).filter(|f| f.parent().is_some());
    let over = over.ok_or_else(|| io::Error::other(format!("nowhere to cover {}", storage.display())))?;
    let target = CString::new(over.as_os_str().as_bytes())?;
    let check = |result| if result == 0 { Ok(()) } else { Err(io::Error::last_os_error()) };
    // SAFETY: every pointer is to text that ends in a zero, or null where that is allowed.
    unsafe {
        check(libc::unshare(libc::CLONE_NEWNS))?;
        let private = libc::MS_REC | libc::MS_PRIVATE;
        check(libc::mount(c"none".as_ptr(), c"/".as_ptr(), ptr::null(), private, ptr::null()))?;
        check(libc::mount(c"tmpfs".as_ptr(), target.as_ptr(), c"tmpfs".as_ptr(), 0, c"mode=0700".as_ptr().cast()))?;
    }
    fs::create_dir_all(&storage)?;
    Ok(storage)
}

/// Which ways for controllers to work the kernel was built with, if it says.
fn controllers() -> String {
    let look = "zcat /proc/config.gz | grep -E '^CONFIG_(BT_HIDP|UHID|HID_SONY|HID_PLAYSTATION|HID_MICROSOFT|HID_NINTENDO|JOYSTICK_XPAD)='";
    let found = output(Command::new("sh").args(["-c", look]), 3).unwrap_or_default();
    if found.is_empty() { "nothing it tells of".into() } else { found.split_whitespace().collect::<Vec<_>>().join(" ") }
}
