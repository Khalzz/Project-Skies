/*
    Where a radar's beam went: the patches of sky it swept, as azimuth/elevation ranges round its antenna's mount.

    Every radar answers the same question each frame - "which slices of sky did the beam pass over?" - and the
    contact table (contacts.rs) paints whatever is inside them. Only how the beam moves differs:
    - the ground radar's antenna spins round (a `Spin`: a tall fan from the horizon up, see ground_unit/radar.rs);
    - a fighter's radar runs a `Raster`: back and forth across the nose, one bar (row) a sweep, stepping down a
      bar at each end, then back to the top.
    - `Stare`: the beam held on one point, a small cone round it every frame - a missile's seeker on what it's
      after.

    Angles are radians in the mount's frame: +Z is the boresight (where the antenna points with no deflection),
    azimuth = x.atan2(z) (+ toward the mount's +X), elevation = y.atan2(horizontal) (+ up).
*/

use std::f32::consts::TAU;

use nalgebra::Vector3;

// The most edges a raster's beam is let turn at in one frame: past it a long frame (a hitch) is cut short instead
// of looping round and round a tiny scan
const MAX_TURNS_A_FRAME: u32 = 16;

/// Azimuth and elevation (rad) of `direction`, in the mount's frame.
pub fn angles(direction: Vector3<f32>) -> (f32, f32) {
    (direction.x.atan2(direction.z), direction.y.atan2(direction.x.hypot(direction.z)))
}

/// The unit direction at azimuth `az` and elevation `el` (rad), in the mount's frame.
pub fn direction(az: f32, el: f32) -> Vector3<f32> {
    Vector3::new(az.sin() * el.cos(), el.sin(), az.cos() * el.cos())
}

/// A slice of sky the beam passed over this frame: from azimuth `az_from` to `az_to` (signed: the way it turned,
/// not wrapped, so a spinning antenna's slice can cross behind it), between `el_low` and `el_high`, widened by the
/// beam's `half_width` on both ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sweep {
    pub az_from: f32,
    pub az_to: f32,
    pub el_low: f32,
    pub el_high: f32,
    pub half_width: f32,
}

impl Sweep {
    /// Whether something at azimuth `az` and elevation `el` was inside it.
    pub fn covers(&self, az: f32, el: f32) -> bool {
        if !(self.el_low..=self.el_high).contains(&el) {
            return false;
        }
        let travel = self.az_to - self.az_from;
        // How far round from where the beam started, the way it turned (0..2π)
        let along = ((az - self.az_from) * travel.signum()).rem_euclid(TAU);
        along <= travel.abs() + self.half_width || along >= TAU - self.half_width
    }
}

/// A fighter's search scan: the beam goes back and forth `half_width` either side of `center`'s azimuth, one bar a
/// sweep, the bars `bar_spacing` apart round `center`'s elevation, top bar first.
#[derive(Clone, Debug)]
pub struct Raster {
    /// Azimuth and elevation (rad) of the scan's middle: moved by the pilot, kept inside the gimbal.
    pub center: (f32, f32),
    pub half_width: f32,
    pub bars: u32,
    pub bar_spacing: f32,
    /// How fast the beam sweeps (rad/s).
    pub speed: f32,
    /// The beam's full width and height (rad).
    pub beam: (f32, f32),
    /// Where the beam is along the bar, from `center`'s azimuth (rad).
    az: f32,
    /// Which way it's sweeping: +1 or -1.
    going: f32,
    /// The bar it's on, 0 the top one.
    bar: u32,
}

impl Raster {
    pub fn new(half_width: f32, bars: u32, bar_spacing: f32, speed: f32, beam: (f32, f32)) -> Raster {
        Raster {
            center: (0.0, 0.0),
            half_width,
            bars: bars.max(1),
            bar_spacing,
            speed,
            beam,
            az: -half_width,
            going: 1.0,
            bar: 0,
        }
    }

    /// The elevation (rad) of bar `bar`, 0 the top one.
    pub fn bar_elevation(&self, bar: u32) -> f32 {
        self.center.1 + ((self.bars - 1) as f32 / 2.0 - bar as f32) * self.bar_spacing
    }

    /// Where the beam points now: azimuth and elevation (rad).
    pub fn beam_angles(&self) -> (f32, f32) {
        (self.center.0 + self.az, self.bar_elevation(self.bar))
    }

    /// The bar the beam is on, 0 the top one.
    pub fn bar(&self) -> u32 {
        self.bar
    }

    /// How long (s) the beam takes to cover the whole scan once: every bar swept end to end. What a contact
    /// waits between two paints, so how fast the picture refreshes - a wide scan sees more, a narrow one sees it
    /// more often.
    pub fn frame_time(&self) -> f32 {
        (self.bars as f32 * 2.0 * self.half_width / self.speed.max(1e-3)).max(1e-3)
    }

    /// How far (rad) the scan reaches from its center: across (to the beam's edge) and up or down.
    pub fn extent(&self) -> (f32, f32) {
        (
            self.half_width + self.beam.0 / 2.0,
            (self.bars - 1) as f32 / 2.0 * self.bar_spacing + self.beam.1 / 2.0,
        )
    }

