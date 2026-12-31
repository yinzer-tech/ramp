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
    VolumeUp,
    VolumeDown,
    Power,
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
                    // These come from other devices than the gamepad.
                    114 => Some(Key::VolumeDown),
                    115 => Some(Key::VolumeUp),
                    116 => Some(Key::Power),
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

/// Repeats a held direction or volume key.
#[derive(Default)]
struct Repeat {
    held: Option<(Key, u64)>,
}

impl Repeat {
    const FIRST_MS: u64 = 400;
    const NEXT_MS: u64 = 80;

    fn key(&mut self, key: Key, down: bool, ms: u64) {
        let repeats = matches!(key, Key::Up | Key::Down | Key::Left | Key::Right | Key::VolumeUp | Key::VolumeDown);
        if down {
            self.held = repeats.then_some((key, ms + Self::FIRST_MS));
        } else if self.held.is_some_and(|(k, _)| k == key) {
            self.held = None;
        }
    }

    /// The held key, if it is time to press it again.
    fn due(&mut self, ms: u64) -> Option<Key> {
        let (key, at) = self.held.as_mut()?;
        (ms >= *at).then(|| {
            *at = ms + Self::NEXT_MS;
            *key
        })
    }
}

/// What a press means, once taps, holds and combinations are told apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    /// A direction or a face button. Held directions repeat.
    Key(Key),
    /// Up (true) or down a step.
    Volume(bool),
    Brightness(bool),
    MenuTap,
    MenuHold,
    Sleep,
    PowerOff,
}

#[derive(Default)]
pub struct Controls {
    repeat: Repeat,
    /// When Menu went down. Gone once the press has been used for something.
    menu_at: Option<u64>,
    menu_down: bool,
    power_at: Option<u64>,
    /// Until then the power button is the press that woke the handheld.
    waking_until: u64,
    lid_closed: bool,
}

impl Controls {
    const MENU_HOLD_MS: u64 = 600;
    const POWER_HOLD_MS: u64 = 2000;
    const WAKING_MS: u64 = 1000;

    pub fn key(&mut self, key: Key, down: bool, ms: u64) -> Option<Press> {
        self.repeat.key(key, down, ms);
        match (key, down) {
            (Key::Menu, true) => {
                self.menu_down = true;
                self.menu_at = Some(ms);
                None
            }
            (Key::Menu, false) => {
                self.menu_down = false;
                self.menu_at.take().map(|_| Press::MenuTap)
            }
            (Key::Power, true) => {
                self.power_at = (ms >= self.waking_until).then_some(ms);
                None
            }
            (Key::Power, false) => self.power_at.take().map(|_| Press::Sleep),
            (_, true) => Some(self.press(key)),
            (_, false) => None,
        }
    }

    fn press(&mut self, key: Key) -> Press {
        let up = match key {
            Key::VolumeUp => true,
            Key::VolumeDown => false,
            _ => return Press::Key(key),
        };
        if self.menu_down {
            self.menu_at = None;
            return Press::Brightness(up);
        }
        Press::Volume(up)
    }

    /// Call often: some presses count while the button is still down.
    pub fn tick(&mut self, ms: u64) -> Option<Press> {
        if self.power_at.is_some_and(|at| ms >= at + Self::POWER_HOLD_MS) {
            self.power_at = None;
            return Some(Press::PowerOff);
        }
        if self.menu_at.is_some_and(|at| ms >= at + Self::MENU_HOLD_MS) {
            self.menu_at = None;
            return Some(Press::MenuHold);
        }
        self.repeat.due(ms).map(|key| self.press(key))
    }

    pub fn lid(&mut self, closed: bool) -> Option<Press> {
        let before = std::mem::replace(&mut self.lid_closed, closed);
        (closed && !before).then_some(Press::Sleep)
    }

    /// After sleeping: whatever was held no longer is.
    pub fn woke(&mut self, ms: u64) {
        *self = Self { waking_until: ms + Self::WAKING_MS, ..Self::default() };
    }

    /// Is something held that `tick` will want to see soon?
    pub fn holding(&self) -> bool {
        self.repeat.held.is_some() || self.menu_at.is_some() || self.power_at.is_some()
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

    use Press::{Brightness, MenuHold, MenuTap, PowerOff, Sleep, Volume};

    #[test]
    fn held_keys_repeat() {
        let mut c = Controls::default();
        assert_eq!(c.key(Key::A, true, 0), Some(Press::Key(Key::A)));
        assert_eq!(c.tick(5000), None, "only directions and volume repeat");
        let down = Press::Key(Key::Down);
        assert_eq!(c.key(Key::Down, true, 0), Some(down));
        assert_eq!([399, 400, 479, 480].map(|ms| c.tick(ms)), [None, Some(down), None, Some(down)]);
        assert_eq!(c.key(Key::Down, false, 500), None);
        assert_eq!(c.tick(9000), None);
        c.key(Key::VolumeUp, true, 10_000);
        assert_eq!(c.tick(10_400), Some(Volume(true)));
    }

    #[test]
    fn menu_tap_hold_and_with_volume() {
        let mut c = Controls::default();
        c.key(Key::Menu, true, 0);
        assert_eq!(c.tick(500), None);
        assert_eq!(c.key(Key::Menu, false, 500), Some(MenuTap));
        c.key(Key::Menu, true, 1000);
        assert_eq!((c.tick(1600), c.tick(1700)), (Some(MenuHold), None));
        assert_eq!(c.key(Key::Menu, false, 1800), None, "letting go after a hold does nothing");
        c.key(Key::Menu, true, 2000);
        assert_eq!(c.key(Key::VolumeDown, true, 2100), Some(Brightness(false)));
        assert_eq!(c.tick(2700), Some(Brightness(false)), "not a hold any more");
        c.key(Key::VolumeDown, false, 2750);
        assert_eq!(c.key(Key::Menu, false, 2800), None, "nor a tap");
        assert_eq!(c.key(Key::VolumeDown, true, 2900), Some(Volume(false)));
    }

    #[test]
    fn power_tap_hold_and_waking() {
        let mut c = Controls::default();
        c.key(Key::Power, true, 0);
        assert_eq!(c.key(Key::Power, false, 300), Some(Sleep));
        c.woke(400);
        c.key(Key::Power, true, 410);
        assert_eq!(c.key(Key::Power, false, 600), None, "that press woke it");
        c.key(Key::Power, true, 1500);
        assert_eq!((c.tick(3499), c.tick(3500)), (None, Some(PowerOff)));
        assert_eq!(c.key(Key::Power, false, 3600), None);
    }

    #[test]
    fn closing_the_lid_sleeps_once() {
        let mut c = Controls::default();
        assert_eq!([false, true, true, false, true].map(|l| c.lid(l)), [None, Some(Sleep), None, None, Some(Sleep)]);
    }
}
