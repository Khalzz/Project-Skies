/*
    The TMS - the target management switch on the stick: a four-way hat, up, down, left and right. Each way is
    either tapped (pressed and let go inside HOLD) or held (kept pressed past HOLD). A hold acts the moment
    it's reached, while still pressed, and the release after it does nothing more; a tap acts on the release.

    What each way does is up to the weapons system (see weapons.rs) - this only turns the keys into taps and holds.
*/

pub const HOLD: f32 = 0.5; // s

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TmsDirection {
    Up,
    Down,
    Left,
    Right,
}

impl TmsDirection {
    const ALL: [TmsDirection; 4] = [TmsDirection::Up, TmsDirection::Down, TmsDirection::Left, TmsDirection::Right];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TmsEvent {
    Tap(TmsDirection),
    Hold(TmsDirection),
}

// Which ways are pressed this frame
#[derive(Clone, Copy, Debug, Default)]
pub struct TmsInput {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
}

impl TmsInput {
    fn pressed(&self, direction: TmsDirection) -> bool {
        match direction {
            TmsDirection::Up => self.up,
            TmsDirection::Down => self.down,
            TmsDirection::Left => self.left,
            TmsDirection::Right => self.right,
        }
    }
}

#[derive(Default)]
pub struct Tms {
    held: [f32; 4],      // how long each way's been pressed
    hold_used: [bool; 4], // its hold's already acted, this press
}

impl Tms {
    pub fn new() -> Tms {
        Tms::default()
    }

    // One frame: what was tapped and held
    pub fn update(&mut self, input: TmsInput, dt: f32) -> Vec<TmsEvent> {
        let mut events = Vec::new();
        for (index, direction) in TmsDirection::ALL.into_iter().enumerate() {
            if input.pressed(direction) {
                self.held[index] += dt;
                if !self.hold_used[index] && self.held[index] >= HOLD {
                    self.hold_used[index] = true;
                    events.push(TmsEvent::Hold(direction));
                }
            } else {
                if self.held[index] > 0.0 && !self.hold_used[index] {
                    events.push(TmsEvent::Tap(direction));
                }
                self.held[index] = 0.0;
                self.hold_used[index] = false;
            }
        }
        events
    }

    // Forgets whatever's being pressed - nothing acts on its release
    pub fn reset(&mut self) {
        *self = Tms::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(tms: &mut Tms, input: TmsInput, seconds: f32) -> Vec<TmsEvent> {
        let mut events = Vec::new();
        for _ in 0..(seconds * 60.0).round() as usize {
            events.extend(tms.update(input, 1.0 / 60.0));
        }
        events.extend(tms.update(TmsInput::default(), 1.0 / 60.0));
        events
    }

    #[test]
    fn a_short_press_is_a_tap_on_release() {
        let mut tms = Tms::new();
        let up = TmsInput { up: true, ..Default::default() };
        assert!(tms.update(up, 1.0 / 60.0).is_empty(), "nothing until it's let go");
        assert_eq!(tms.update(TmsInput::default(), 1.0 / 60.0), vec![TmsEvent::Tap(TmsDirection::Up)]);
    }

    #[test]
    fn a_long_press_is_one_hold_and_no_tap() {
        let mut tms = Tms::new();
        let right = TmsInput { right: true, ..Default::default() };
        assert_eq!(press(&mut tms, right, 2.0), vec![TmsEvent::Hold(TmsDirection::Right)]);
    }

    #[test]
    fn each_way_on_its_own() {
        let mut tms = Tms::new();
        let both = TmsInput { left: true, down: true, ..Default::default() };
        let events = press(&mut tms, both, 0.1);
        assert!(events.contains(&TmsEvent::Tap(TmsDirection::Left)));
        assert!(events.contains(&TmsEvent::Tap(TmsDirection::Down)));
    }
}