    /// A new width and bar count, the beam staying on the scan (at the nearest end, on the last bar if it's past
    /// the new ones).
    pub fn set_scan(&mut self, half_width: f32, bars: u32) {
        self.half_width = half_width;
        self.bars = bars.max(1);
        self.az = self.az.clamp(-half_width, half_width);
        self.bar = self.bar.min(self.bars - 1);
    }

    /// Keeps the whole scan inside the antenna's `gimbal` (rad off the boresight): the center slides in, so its
    /// edge sits on the gimbal's.
    pub fn keep_inside(&mut self, gimbal: f32) {
        let (across, up) = self.extent();
        let room_across = (gimbal - across).max(0.0);
        let room_up = (gimbal - up).max(0.0);
        self.center.0 = self.center.0.clamp(-room_across, room_across);
        self.center.1 = self.center.1.clamp(-room_up, room_up);
    }

    /// Moves the beam on by `delta_time` (s): the slices it swept, one for each bar it was on.
    pub fn advance(&mut self, delta_time: f32) -> Vec<Sweep> {
        let mut left = self.speed * delta_time.max(0.0);
        let mut sweeps = Vec::new();
        for _ in 0..MAX_TURNS_A_FRAME {
            let edge = self.going * self.half_width;
            let room = (edge - self.az).abs();
            let step = left.min(room);
            let from = self.az;
            self.az += self.going * step;
            left -= step;
            let el = self.bar_elevation(self.bar);
            sweeps.push(Sweep {
                az_from: self.center.0 + from,
                az_to: self.center.0 + self.az,
                el_low: el - self.beam.1 / 2.0,
                el_high: el + self.beam.1 / 2.0,
                half_width: self.beam.0 / 2.0,
            });
            // At the end of the bar: back the other way, on the next bar down (the top one after the last)
            if step >= room {
                self.az = edge;
                self.going = -self.going;
                self.bar = (self.bar + 1) % self.bars;
            }
            if left <= 1e-6 {
                break;
            }
        }
        sweeps
    }
}

// An antenna turning round and round at `speed`, its beam a fan `half_width` either side, from `elevation`'s low
// edge up to its high one
#[derive(Clone, Debug)]
pub struct Spin {
    pub heading: f32, // rad: where it points now, round the mount's +Y from its +Z
    pub speed: f32, // rad/s, + toward the mount's +X
    pub half_width: f32, // rad
    pub elevation: (f32, f32), // rad: the fan's bottom and top
}

impl Spin {
    pub fn new(speed: f32, half_width: f32, elevation: (f32, f32)) -> Spin {
        Spin { heading: 0.0, speed, half_width, elevation }
    }

    // How long (s) it takes to go round once
    pub fn frame_time(&self) -> f32 {
        (TAU / self.speed.abs().max(1e-3)).max(1e-3)
    }

    // Turns on by `delta_time` (s): the slice it turned through
    pub fn advance(&mut self, delta_time: f32) -> Vec<Sweep> {
        let from = self.heading;
        let to = from + self.speed * delta_time.max(0.0);
        // Kept round 0..2π - the slice itself isn't wrapped, so it can cross behind
        self.heading = to.rem_euclid(TAU);
        vec![Sweep { az_from: from, az_to: to, el_low: self.elevation.0, el_high: self.elevation.1, half_width: self.half_width }]
    }
}

// The beam held on one point - `center`, azimuth and elevation in the mount's frame - covering `half_cone` round it
// every frame. Only what's that close to where it's pointed is seen: it has to be told where to look.
#[derive(Clone, Debug)]
pub struct Stare {
    pub center: (f32, f32), // rad
    pub half_cone: f32, // rad
    pub revisit: f32, // s: how often a paint counts as a new look - what the contact table takes as its frame time
}

impl Stare {
    pub fn new(half_cone: f32, revisit: f32) -> Stare {
        Stare { center: (0.0, 0.0), half_cone, revisit }
    }

    // Pointed at `direction`, in the mount's frame
    pub fn point(&mut self, direction: Vector3<f32>) {
        self.center = angles(direction);
    }

    pub fn frame_time(&self) -> f32 {
        self.revisit.max(1e-3)
    }

