/*
    Squads: aircraft of one coalition flying together. The first member alive is the leader; the others are its
    wingmen.

    How a squad flies (`SquadRoute`):
    - Squad: the leader flies the route (its autopilot's - set with `Battleground::set_squad_route`, or the one it
      already had), and every wingman holds its slot of the `Formation` round the leader: its autopilot is pointed
      every frame at a spot a little ahead of its slot, at the leader's speed plus what closes the gap.
    - Individual: each member flies its own route; the squad is only a grouping.

    The leader can be the player: the wingmen follow the player's jet. A member the player flies isn't steered. The
    leader gone (shot down, removed), the next member alive leads, and takes the route over from where it was.
*/

use nalgebra::{UnitQuaternion, Vector3};

use super::battleground::Coalition;

// How far apart the slots are (m), and how far ahead of its slot a wingman aims (s at the leader's speed)
const SPACING: f32 = 60.0;
const AIM_AHEAD_SECONDS: f32 = 2.0;
// Speed a wingman adds per meter it's behind its slot (m/s per m), and the most it adds or takes off
const CLOSE_GAIN: f32 = 0.25;
const MAX_CLOSE: f32 = 60.0;
// The slowest it's ever told to fly (m/s)
const MIN_SPEED: f32 = 70.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formation {
    Wedge,       // a V behind the leader, alternating right and left
    EchelonRight, // a diagonal line back to the right
    LineAbreast, // side by side, alternating right and left
    Trail,       // one behind the other
}

impl Formation {
    pub const ALL: [Formation; 4] = [Formation::Wedge, Formation::EchelonRight, Formation::LineAbreast, Formation::Trail];

    pub fn label(self) -> &'static str {
        match self {
            Formation::Wedge => "Wedge",
            Formation::EchelonRight => "Echelon right",
            Formation::LineAbreast => "Line abreast",
            Formation::Trail => "Trail",
        }
    }

    // Wingman `slot` (1, 2, ...)'s place in the leader's frame (nose -Z, +X right, +Y up), m
    pub fn offset(self, slot: usize) -> Vector3<f32> {
        let rank = slot.div_ceil(2) as f32;
        let side = if slot % 2 == 1 { 1.0 } else { -1.0 };
        let n = slot as f32;
        match self {
            Formation::Wedge => Vector3::new(side * rank * SPACING, 0.0, rank * SPACING),
            Formation::EchelonRight => Vector3::new(n * SPACING, 0.0, n * SPACING),
            Formation::LineAbreast => Vector3::new(side * rank * SPACING, 0.0, 0.0),
            Formation::Trail => Vector3::new(0.0, -n * 5.0, n * SPACING * 1.5),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SquadRoute {
    Squad,      // the leader's route, the rest in formation
    Individual, // each its own
}

#[derive(Clone, Debug)]
pub struct Squad {
    pub id: String,
    pub coalition: Coalition,
    pub formation: Formation,
    pub route: SquadRoute,
    pub members: Vec<String>, // in order: the first alive leads
}

/*
    Where wingman `slot` should be and how fast it should fly to get there: the leader at `leader` turned `rotation`
    (nose -Z) moving at `velocity`; the wingman at `position`. (Aim point, speed.)
*/
pub fn slot_steering(
    formation: Formation,
    slot: usize,
    leader: Vector3<f32>,
    rotation: UnitQuaternion<f32>,
    velocity: Vector3<f32>,
    position: Vector3<f32>,
) -> (Vector3<f32>, f32) {
    // The leader's heading, level: a slot doesn't swing up and down as the leader pitches or banks
    let nose = rotation * -Vector3::z();
    let forward = Vector3::new(nose.x, 0.0, nose.z).try_normalize(1e-3).unwrap_or(-Vector3::z());
    let level = UnitQuaternion::face_towards(&-forward, &Vector3::y());
    let slot_at = leader + level * formation.offset(slot);
    let speed = velocity.norm();
    let aim = slot_at + forward * speed.max(MIN_SPEED) * AIM_AHEAD_SECONDS;
    // Behind its slot (along the leader's heading): faster; ahead of it: slower
    let behind = (slot_at - position).dot(&forward);
    let wanted = (speed + (behind * CLOSE_GAIN).clamp(-MAX_CLOSE, MAX_CLOSE)).max(MIN_SPEED);
    (aim, wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wedge_alternates_sides_going_back() {
        let one = Formation::Wedge.offset(1);
        let two = Formation::Wedge.offset(2);
        let three = Formation::Wedge.offset(3);
        assert!(one.x > 0.0 && two.x < 0.0, "right then left");
        assert_eq!(one.z, two.z);
        assert!(three.z > one.z, "the next pair further back");
    }

    #[test]
    fn behind_its_slot_it_speeds_up_ahead_it_slows() {
        let leader = Vector3::new(0.0, 1000.0, 0.0);
        let velocity = Vector3::new(0.0, 0.0, -200.0); // flying -Z, its nose
        let rotation = UnitQuaternion::identity();
        let slot = leader + Formation::Trail.offset(1);
        let (_, behind) = slot_steering(Formation::Trail, 1, leader, rotation, velocity, slot + Vector3::new(0.0, 0.0, 300.0));
        let (_, ahead) = slot_steering(Formation::Trail, 1, leader, rotation, velocity, slot - Vector3::new(0.0, 0.0, 300.0));
        assert!(behind > 200.0 && ahead < 200.0, "{behind} {ahead}");
    }
}
