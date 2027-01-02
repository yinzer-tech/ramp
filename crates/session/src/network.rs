//! Wi-Fi, Bluetooth and Send Games for the menu: what its screens show, and what they ask for.

use std::path::{Path, PathBuf};

use device::bluetooth::{self, Report};
use device::wifi::{self, Saved};
use device::{Miyoo, btkeeper, keeper};
use send::Server;
use ui::{DeviceKind, Link, Online, Radio, Sending, Settings, Standing, Watching};

use crate::game;
use crate::updater::Updater;

/// Between looks around for networks.
const SCAN_MS: u64 = 10_000;
/// Port 80 needs no number after the address.
const PORTS: [u16; 2] = [80, 8080];

pub struct Network {
    card: PathBuf,
    scanned_at: Option<u64>,
    server: Option<Server>,
    updater: Option<Updater>,
}

impl Network {
    pub fn new(card: &Path) -> Self {
        Self { card: card.to_owned(), scanned_at: None, server: None, updater: None }
    }

    /// What the open screen needs to know. Send Games runs only while its screen
    /// is open.
    pub fn look(&mut self, watching: Watching, ms: u64) -> Online {
        if watching != Watching::Sending {
            self.server = None;
        }
        if watching != Watching::Update && !self.installing() {
            self.updater = None;
        }
        match watching {
            Watching::Nothing => Online::default(),
            Watching::Networks => {
                let link = wifi::link();
                if !link.joining && self.scanned_at.is_none_or(|at| ms >= at + SCAN_MS) && wifi::ask("SCAN").is_ok() {
                    self.scanned_at = Some(ms);
                }
                let networks = wifi::networks(&wifi::load(&self.card), &link);
                Online { networks: networks.into_iter().map(shown).collect(), ..Online::default() }
            }
            Watching::Devices => {
                btkeeper::look();
                let report = Report::read();
                let radio = match report.radio {
                    bluetooth::Radio::Starting => Radio::Starting,
                    bluetooth::Radio::On => Radio::On,
                    bluetooth::Radio::Failed => Radio::Failed,
                };
                Online { radio, devices: report.devices.into_iter().map(device).collect(), ..Online::default() }
            }
            Watching::Sending => self.sending(),
            Watching::Update => {
                if self.updater.is_none() && wifi::link().address.is_some() {
                    self.updater = Some(Updater::start(&self.card));
                }
                let update = self.updater.as_ref().map(Updater::at).unwrap_or_default();
                Online { update, ..Online::default() }
            }
        }
    }

    fn sending(&mut self) -> Online {
        if self.server.is_none() {
            self.server = Server::start(&self.card, &PORTS, game::consoles(&self.card))
                .inspect_err(|e| eprintln!("Can't start Send Games: {e}"))
                .ok();
        }
        let Some(server) = &self.server else { return Online::default() };
        let progress = server.progress();
        let sending = match wifi::link().address {
            _ if progress.closed => Sending::Closed,
            None => Sending::Waiting,
            Some(address) => {
                let port = if server.port() == 80 { String::new() } else { format!(":{}", server.port()) };
                Sending::Ready { address: format!("http://{address}{port}"), code: server.code().to_owned() }
            }
        };
        Online { sending, received: progress.received, arriving: progress.arriving, ..Online::default() }
    }

    /// Get the update that was found, or else look again.
    pub fn update(&mut self) {
        if !self.updater.as_ref().is_some_and(Updater::go) {
            self.updater = None;
        }
    }

    fn installing(&self) -> bool {
        self.updater.as_ref().is_some_and(Updater::installing)
    }

    /// The card is being written to: not a good time to sleep.
    pub fn busy(&self) -> bool {
        self.server.as_ref().is_some_and(Server::busy) || self.installing()
    }

    /// Join a network now, and first from then on. Without a password it is an
    /// open one, or keeps the one it has.
    pub fn join(&mut self, ssid: Vec<u8>, password: Option<String>) {
        let mut saved = wifi::load(&self.card);
        let old = saved.iter().position(|s| s.ssid == ssid).map(|n| saved.remove(n));
        let password = password.or_else(|| old.and_then(|s| s.password));
        if password.as_deref().is_some_and(|p| !wifi::is_password(p)) {
            return eprintln!("That can't be a password");
        }
        saved.insert(0, Saved { ssid, password });
        self.keep(&saved);
    }

    pub fn forget(&mut self, ssid: &[u8]) {
        let mut saved = wifi::load(&self.card);
        saved.retain(|s| s.ssid != ssid);
        self.keep(&saved);
    }

    fn keep(&mut self, saved: &[Saved]) {
        if let Err(e) = wifi::save(&self.card, saved) {
            eprintln!("Can't save the networks: {e}");
        }
        // It reads the file again and picks the best network from the start.
        if let Err(e) = wifi::ask("RECONFIGURE") {
            eprintln!("Can't tell wpa_supplicant: {e}");
        }
    }
}

/// Turn Wi-Fi on or off, where there is any.
pub fn switch(card: &Path, on: bool) {
    if !Miyoo::has_wifi() {
        return;
    }
    if on { keeper::start(card) } else { keeper::stop() }
}

/// Turn Bluetooth on or off, where there is any.
pub fn switch_bluetooth(card: &Path, on: bool) {
    if !Miyoo::has_bluetooth() {
        return;
    }
    if on { btkeeper::start(card) } else { btkeeper::stop() }
}

/// Turn on what the settings say, and the power of the radios off if that is nothing.
/// Bluetooth first: with it on, turning Wi-Fi off leaves their chip its power.
pub fn start(card: &Path, settings: &Settings) {
    switch_bluetooth(card, settings.bluetooth);
    switch(card, settings.wifi);
}

/// Turn both off, whatever the settings say.
pub fn stop(card: &Path) {
    switch_bluetooth(card, false);
    switch(card, false);
}

fn device(device: bluetooth::Device) -> ui::Device {
    ui::Device {
        address: device.address,
        name: device.name,
        kind: match device.kind {
            bluetooth::Kind::Headphones => DeviceKind::Headphones,
            bluetooth::Kind::Controller => DeviceKind::Controller,
            bluetooth::Kind::Unknown => DeviceKind::Unknown,
        },
        link: match device.standing {
            bluetooth::Standing::New => Link::New,
            bluetooth::Standing::Saved => Link::Saved,
            bluetooth::Standing::Connecting => Link::Connecting,
            bluetooth::Standing::Connected => Link::Connected,
            bluetooth::Standing::Failed => Link::Failed,
        },
    }
}

fn shown(network: wifi::Network) -> ui::Network {
    ui::Network {
        name: wifi::name(&network.ssid),
        ssid: network.ssid,
        locked: network.locked,
        standing: match network.standing {
            wifi::Standing::New => Standing::New,
            wifi::Standing::Unsupported => Standing::Unsupported,
            wifi::Standing::Saved => Standing::Saved,
            wifi::Standing::Away => Standing::Away,
            wifi::Standing::Joining => Standing::Joining,
            wifi::Standing::Joined => Standing::Joined,
            wifi::Standing::Refused => Standing::Refused,
        },
    }
}
