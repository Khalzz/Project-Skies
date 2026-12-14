/*
    The helmet-mounted display (the F-16's JHMCS): the old play scene's (scenes::play_old::hud's draw_hmd), moved
    onto the aircraft and drawn the HUD's way - collimated, at infinity, but fixed to the pilot's head instead of
    the jet: wherever the pilot looks, it's there.

    It shows only while the pilot looks outside, through the canopy:
    - blanked while the middle of the view is on the HUD's combiner glass (the HUD's there already - `Optics`'s
      outline, as seen from the eye this frame);
    - blanked while it's below the cockpit's sill (`sill`): the panel, the floor, the side consoles, the wings
      and belly, the spine behind the seat - the jet itself, not the sky.
    It fades in over FADE_DEG past either edge. Off with toggle_hmd (`enabled`).

    What's on it, in degrees off the line of sight (`Hmd::symbology`):
    - a small cross in the middle;
    - the bearing where the head points, boxed above it; the airspeed (calibrated knots) boxed left of it and the
      altitude (feet) boxed right of it - as the HUD reads them;
    - with a lock, a box on the target where it is in the view - or, while it's out of view, an arrow out from
      the cross pointing the way to turn;
    - in the Fox-2 mode (a heat-seeker selected), unlocked: the helmet is the seeker's boresight (it cues the
      seeker where the pilot looks - see FireControl::cue): a diamond in the middle inside a circle the size of
      the seeker's field of view, what's in the circle is what locks. Past the missile's gimbal limit that's
      crossed out instead - it can't look there, and rests back on the nose.
*/

use nalgebra::{UnitQuaternion, Vector2, Vector3};
use pankarta_software::prelude::App;

use crate::prefabs::aircraft::avionics::fire_control::SEEKER_FIELD_DEG;
use crate::prefabs::aircraft::avionics::hud::{self, deg, on_hud, Align, HudText, Optics, Symbology, COLOR};
use crate::prefabs::aircraft::sensors::sensors::Sensors;
use crate::prefabs::stores::weapon::{Guidance, Seeker};

// The render sets it draws in (in the world, unmasked), registered by the scene and drawn with the HUD
pub const HMD_LINES: &str = "helmet_lines";
pub const HMD_TEXT: &str = "helmet_text"; // not the old scene's "hmd_text": that one's in screen pixels

const FADE_DEG: f32 = 4.0; // past the glass's edge or the sill it fades in over this

// Where things sit, in degrees off the line of sight (x right, y up)
const CROSS_ARM: f32 = 0.5;
const READOUT_OUT: f32 = 11.0; // the speed's and altitude's boxes, either side
const BEARING_UP: f32 = 7.0;
const READOUT_BOX: (f32, f32) = (2.0, 0.6); // half width, half height
const TEXT_SIZE: f32 = 0.9;
const LOCK_HALF: f32 = 1.2;
const DIAMOND_HALF: f32 = 0.6;
const ARROW_OUT: f32 = 4.0;
const ARROW_LENGTH: f32 = 1.6;
const ARROW_HALF_WIDTH: f32 = 0.8;

pub struct Hmd {
    pub enabled: bool,
    /*
        The cockpit's sill, in the jet's frame: how far down (degrees below its level) the pilot sees outside
        before the jet itself is in the way, looking that many degrees round from the nose (either side) - straight
        lines between the points, from the nose round to the tail.
    */
    pub sill: Vec<(f32, f32)>,
}

// The seeker's symbol in the middle of the view, in the Fox-2 mode
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Boresight {
    Seeker,      // the circle and the diamond: it looks where the pilot does
    PastGimbal,  // crossed out: it can't look there
}

// The seeker's lock as the helmet shows it
#[derive(Clone, Copy, Debug)]
pub struct Lock {
    pub direction: Vector3<f32>, // to the target from the eye, in the world
    pub boxed: bool,             // the box on it shows (off in the shoot cue's dark half)
}

impl Hmd {
    pub fn new(sill: Vec<(f32, f32)>) -> Hmd {
        Hmd { enabled: true, sill }
    }

    // The F-16's: the bubble canopy sits high, the sill low along the sides
    pub fn f16() -> Hmd {
        Hmd::new(vec![
            (0.0, -14.0), // over the nose: the instrument panel below the HUD
            (30.0, -20.0),
            (60.0, -35.0),
            (90.0, -42.0), // straight out to the side, over the canopy rail
            (120.0, -35.0),
            (150.0, -20.0),
            (180.0, -10.0), // behind: the seat and the spine
        ])
    }

