//! `yinz wifi CARD` runs for as long as Wi-Fi is on, through the menu and games:
//! it powers the chip, runs wpa_supplicant and udhcpc, and sets the clock. It is
//! a program of its own because the menu comes and goes.

use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};
use std::{env, io};

use crate::wifi::{self, INTERFACE};
use crate::{Flip, clock};

const FOLDER: &str = "/tmp/yinz";
/// The keeper's process number. It leads a group with everything it started.
const RUNNING: &str = "/tmp/yinz/wifi.pid";
const DHCP: &str = "/tmp/yinz/dhcp.sh";
/// What udhcpc runs. The stock one may write to the handheld's own storage.
const DHCP_SCRIPT: &str = r#"#!/bin/sh
case "$1" in
deconfig) ifconfig "$interface" 0.0.0.0 ;;
bound | renew)
	ifconfig "$interface" "$ip" netmask "${subnet:-255.255.255.0}"
	for r in $router; do
		route add default gw "$r" dev "$interface" 2>/dev/null
		break
	done
	;;
esac
exit 0
"#;

/// Turn Wi-Fi on. Returns at once; it takes some seconds to join.
pub fn start(card: &Path) {
    stop_programs();
    let me = env::current_exe().unwrap_or_else(|_| "/proc/self/exe".into());
    match Command::new(me).arg("wifi").arg(card).current_dir("/").stdin(Stdio::null()).process_group(0).spawn() {
        Ok(mut keeper) => {
            if let Err(e) = fs::write(RUNNING, keeper.id().to_string()) {
                eprintln!("Can't note the Wi-Fi keeper: {e}");
            }
            // Or it stays behind as a zombie when it is stopped.
            std::thread::spawn(move || keeper.wait());
        }
        Err(e) => eprintln!("Can't turn on Wi-Fi: {e}"),
    }
}

/// Turn Wi-Fi off, and cut the power of its chip: that saves a fifth of the battery.
pub fn stop() {
    stop_programs();
    Flip::wifi_power(false);
}

fn stop_programs() {
    let Some(group) = fs::read_to_string(RUNNING).ok().and_then(|t| t.trim().parse::<libc::pid_t>().ok()) else {
        return;
    };
    let _ = fs::remove_file(RUNNING);
    if group <= 1 {
        return;
    }
    // SAFETY: only sends signals, to the group that `start` made.
    let signal = |signal| unsafe { libc::kill(-group, signal) } == 0;
    signal(libc::SIGTERM);
    let start = Instant::now();
    while signal(0) {
        if start.elapsed() > Duration::from_secs(1) {
            signal(libc::SIGKILL);
            break;
        }
        sleep(Duration::from_millis(20));
    }
}

/// Runs until it is stopped.
pub fn run(card: &Path) -> io::Result<()> {
    // Stock starts its own at boot, and two would fight over the chip.
    for name in ["wpa_supplicant", "dhcpcd", "udhcpc"] {
        let _ = Command::new("killall").args(["-q", name]).stderr(Stdio::null()).status();
    }
    Flip::wifi_power(true);
    let start = Instant::now();
    while !Path::new("/sys/class/net").join(INTERFACE).exists() {
        if start.elapsed() > Duration::from_secs(15) {
            return Err(io::Error::other(format!("{INTERFACE} didn't appear")));
        }
        sleep(Duration::from_millis(200));
    }
    println!("Wi-Fi: {INTERFACE} is there after {} ms", start.elapsed().as_millis());
    Flip::unblock_wifi();
    if !wifi::file(card).exists() {
        wifi::save(card, &[])?;
    }
    fs::create_dir_all(FOLDER)?;
    fs::write(DHCP, DHCP_SCRIPT)?;
    fs::set_permissions(DHCP, fs::Permissions::from_mode(0o755))?;
    // Names of networks end up in this, but no passwords.
    let log = File::create(card.join("Saves/Yinz/wifi.log"))?;

    let mut supplicant: Option<Child> = None;
    let mut dhcp: Option<Child> = None;
    // The network an address was asked for.
    let mut on: Option<Vec<u8>> = None;
    let mut had_address = false;
    let mut clock_at = Some(Instant::now());
    loop {
        if ended(&mut supplicant, "wpa_supplicant") {
            // A socket left behind can stop a new one from starting.
            let _ = fs::remove_dir_all(format!("{FOLDER}/wpa"));
            supplicant = Some(
                Command::new("wpa_supplicant")
                    .args(["-Dnl80211,wext", "-i", INTERFACE, "-c"])
                    .arg(wifi::file(card))
                    .stdin(Stdio::null())
                    .stdout(log.try_clone()?)
                    .stderr(log.try_clone()?)
                    .spawn()?,
            );
        }
        let link = wifi::link();
        let now_on = link.ssid.filter(|_| link.joined);
        if now_on != on {
            println!("Wi-Fi: {}", if now_on.is_some() { "joined a network" } else { "not on a network" });
            // An address belongs to the network it came from.
            if let Some(mut old) = dhcp.take() {
                let _ = old.kill();
                let _ = old.wait();
            }
            let _ = Command::new("ifconfig").args([INTERFACE, "0.0.0.0"]).status();
            on = now_on;
        }
        if on.is_some() && ended(&mut dhcp, "udhcpc") {
            dhcp = Some(
                Command::new("udhcpc")
                    .args(["-f", "-i", INTERFACE, "-s", DHCP, "-t", "5", "-T", "1", "-A", "2"])
                    .stdin(Stdio::null())
                    .stdout(log.try_clone()?)
                    .stderr(log.try_clone()?)
                    .spawn()?,
            );
        }
        if link.address.is_some() != had_address {
            had_address = !had_address;
            println!("Wi-Fi: {}", if had_address { "has an address" } else { "lost its address" });
        }
        if had_address && clock_at.is_some_and(|at| Instant::now() >= at) {
            clock_at = match clock::from_internet() {
                Ok(time) => {
                    set_clock(time);
                    None
                }
                Err(e) => {
                    println!("Wi-Fi: no time from the internet yet: {e}");
                    Some(Instant::now() + Duration::from_secs(60))
                }
            };
        }
        sleep(Duration::from_secs(1));
    }
}

fn set_clock(time: SystemTime) {
    match clock::set(time) {
        Ok(()) => println!("Wi-Fi: the clock is set"),
        Err(e) => eprintln!("Can't set the clock: {e}"),
    }
}

/// Is it time to start this program, for the first time or again?
fn ended(child: &mut Option<Child>, name: &str) -> bool {
    match child.as_mut().map(Child::try_wait) {
        None => true,
        Some(Ok(None)) => false,
        Some(ended) => {
            println!("Wi-Fi: {name} stopped: {ended:?}");
            sleep(Duration::from_secs(2));
            true
        }
    }
}
