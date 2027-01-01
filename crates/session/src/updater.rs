//! Updates for the menu: looking for one and putting it on the card, away from
//! the thread that draws.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::{io, thread};

use device::Miyoo;
use ui::Update;
use update::{Release, Web};

/// Less than this, and it might switch off in the middle.
const LEAST_BATTERY: u8 = 20;

struct Shared {
    card: PathBuf,
    at: Mutex<Update>,
    release: Mutex<Option<Release>>,
    stop: AtomicBool,
}

impl Shared {
    fn at(&self) -> MutexGuard<'_, Update> {
        self.at.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn release(&self) -> MutexGuard<'_, Option<Release>> {
        self.release.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Looks for an update from the start. Dropping it stops a download, which
/// carries on the next time; an update that is being put on the card is finished.
pub struct Updater(Arc<Shared>);

impl Drop for Updater {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Relaxed);
    }
}

impl Updater {
    pub fn start(card: &Path) -> Self {
        let shared = Arc::new(Shared {
            card: card.to_owned(),
            at: Mutex::new(Update::Checking),
            release: Mutex::default(),
            stop: AtomicBool::new(false),
        });
        let for_thread = shared.clone();
        thread::spawn(move || look(&for_thread));
        Self(shared)
    }

    pub fn at(&self) -> Update {
        self.0.at().clone()
    }

    pub fn installing(&self) -> bool {
        matches!(*self.0.at(), Update::Installing(_) | Update::Ready)
    }

    /// Yes to what it found. Says whether there was anything to say yes to.
    pub fn go(&self) -> bool {
        let Some(release) = self.0.release().take() else { return false };
        let free = send::free(&self.0.card).unwrap_or(0);
        let (battery, charging) = Miyoo::battery();
        let next = if battery.is_some_and(|b| b < LEAST_BATTERY) && !charging {
            Update::Failed("The battery is too low", "Connect the charger first")
        } else if free < update::needed(release.size) {
            Update::Failed("Not enough room on the card", "Remove something and try again")
        } else {
            let shared = self.0.clone();
            thread::spawn(move || {
                if let Err(e) = get(&shared, &release) {
                    eprintln!("The update failed: {e}");
                    *shared.at() = match e.kind() {
                        io::ErrorKind::StorageFull => {
                            Update::Failed("Not enough room on the card", "Remove something and try again")
                        }
                        io::ErrorKind::InvalidData => {
                            Update::Failed("The update arrived damaged", "Nothing was changed")
                        }
                        _ => Update::Failed("The update didn't work", "Nothing was changed"),
                    };
                }
            });
            Update::Downloading(0)
        };
        *self.0.at() = next;
        true
    }
}

fn look(shared: &Shared) {
    let installed = update::version(&shared.card).unwrap_or_default();
    let found = Web::default().newer(&installed);
    *shared.at() = match found {
        Ok(None) => Update::Newest,
        Ok(Some(release)) => {
            let shown = Update::Found {
                version: release.version.clone(),
                notes: release.notes.clone(),
                megabytes: release.size.div_ceil(1_000_000),
            };
            *shared.release() = Some(release);
            shown
        }
        Err(e) => {
            eprintln!("Can't look for updates: {e}");
            Update::Failed("Can't reach GitHub", "Check the Wi-Fi and the time")
        }
    };
}

fn get(shared: &Shared, release: &Release) -> io::Result<()> {
    // One that was stopped may still be waiting for the network.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let file = update::fetch(&Web::default(), &shared.card, release, |bytes| {
        *shared.at() = Update::Downloading((bytes * 100 / release.size.max(1)) as u8);
        !shared.stop.load(Ordering::Relaxed)
    })?;
    let Some(file) = file else { return Ok(()) };
    *shared.at() = Update::Installing(0);
    update::install(&shared.card, &file, &release.version, |percent| *shared.at() = Update::Installing(percent))?;
    println!("Version {} is on the card", release.version);
    *shared.at() = Update::Ready;
    Ok(())
}
