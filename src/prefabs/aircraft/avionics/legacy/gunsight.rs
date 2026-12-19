/*
    The gun sight: where a round fired now will be, drawn on the HUD the way a lead-computing sight does it.

    It flies a round and the jet ahead together from the state now: the round out of the muzzle with the jet's
    velocity plus the muzzle's, with drag and gravity (prefabs::projectile::bullet::ballistic, the same law the rounds fly by),
    the jet keeping its speed and turning at the rates it has now (both damped a little, or the sight
    jumps with every twitch - hud::Hud::gun_sensors). What's seen at each time of flight is where the
    round is from the eye then: in a steady turn a target sitting there at that range gets hit.

    It draws two things:
    - The funnel: two rails, one each side of where the rounds go, spread to a fighter's wingspan at each range
      (`TARGET_WINGSPAN`). A target whose wings fill the funnel is at the range the funnel is at, so fly it to fit
      the funnel and shoot. From `MIN_RANGE` to `MAX_RANGE`. At low G the rounds go
      nearly straight ahead, so its near and far ends sit in the same place, the rails two short wings either
      side of it; pulling draws them out along the rounds' way, the rails square to it - but for the near end,
      which stays level so it doesn't spin, and they never swap sides (`rails`). For this the rounds are taken
      to leave from the eye's own line (the muzzle's offset from it would drag the near end away).
    - The pipper: a small cross between the rails, where to put the enemy. With the gun locked on a target
      (weapons.rs) it's at the target's range - fly the enemy into it. Without a lock only jets that have one
      (not the F-16) draw it, at `DEFAULT_RANGE`.

    It shows on the dogfight page, and on the radar one with the gun picked.
*/

use nalgebra::{UnitQuaternion, Vector2, Vector3};

use super::hud::{on_hud, scaled, Symbology};
use crate::prefabs::aircraft::sensors::sensors::Sensors;
use crate::prefabs::projectile::bullet;

const TARGET_WINGSPAN: f32 = 10.0; // m, about a fighter's
const MIN_RANGE: f32 = 150.0; // m: the funnel's near end
const MAX_RANGE: f32 = 1_200.0; // m: its far end, about 4 000 ft
pub const DEFAULT_RANGE: f32 = 610.0; // m: 2 000 ft, the pipper without a lock
const TIME_OF_FLIGHT: f32 = 2.5; // s: how far ahead it flies the round, past MAX_RANGE at any speed
const STEP: f32 = 0.02; // s

const PIPPER_ARM: f32 = 0.25; // degrees, each arm of the pipper's cross
// Degrees the rounds' way spans before the rails are set square to it - shorter, they're set level
const SQUARE_FROM: f32 = 3.0;
// How much of the funnel, from its near end, it takes for the rails to go from level to square
const LEVEL_PART: f32 = 0.5;

// A round fired now, where it is at some time ahead: its place on the HUD, and how far it is from the eye then
#[derive(Clone, Copy, Debug)]
pub struct Impact {
    pub place: Vector2<f32>,
    pub range: f32,
}

// The gun as the HUD gets it
#[derive(Clone, Debug)]
pub struct GunCue {
    pub rounds: u32,
    pub impacts: Vec<Impact>, // ahead in time, so further and further away
}

/*
    The round's way ahead, `STEP` apart, from `MIN_RANGE` until it's past `MAX_RANGE`. `muzzle` and `eye` are in
    the jet's frame; `gravity` is in the world.
*/
pub fn predict(
    sensors: &Sensors,
    eye: Vector3<f32>,
    muzzle: Vector3<f32>,
    muzzle_velocity: f32,
    gravity: Vector3<f32>,
) -> Vec<Impact> {
    // The muzzle taken onto the eye's line (see the module doc)
    let muzzle = Vector3::new(eye.x, eye.y, muzzle.z);
    // All in the jet's frame as it is now
    let to_body = sensors.attitude.inverse();
    let velocity = to_body * sensors.velocity;
    let gravity = to_body * gravity;
    let round_velocity = velocity - Vector3::z() * muzzle_velocity;
    // The gyros' rates as a spin in the jet's frame (x right, y up, z back): pitch about x, yaw about -y, roll about -z
    let spin = if sensors.weight_on_wheels {
        Vector3::zeros()
    } else {
        Vector3::new(sensors.rates.x, -sensors.rates.z, -sensors.rates.y)
    };

    let mut impacts = vec![];
    let mut jet = Vector3::zeros();
    let steps = (TIME_OF_FLIGHT / STEP).ceil() as usize;
    for step in 1..=steps {
        let time = step as f32 * STEP;
        // The jet moves along its frame turned halfway through the step
        let turned = UnitQuaternion::from_scaled_axis(spin * (time - STEP / 2.0));
        jet += turned * velocity * STEP;
        let frame = UnitQuaternion::from_scaled_axis(spin * time);
        let (round, _) = bullet::ballistic(muzzle, round_velocity, gravity, time);
        let seen = frame.inverse() * (round - (jet + frame * eye));
        let range = seen.norm();
        if range < MIN_RANGE {
            continue;
        }
        let Some(place) = on_hud(seen) else { break };
        impacts.push(Impact { place, range });
        if range > MAX_RANGE {
            break;
        }
    }
    impacts
}

