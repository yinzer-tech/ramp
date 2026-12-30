//! Turning a gamepad's raw numbers into buttons. No device needed, so all of
//! it is tested on a computer.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    X,
    Menu,
}

const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
/// How far a stick must be pushed to count, out of 32767.
const STICK: i32 = 16_000;

/// The Flip's gamepad, which stock calls "MIYOO Player1". It looks like an
/// Xbox pad, but A and B, and X and Y, are where Nintendo puts them.
#[derive(Default)]
pub struct Pad {
    /// What the d-pad (x, y) and left stick (x, y) are pushed towards.
    pushed: [Option<Key>; 4],
}

impl Pad {
    /// The buttons one input event presses (true) or lets go (false).
    pub fn event(&mut self, kind: u16, code: u16, value: i32) -> impl Iterator<Item = (Key, bool)> + use<> {
        let mut out = [None, None];
        match kind {
            EV_KEY if value < 2 => {
                let key = match code {
                    304 => Some(Key::B),
                    305 => Some(Key::A),
                    308 => Some(Key::X),
                    316 => Some(Key::Menu),
                    _ => None,
                };
                out[0] = key.map(|k| (k, value == 1));
            }
            EV_ABS => {
                let (slot, limit, keys) = match code {
                    16 => (0, 1, [Key::Left, Key::Right]),
                    17 => (1, 1, [Key::Up, Key::Down]),
                    0 => (2, STICK, [Key::Left, Key::Right]),
                    1 => (3, STICK, [Key::Up, Key::Down]),
                    _ => return out.into_iter().flatten(),
                };
                let now = if value <= -limit {
                    Some(keys[0])
                } else if value >= limit {
                    Some(keys[1])
                } else {
                    None
                };
                let before = std::mem::replace(&mut self.pushed[slot], now);
                if before != now {
                    out = [before.map(|k| (k, false)), now.map(|k| (k, true))];
                }
            }
            _ => {}
        }
        out.into_iter().flatten()
    }
}

/// Repeats a held direction, so long lists scroll.
#[derive(Default)]
pub struct Repeat {
    held: Option<(Key, u64)>,
}

impl Repeat {
    const FIRST_MS: u64 = 400;
    const NEXT_MS: u64 = 80;

    pub fn key(&mut self, key: Key, down: bool, ms: u64) {
        let direction = matches!(key, Key::Up | Key::Down | Key::Left | Key::Right);
        if down {
            self.held = direction.then_some((key, ms + Self::FIRST_MS));
        } else if self.held.is_some_and(|(k, _)| k == key) {
            self.held = None;
        }
    }

    /// The held key, if it is time to press it again.
    pub fn due(&mut self, ms: u64) -> Option<Key> {
        let (key, at) = self.held.as_mut()?;
        (ms >= *at).then(|| {
            *at = ms + Self::NEXT_MS;
            *key
        })
    }

    pub fn holding(&self) -> bool {
        self.held.is_some()
    }
}

#[derive(Debug, PartialEq)]
pub enum InGame {
    /// Save and go back to our menu.
    Leave,
    /// Open or close the emulator's own menu.
    EmulatorMenu,
}

/// The Menu button during a game: a tap leaves, holding opens the emulator's menu.
#[derive(Default)]
pub struct MenuButton {
    down_at: Option<u64>,
}

impl MenuButton {
    const HOLD_MS: u64 = 600;

    pub fn key(&mut self, key: Key, down: bool, ms: u64) -> Option<InGame> {
        if key != Key::Menu {
            return None;
        }
        if down {
            self.down_at = Some(ms);
            return None;
        }
        self.down_at.take().map(|_| InGame::Leave)
    }

    /// Call often: a hold counts while the button is still down.
    pub fn tick(&mut self, ms: u64) -> Option<InGame> {
        if self.down_at.is_some_and(|at| ms >= at + Self::HOLD_MS) {
            self.down_at = None;
            return Some(InGame::EmulatorMenu);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events(pad: &mut Pad, kind: u16, code: u16, value: i32) -> Vec<(Key, bool)> {
        pad.event(kind, code, value).collect()
    }

    #[test]
    fn buttons() {
        let mut pad = Pad::default();
        assert_eq!(events(&mut pad, 1, 305, 1), [(Key::A, true)]);
        assert_eq!(events(&mut pad, 1, 305, 0), [(Key::A, false)]);
        assert_eq!(events(&mut pad, 1, 305, 2), [], "the kernel's own repeat is ignored");
        assert_eq!(events(&mut pad, 1, 999, 1), []);
        assert_eq!(events(&mut pad, 0, 0, 0), []);
    }

    #[test]
    fn directions() {
        let mut pad = Pad::default();
        assert_eq!(events(&mut pad, 3, 17, -1), [(Key::Up, true)]);
        assert_eq!(events(&mut pad, 3, 17, 1), [(Key::Up, false), (Key::Down, true)]);
        assert_eq!(events(&mut pad, 3, 17, 0), [(Key::Down, false)]);
        assert_eq!(events(&mut pad, 3, 0, 9_000), [], "a resting stick is not a push");
        assert_eq!(events(&mut pad, 3, 0, 20_000), [(Key::Right, true)]);
        assert_eq!(events(&mut pad, 3, 0, 32_767), [], "still the same push");
        assert_eq!(events(&mut pad, 3, 0, 0), [(Key::Right, false)]);
    }

    #[test]
    fn held_directions_repeat() {
        let mut repeat = Repeat::default();
        repeat.key(Key::A, true, 0);
        assert_eq!(repeat.due(5000), None, "only directions repeat");
        repeat.key(Key::Down, true, 0);
        assert_eq!((repeat.due(399), repeat.due(400), repeat.due(479), repeat.due(480)), {
            (None, Some(Key::Down), None, Some(Key::Down))
        });
        repeat.key(Key::Down, false, 500);
        assert_eq!(repeat.due(9000), None);
    }

    #[test]
    fn menu_tap_and_hold() {
        let mut menu = MenuButton::default();
        menu.key(Key::Menu, true, 0);
        assert_eq!(menu.tick(500), None);
        assert_eq!(menu.key(Key::Menu, false, 500), Some(InGame::Leave));
        menu.key(Key::Menu, true, 1000);
        assert_eq!(menu.tick(1600), Some(InGame::EmulatorMenu));
        assert_eq!(menu.tick(1700), None);
        assert_eq!(menu.key(Key::Menu, false, 1800), None, "letting go after a hold does nothing");
    }
}