    /*
        How much of it shows (0 to 1) with the eye at `eye` looking along `look` (both in the jet's frame, nose -Z):
        none on the HUD's glass or below the sill, all of it FADE_DEG clear of both.
    */
    pub fn visibility(&self, optics: &Optics, eye: Vector3<f32>, look: Vector3<f32>) -> f32 {
        if !self.enabled {
            return 0.0;
        }
        let Some(look) = look.try_normalize(1e-6) else { return 0.0 };
        // Looking away from the glass altogether (sideways or behind): well off it
        let off_glass = on_hud(look).map_or(90.0, |point| degrees_outside(&optics.glass_seen(eye), point));
        let azimuth = look.x.atan2(-look.z).to_degrees();
        let elevation = look.y.clamp(-1.0, 1.0).asin().to_degrees();
        let over_sill = sill_elevation(&self.sill, azimuth).map_or(90.0, |sill| elevation - sill);
        (off_glass / FADE_DEG).clamp(0.0, 1.0) * (over_sill / FADE_DEG).clamp(0.0, 1.0)
    }

    /*
        The seeker's symbol for where the head looks (`look`, a world direction) - with `seeker` the selected
        missile's, only a heat-seeker's, and only unlocked or past its gimbal limit off the `nose` (world).
    */
    pub fn boresight(
        seeker: Option<&Guidance>,
        locked: bool,
        nose: Vector3<f32>,
        look: Vector3<f32>,
    ) -> Option<Boresight> {
        let seeker = seeker.filter(|seeker| seeker.seeker == Seeker::InfraRed)?;
        if nose.angle(&look).to_degrees() > seeker.gimbal_limit_deg {
            Some(Boresight::PastGimbal)
        } else {
            (!locked).then_some(Boresight::Seeker)
        }
    }

    /*
        The picture on the head's tangent plane (x right, y up: the tangent of the angle off the line of sight).
        `head`: where the head is turned (the camera's rotation, looking -Z); `half_view`: the tangents of half the
        view's width and height, for what's in view.
    */
    pub fn symbology(
        sensors: &Sensors,
        head: UnitQuaternion<f32>,
        half_view: Vector2<f32>,
        boresight: Option<Boresight>,
        lock: Option<Lock>,
        fox2: bool,
    ) -> Symbology {
        let mut picture = Symbology::default();
        let at = |x: f32, y: f32| Vector2::new(deg(x), deg(y));

        // The cross, following the view: the seeker's line of sight, so only while there's a heat-seeker to cue
        if fox2 {
            picture.line(at(-CROSS_ARM, 0.0), at(CROSS_ARM, 0.0));
            picture.line(at(0.0, -CROSS_ARM), at(0.0, CROSS_ARM));
        }

        // The bearing where the head points (straight up or down: the jet's), the speed and the altitude, boxed
        let look = head * -Vector3::z();
        let bearing = Vector3::new(look.x, 0.0, look.z)
            .try_normalize(1e-3)
            .map_or(sensors.heading, |level| level.x.atan2(-level.z).to_degrees());
        let bearing = (bearing.rem_euclid(360.0).round() as i32) % 360;
        let feet = sensors.pressure_altitude * hud::FEET_PER_M;
        let readouts = [
            (at(0.0, BEARING_UP), format!("{bearing:03}")),
            (at(-READOUT_OUT, 0.0), format!("{:.0}", (sensors.calibrated_airspeed * hud::KNOTS_PER_MS).max(0.0))),
            (at(READOUT_OUT, 0.0), hud::thousands((feet / 10.0).round() as i32 * 10)),
        ];
        for (center, text) in readouts {
            picture.rectangle(center, Vector2::new(deg(READOUT_BOX.0), deg(READOUT_BOX.1)));
            picture.texts.push(HudText { at: center, text, size: TEXT_SIZE, align: Align::Center, tilt: 0.0 });
        }

        match boresight {
            Some(Boresight::Seeker) => {
                picture.circle(Vector2::zeros(), deg(SEEKER_FIELD_DEG), 40);
                let half = deg(DIAMOND_HALF);
                picture.path(&[
                    Vector2::new(0.0, half),
                    Vector2::new(half, 0.0),
                    Vector2::new(0.0, -half),
                    Vector2::new(-half, 0.0),
                    Vector2::new(0.0, half),
                ]);
            }
            Some(Boresight::PastGimbal) => {
                let reach = deg(CROSS_ARM * 1.6);
                picture.line(Vector2::new(-reach, -reach), Vector2::new(reach, reach));
                picture.line(Vector2::new(-reach, reach), Vector2::new(reach, -reach));
            }
            None => {}
        }

        // The lock: a box on it in view, or an arrow from the cross the way to turn (straight behind: down)
        if let Some(lock) = lock {
            let seen = head.inverse() * lock.direction;
            let in_view = on_hud(seen).filter(|point| point.x.abs() <= half_view.x && point.y.abs() <= half_view.y);
            match in_view {
                Some(center) => {
                    if lock.boxed {
                        picture.rectangle(center, Vector2::new(deg(LOCK_HALF), deg(LOCK_HALF)));
                    }
                }
                None => {
                    let way = Vector2::new(seen.x, seen.y).try_normalize(1e-6).unwrap_or(-Vector2::y());
                    let middle = way * deg(ARROW_OUT);
                    let across = Vector2::new(-way.y, way.x);
                    let (length, half_width) = (deg(ARROW_LENGTH), deg(ARROW_HALF_WIDTH));
                    let tip = middle + way * length / 2.0;
                    let base = middle - way * length / 2.0;
                    picture.path(&[tip, base + across * half_width, base - across * half_width, tip]);
                }
            }
        }
        picture
    }
}