// Where the round is at `range`, between the two predicted points around it
fn at_range(impacts: &[Impact], range: f32) -> Option<Vector2<f32>> {
    let range = range.clamp(MIN_RANGE, MAX_RANGE);
    let first = impacts.first()?;
    if range <= first.range {
        return Some(first.place);
    }
    impacts.windows(2).find_map(|pair| {
        let (near, far) = (pair[0], pair[1]);
        (range <= far.range).then(|| {
            let along = (range - near.range) / (far.range - near.range).max(1e-3);
            near.place + (far.place - near.place) * along
        })
    })
    .or(impacts.last().map(|last| last.place))
}

/*
    The funnel's rails (left and right of where the rounds go), square to the rounds' way, except:
    - the near end is level, easing into square over `LEVEL_PART`, so it doesn't swing about;
    - so is a way too short to say which way it goes (`SQUARE_FROM`);
    - they're never turned past what keeps the left one on the left: the way's lean is read the same going up or
      down, and past 60 degrees from upright the rails come back to level. So they can't suddenly swap sides.
*/
fn rails(impacts: &[Impact]) -> Vec<(Vector2<f32>, Vector2<f32>)> {
    let span = match (impacts.first(), impacts.last()) {
        (Some(first), Some(last)) => (last.place - first.place).norm(),
        _ => 0.0,
    };
    let square = (span / scaled(SQUARE_FROM)).clamp(0.0, 1.0);
    let near = impacts.first().map_or(MIN_RANGE, |first| first.range);
    impacts
        .iter()
        .enumerate()
        .map(|(index, impact)| {
            let before = impacts[index.saturating_sub(1)].place;
            let after = impacts[(index + 1).min(impacts.len() - 1)].place;
            let way = after - before;
            // The way's lean off upright, -90 to 90 degrees
            let lean = if way.norm() > 1e-9 { (-way.x * way.y.signum()).atan2(way.y.abs()) } else { 0.0 };
            let turn = lean.signum() * lean.abs().min(2.0 * (std::f32::consts::FRAC_PI_2 - lean.abs()));
            let along_funnel = (impact.range - near) / (MAX_RANGE - MIN_RANGE) / LEVEL_PART;
            let turn = turn * square * along_funnel.clamp(0.0, 1.0);
            let across = Vector2::new(turn.cos(), turn.sin());
            let half = TARGET_WINGSPAN / 2.0 / impact.range;
            (impact.place - across * half, impact.place + across * half)
        })
        .collect()
}

// The funnel, and the pipper at `pipper` m if there's one (see the module doc)
pub(in crate::prefabs::aircraft::avionics) fn draw(picture: &mut Symbology, impacts: &[Impact], pipper: Option<f32>) {
    let rails = rails(impacts);
    // Each rail one polyline, so its bends are joined smoothly
    let left: Vec<Vector2<f32>> = rails.iter().map(|rail| rail.0).collect();
    let right: Vec<Vector2<f32>> = rails.iter().map(|rail| rail.1).collect();
    picture.path(&left);
    picture.path(&right);

    if let Some(center) = pipper.and_then(|range| at_range(impacts, range)) {
        let arm = scaled(PIPPER_ARM);
        picture.line(center - Vector2::new(arm, 0.0), center + Vector2::new(arm, 0.0));
        picture.line(center - Vector2::new(0.0, arm), center + Vector2::new(0.0, arm));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRAVITY: Vector3<f32> = Vector3::new(0.0, -9.81, 0.0);

    // Flying level at 200 m/s, heading -Z, turning at `rates` (pitch, roll, yaw)
    fn flying(rates: Vector3<f32>) -> Sensors {
        let mut sensors = Sensors::default();
        sensors.velocity = Vector3::new(0.0, 0.0, -200.0);
        sensors.rates = rates;
        sensors
    }

    fn predicted(rates: Vector3<f32>) -> Vec<Impact> {
        predict(&flying(rates), Vector3::zeros(), Vector3::zeros(), 1_050.0, GRAVITY)
    }

    fn at_sight(rates: Vector3<f32>) -> Vector2<f32> {
        at_range(&predicted(rates), DEFAULT_RANGE).unwrap()
    }

    #[test]
    fn in_level_flight_the_rounds_drop_under_the_nose() {
        let impacts = predicted(Vector3::zeros());
        assert!(impacts.first().unwrap().range >= MIN_RANGE);
        assert!(impacts.last().unwrap().range > MAX_RANGE);
        assert!(impacts.windows(2).all(|pair| pair[1].range > pair[0].range));
        let place = at_range(&impacts, DEFAULT_RANGE).unwrap();
        assert!(place.y < 0.0 && place.x.abs() < 1e-4, "{place:?}");
    }

    #[test]
    fn pulling_puts_the_funnel_lower() {
        let level = at_sight(Vector3::zeros());
        assert!(at_sight(Vector3::new(0.3, 0.0, 0.0)).y < level.y - 0.05);
    }

    #[test]
    fn the_rails_never_swap_sides_and_the_near_end_stays_level() {
        for pitch in [-0.4, -0.05, 0.0, 0.05, 0.4] {
            for yaw in [-0.3, -0.02, 0.0, 0.02, 0.3] {
                let rails = rails(&predicted(Vector3::new(pitch, 0.0, yaw)));
                assert!(rails.iter().all(|(left, right)| right.x > left.x), "pitch {pitch} yaw {yaw}");
                let (left, right) = rails[0];
                assert!((right.y - left.y).abs() < 1e-5, "pitch {pitch} yaw {yaw}");
            }
        }
    }

    #[test]
    fn yawing_right_puts_it_left() {
        assert!(at_sight(Vector3::new(0.0, 0.0, 0.1)).x < -0.01);
    }
}
