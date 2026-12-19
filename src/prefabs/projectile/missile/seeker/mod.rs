/*
    The missile's seeker in flight: once a step, before it's flown, it looks round with whatever kind of seeker
    its guidance has (projectile::spec::Seeker) and decides what it's on - the target it homes on in
    prefabs::projectile::missile::flight.

    - InfraRed: homes on the brightest heat in its view - it can take something up off its nose fired unlocked,
      and be pulled off its target by something hotter: another jet, the sun, a flare (see infrared.rs).
    - ActiveRadar, SemiActiveRadar: for now they keep the target they were launched at.
*/

mod infrared;

use std::collections::HashSet;

use nalgebra::Vector3;

use super::flight::{Surroundings, Track};
use crate::prefabs::projectile::spec::Seeker;

// The missile as its seeker sees from it: where it is, where its nose points - and what a seeker changes:
// what it's on, and the decoys it's seen through (never looked at again)
pub(super) struct Head<'a> {
    pub position: Vector3<f32>,
    pub nose: Vector3<f32>,
    pub target: &'a mut Option<Track>,
    pub ignored: &'a mut HashSet<String>,
}

impl Head<'_> {
    // The aircraft it's on, by name - none on the sun or nothing
    fn target_aircraft(&self) -> Option<&str> {
        match &*self.target {
            Some(Track::Aircraft(name)) => Some(name),
            _ => None,
        }
    }
}

// One look round by `seeker`'s kind
pub(super) fn look(seeker: &Seeker, head: Head, surroundings: &Surroundings) {
    match seeker {
        Seeker::InfraRed(settings) => infrared::look(settings, head, surroundings),
        Seeker::ActiveRadar(_) | Seeker::SemiActiveRadar(_) => {}
    }
}
