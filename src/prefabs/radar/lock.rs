/*
    A lock: one contact a radar keeps its beam on - the jet's radar locked on what the pilot designated, a missile's
    seeker on what it's after.

    It holds the contact by id; each frame, before the beam moves, `follow` says where that contact should be by now
    (its track carried on since the last paint), for the radar to point its beam there. Missed `lost_pulses` times in
    a row - past the gimbal, in the notch, behind a hill, out of range - or gone from the contact table, the lock
    goes.
*/

use nalgebra::Vector3;

use super::contacts::ContactTable;

#[derive(Clone, Debug)]
pub struct Lock {
    target: Option<String>, // the contact it's on, by id
    lost_pulses: u32, // sweeps in a row the contact can be missed before the lock goes
}

impl Lock {
    pub fn new(lost_pulses: u32) -> Lock {
        Lock { target: None, lost_pulses }
    }

    pub fn set(&mut self, id: impl Into<String>) {
        self.target = Some(id.into());
    }

    pub fn clear(&mut self) {
        self.target = None;
    }

    pub fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }

    // Where its contact should be by now, from `contacts` - none: no lock
    pub fn position(&self, contacts: &ContactTable) -> Option<Vector3<f32>> {
        contacts.get(self.target.as_deref()?).map(|contact| contact.predicted())
    }

    // Once a frame before the beam moves: where to point it - none, and the lock goes, if it's lost its contact
    pub fn follow(&mut self, contacts: &ContactTable) -> Option<Vector3<f32>> {
        let held = self
            .target
            .as_deref()
            .and_then(|id| contacts.get(id))
            .filter(|contact| contact.pulses < self.lost_pulses)
            .map(|contact| contact.predicted());
        if held.is_none() {
            self.target = None;
        }
        held
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefabs::radar::measure::Measurement;

    #[test]
    fn it_follows_its_contact_and_goes_once_its_missed_too_often() {
        let mut contacts = ContactTable::default();
        contacts.paint("bandit", Measurement::at(Vector3::new(0.0, 0.0, -1000.0)), 1.0, || None);
        let mut lock = Lock::new(2);
        assert_eq!(lock.follow(&contacts), None, "nothing to follow");
        lock.set("bandit");
        assert!(lock.follow(&contacts).is_some());
        assert_eq!(lock.target(), Some("bandit"));
        // Two sweeps without a paint
        for _ in 0..300 {
            contacts.age(0.01);
            contacts.pulse(1.0);
        }
        assert_eq!(lock.follow(&contacts), None);
        assert_eq!(lock.target(), None);
    }
}