// How far `point` is outside the convex `area` (degrees, about - negative inside), both on a tangent plane
fn degrees_outside(area: &[Vector2<f32>], point: Vector2<f32>) -> f32 {
    if area.len() < 3 {
        return 90.0;
    }
    let middle = area.iter().sum::<Vector2<f32>>() / area.len() as f32;
    let mut inside = f32::MAX;
    for (index, &from) in area.iter().enumerate() {
        let along = area[(index + 1) % area.len()] - from;
        let Some(normal) = Vector2::new(-along.y, along.x).try_normalize(1e-9) else {
            continue;
        };
        let normal = if normal.dot(&(middle - from)) < 0.0 { -normal } else { normal };
        inside = inside.min(normal.dot(&(point - from)));
    }
    -inside.atan().to_degrees()
}

/*
    How far down (degrees, negative below the jet's level) the pilot sees outside looking `azimuth` degrees round
    from the nose (either side) - along the sill's points, straight between them; past either end, the end's. None
    without a sill: nothing of the jet blocks the view.
*/
fn sill_elevation(sill: &[(f32, f32)], azimuth: f32) -> Option<f32> {
    let azimuth = azimuth.abs().min(180.0);
    let first = sill.first()?;
    if azimuth <= first.0 {
        return Some(first.1);
    }
    for pair in sill.windows(2) {
        let ((a0, e0), (a1, e1)) = (pair[0], pair[1]);
        if azimuth <= a1 {
            let t = if a1 > a0 { (azimuth - a0) / (a1 - a0) } else { 1.0 };
            return Some(e0 + (e1 - e0) * t);
        }
    }
    sill.last().map(|last| last.1)
}

/*
    The picture at infinity, fixed to the head: from `eye` (the world) turned `head`, faded by `alpha`. Nothing is
    drawn at 0.
*/
pub fn draw(app: &mut App, picture: &Symbology, eye: Vector3<f32>, head: UnitQuaternion<f32>, fovy: f32, alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    let color = [COLOR[0], COLOR[1], COLOR[2], COLOR[3] * alpha];
    let width = hud::line_width(app, fovy);
    hud::collimated(app, picture, (HMD_LINES, HMD_TEXT), None, eye, head, color, width);
}

// Empties its sets: nothing shows unless it's drawn again this frame
pub fn clear(app: &mut App) {
    if let Some(lines) = app.visuals.render_sets.get_lines_mut(HMD_LINES) {
        lines.dynamic.clear();
    }
    if let Some(text) = app.visuals.render_sets.get_text_mut(HMD_TEXT) {
        text.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn optics() -> Optics {
        hud::Hud::f16().optics
    }

    // The F-16's cockpit eye (see presets::f16): the HUD's glass ~40 cm ahead and a little below
    fn eye() -> Vector3<f32> {
        Vector3::new(0.0, 0.97, -6.485)
    }

    #[test]
    fn it_is_off_through_the_hud_glass() {
        let hmd = Hmd::f16();
        let through_glass = Vector3::new(0.0, 0.94, -6.86) - eye();
        assert_eq!(hmd.visibility(&optics(), eye(), through_glass), 0.0);
    }

    #[test]
    fn it_is_on_looking_out_the_side_of_the_canopy() {
        let hmd = Hmd::f16();
        let out_the_side = Vector3::new(1.0, 0.1, -0.3);
        assert_eq!(hmd.visibility(&optics(), eye(), out_the_side), 1.0);
    }

    #[test]
    fn it_is_off_looking_at_the_floor_or_the_panel() {
        let hmd = Hmd::f16();
        let at_the_floor = Vector3::new(0.1, -1.0, -0.2);
        assert_eq!(hmd.visibility(&optics(), eye(), at_the_floor), 0.0);
        let at_the_console = Vector3::new(1.0, -1.2, 0.0); // 50 deg down, straight to the side
        assert_eq!(hmd.visibility(&optics(), eye(), at_the_console), 0.0);
    }

    #[test]
    fn it_is_off_when_switched_off() {
        let mut hmd = Hmd::f16();
        hmd.enabled = false;
        assert_eq!(hmd.visibility(&optics(), eye(), Vector3::new(1.0, 0.1, -0.3)), 0.0);
    }

    #[test]
    fn the_sill_runs_straight_between_its_points() {
        let sill = [(0.0, -10.0), (90.0, -40.0), (180.0, -10.0)];
        assert_eq!(sill_elevation(&sill, 45.0), Some(-25.0));
        assert_eq!(sill_elevation(&sill, -90.0), Some(-40.0), "either side");
        assert_eq!(sill_elevation(&[], 45.0), None);
    }
}
