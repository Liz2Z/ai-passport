//! FoloToy resistor ladder. Edge qualification is independent of poll rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Ok,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEvent {
    Pressed(Key),
    Released(Key),
    LongPress(Key),
}
pub fn decode(mv: u16) -> Option<Key> {
    match mv {
        0..150 => Some(Key::Up),
        150..447 => Some(Key::Down),
        447..1900 => Some(Key::Ok),
        _ => None,
    }
}
#[derive(Default)]
pub struct Buttons {
    candidate: Option<Key>,
    since: u64,
    held: Option<Key>,
    pressed: u64,
    long: bool,
}
impl Buttons {
    /// A direct transition releases the old key before pressing the new one.
    /// Release debounce must never turn a short tap into a long press.
    pub fn update(&mut self, mv: u16, now: u64) -> Option<KeyEvent> {
        let key = decode(mv);
        if self.candidate != key {
            self.candidate = key;
            self.since = now;
        }
        if self.held != key {
            if now.saturating_sub(self.since) < if self.held.is_some() { 120 } else { 40 } {
                return None;
            }
            if let Some(old) = self.held.take() {
                return Some(KeyEvent::Released(old));
            }
            self.held = key;
            self.pressed = self.since;
            self.long = false;
            return key.map(KeyEvent::Pressed);
        }
        if !self.long
            && now.saturating_sub(self.pressed) >= 500
            && let Some(k) = key
        {
            self.long = true;
            return Some(KeyEvent::LongPress(k));
        }
        None
    }
}
#[cfg(test)]
mod tests {
    use super::{Key::*, KeyEvent::*, *};
    #[test]
    fn windows() {
        assert_eq!(
            [0, 149, 150, 446, 447, 1899, 1900, 3300].map(decode),
            [
                Some(Up),
                Some(Up),
                Some(Down),
                Some(Down),
                Some(Ok),
                Some(Ok),
                None,
                None
            ]
        );
    }
    #[test]
    fn bounce_and_switch() {
        let mut b = Buttons::default();
        for (v, t) in [(590, 0), (300, 10), (300, 49)] {
            assert_eq!(b.update(v, t), None)
        }
        assert_eq!(b.update(300, 50), Some(Pressed(Down)));
        for (v, t) in [(0, 70), (300, 130), (590, 140), (590, 259)] {
            assert_eq!(b.update(v, t), None)
        }
        assert_eq!(b.update(590, 260), Some(Released(Down)));
        assert_eq!(b.update(590, 261), Some(Pressed(Ok)));
    }
    #[test]
    fn long_press_once() {
        let mut b = Buttons::default();
        b.update(0, 0);
        b.update(0, 40);
        assert_eq!(b.update(0, 499), None);
        assert_eq!(b.update(0, 500), Some(LongPress(Up)));
        assert_eq!(b.update(0, 1500), None);
    }
    #[test]
    fn release_grace_does_not_extend_hold() {
        let mut b = Buttons::default();
        b.update(0, 0);
        b.update(0, 40);
        assert_eq!(b.update(2000, 490), None);
        assert_eq!(b.update(2000, 520), None);
        assert_eq!(b.update(2000, 610), Some(Released(Up)));
    }
}