    // This frame's look: the cone round where it's pointed, whatever `delta_time` was
    pub fn advance(&mut self, _delta_time: f32) -> Vec<Sweep> {
        let (az, el) = self.center;
        vec![Sweep { az_from: az, az_to: az, el_low: el - self.half_cone, el_high: el + self.half_cone, half_width: self.half_cone }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deg(value: f32) -> f32 {
        value.to_radians()
    }

    #[test]
    fn angles_and_direction_are_the_same_thing() {
        let (az, el) = angles(direction(deg(25.0), deg(-10.0)));
        assert!((az - deg(25.0)).abs() < 1e-5 && (el - deg(-10.0)).abs() < 1e-5);
    }

    #[test]
    fn a_sweep_covers_what_it_passed_over_and_the_beams_edges() {
        let sweep = Sweep { az_from: deg(-5.0), az_to: deg(5.0), el_low: deg(-2.0), el_high: deg(2.0), half_width: deg(1.0) };
        assert!(sweep.covers(deg(0.0), deg(0.0)));
        assert!(sweep.covers(deg(5.8), deg(1.0)), "inside the beam's width past the end");
        assert!(!sweep.covers(deg(7.0), deg(0.0)), "past the beam");
        assert!(!sweep.covers(deg(0.0), deg(3.0)), "above the bar");
        // Turning the other way is the same slice
        let back = Sweep { az_from: deg(5.0), az_to: deg(-5.0), ..sweep };
        assert!(back.covers(deg(-3.0), deg(0.0)) && !back.covers(deg(8.0), deg(0.0)));
    }

    #[test]
    fn a_spinning_antennas_sweep_crosses_behind_it() {
        // From 179 deg round past 180 to -179 (181)
        let sweep = Sweep { az_from: deg(179.0), az_to: deg(181.0), el_low: 0.0, el_high: deg(50.0), half_width: deg(0.5) };
        assert!(sweep.covers(deg(-179.5), deg(10.0)));
        assert!(!sweep.covers(deg(0.0), deg(10.0)));
    }

    #[test]
    fn the_raster_sweeps_every_bar_then_starts_again() {
        // ±30 deg, 4 bars, 120 deg/s: one bar in 0.5 s, the whole scan in 2 s
        let mut raster = Raster::new(deg(30.0), 4, deg(3.5), deg(120.0), (deg(4.0), deg(4.0)));
        assert!((raster.frame_time() - 2.0).abs() < 1e-4);
        let mut bars_seen = Vec::new();
        for _ in 0..210 {
            raster.advance(0.01);
            if bars_seen.last() != Some(&raster.bar()) {
                bars_seen.push(raster.bar());
            }
        }
        assert_eq!(bars_seen, vec![0, 1, 2, 3, 0], "top to bottom, then the top again");
        // Every point of the scan was swept in one frame time
        let mut raster = Raster::new(deg(30.0), 4, deg(3.5), deg(120.0), (deg(4.0), deg(4.0)));
        let sweeps: Vec<Sweep> = (0..200).flat_map(|_| raster.advance(0.01)).collect();
        for az in [-30.0, -12.0, 0.0, 17.0, 30.0] {
            for el in [-5.0, -1.7, 1.7, 5.0] {
                assert!(sweeps.iter().any(|sweep| sweep.covers(deg(az), deg(el))), "missed {az}, {el}");
            }
        }
        assert!(!sweeps.iter().any(|sweep| sweep.covers(deg(40.0), 0.0)), "nothing outside it");
    }

    #[test]
    fn a_long_frame_turns_at_the_edges_instead_of_running_past_them() {
        let mut raster = Raster::new(deg(10.0), 2, deg(3.0), deg(100.0), (deg(3.0), deg(3.0)));
        let sweeps = raster.advance(0.5); // 50 deg of travel on a 20 deg wide scan
        assert!(sweeps.len() >= 3);
        assert!(raster.beam_angles().0.abs() <= deg(10.0) + 1e-5);
    }

    #[test]
    fn a_spin_covers_all_the_way_round_once_a_turn() {
        // 180 deg/s, ±1.5 deg, the horizon up to 55 deg: round in 2 s
        let mut spin = Spin::new(deg(180.0), deg(1.5), (0.0, deg(55.0)));
        assert!((spin.frame_time() - 2.0).abs() < 1e-4);
        let sweeps: Vec<Sweep> = (0..200).flat_map(|_| spin.advance(0.01)).collect();
        for az in [-170.0, -90.0, 0.0, 45.0, 179.0] {
            assert!(sweeps.iter().any(|sweep| sweep.covers(deg(az), deg(10.0))), "missed {az}");
        }
        assert!(!sweeps.iter().any(|sweep| sweep.covers(0.0, deg(-5.0))), "nothing under the horizon");
        assert!(spin.heading.abs() < 1e-3 || (spin.heading - TAU).abs() < 1e-3, "back where it started");
    }

    #[test]
    fn a_stare_only_sees_round_where_its_pointed() {
        let mut stare = Stare::new(deg(3.0), 0.1);
        stare.point(direction(deg(20.0), deg(-5.0)));
        let sweeps = stare.advance(0.01);
        assert!(sweeps.iter().any(|sweep| sweep.covers(deg(21.0), deg(-4.0))));
        assert!(!sweeps.iter().any(|sweep| sweep.covers(deg(25.0), deg(-5.0))), "past the cone across");
        assert!(!sweeps.iter().any(|sweep| sweep.covers(deg(20.0), deg(0.0))), "past the cone up");
    }

    #[test]
    fn the_scan_stays_inside_the_gimbal() {
        let mut raster = Raster::new(deg(30.0), 4, deg(3.5), deg(120.0), (deg(4.0), deg(4.0)));
        raster.center = (deg(50.0), deg(70.0));
        raster.keep_inside(deg(60.0));
        let (across, up) = raster.extent();
        assert!(raster.center.0 + across <= deg(60.0) + 1e-5);
        assert!(raster.center.1 + up <= deg(60.0) + 1e-5);
    }
}
