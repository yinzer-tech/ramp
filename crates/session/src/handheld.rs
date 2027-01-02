//! The buttons, lid and headphones together, for the menu and for games.

use std::io;
use std::time::Instant;

use device::keys::{Controls, Press};
use device::{Input, Miyoo};

pub enum Event {
    Press(Press),
    /// Headphones went in or out: set the volume again.
    Headphones,
    /// The same for Bluetooth ones: they came (true) or went (false).
    Bluetooth(bool),
}

pub struct Handheld {
    input: Input,
    game: bool,
    controls: Controls,
    start: Instant,
    headphones: bool,
    bluetooth: Option<String>,
    /// When a change of headphones is believed. The contacts bounce.
    settled_at: Option<u64>,
}

impl Handheld {
    /// For use during a game, or else for the menu.
    pub fn open(game: bool) -> io::Result<Self> {
        Ok(Self {
            input: Input::open(game)?,
            game,
            controls: Controls::new(Miyoo::has_volume_keys()),
            start: Instant::now(),
            headphones: Miyoo::headphones(),
            bluetooth: Miyoo::bluetooth_headphones(),
            settled_at: None,
        })
    }

    /// Milliseconds since it was opened, not counting sleep.
    pub fn ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    pub fn holding(&self) -> bool {
        self.controls.holding() || self.settled_at.is_some()
    }

    /// Wait up to `ms` for something to happen.
    pub fn wait(&mut self, ms: u64) -> io::Result<Vec<Event>> {
        let keys = match self.input.wait(ms) {
            Ok(keys) => keys,
            Err(e) => {
                // The gamepad is a program's, and that can be restarted.
                eprintln!("The buttons went away: {e}");
                self.input = Input::open(self.game)?;
                Vec::new()
            }
        };
        let ms = self.ms();
        let mut presses: Vec<Press> =
            keys.into_iter().filter_map(|(key, down)| self.controls.key(key, down, ms)).collect();
        presses.extend(self.controls.tick(ms));
        presses.extend(self.controls.lid(Miyoo::lid_closed()));
        let mut events: Vec<Event> = presses.into_iter().map(Event::Press).collect();

        if Miyoo::headphones() == self.headphones {
            self.settled_at = None;
        } else if ms >= *self.settled_at.get_or_insert(ms + 300) {
            self.headphones = !self.headphones;
            self.settled_at = None;
            events.push(Event::Headphones);
        }
        // Already settled by the time they are reported.
        let bluetooth = Miyoo::bluetooth_headphones();
        if bluetooth != self.bluetooth {
            events.push(Event::Bluetooth(bluetooth.is_some()));
            self.bluetooth = bluetooth;
        }
        Ok(events)
    }

    /// Call after sleeping, so that the press that woke it isn't one more.
    pub fn woke(&mut self) {
        // Nor the buttons pressed while it only seemed to be asleep.
        while self.input.wait(0).is_ok_and(|keys| !keys.is_empty()) {}
        self.controls.woke(self.ms());
    }
}
