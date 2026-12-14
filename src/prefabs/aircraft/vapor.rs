/*
    Condensation: the cloud over the wings when the jet pulls hard, the streaks its wingtips leave behind, and the
    cone around it near the speed of sound.

    The air over a lifting wing is at a lower pressure, so it expands and cools; cooled past its dew point, its water
    turns to cloud. So it takes a hard pull in humid air, and it's thinner the less water the air has: up high, where
    it's cold, hardly any.

    - Over the wings (moves with the jet): a stack of thin sheets over each fixed wing, built here from its planform,
      drawn by assets/shaders/vapor.wgsl. Its look is tuned in vapor.ron, live while the game runs.
    - The vapor cone (moves with the jet): near Mach 1 the air speeds up past the speed of sound around the jet's
      thickest part, expanding and cooling, until a shock wave squeezes it back and the cloud ends at once. Nested
      shells around the body, drawn by assets/shaders/vapor_cone.wgsl (its look in vapor_cone.ron).
    - Off the wingtips (stays behind in the air): one of the engine's trails at each tip.

    Each is a child node of the aircraft's, sitting right on it, so it's all in the aircraft's space.
*/

use std::f32::consts::TAU;

use nalgebra::Vector3;
use pankarta_software::asset_manager::ModelVertex;
use pankarta_software::particles::{Emitter, TrailEffect};
use pankarta_software::prelude::*;

use crate::prefabs::aircraft::airframe::wings::body::Motion;
use crate::prefabs::aircraft::airframe::wings::surface::Surface;
use crate::prefabs::aircraft::sensors::sensors::Sensors;
use crate::prefabs::world::atmosphere::Air;

const SHADER: &str = "vapor"; // assets/shaders/vapor.wgsl
const CONE_SHADER: &str = "vapor_cone"; // assets/shaders/vapor_cone.wgsl
const CONE: &str = "vapor-cone"; // its node

// How much the wing lifts for its angle of attack: Cl = LIFT_SLOPE·sin(alpha), up to MAX_LIFT
const LIFT_SLOPE: f32 = 4.5;
const MAX_LIFT: f32 = 1.6;
const SUCTION_SHARE: f32 = 0.7; // of the lift, made by the low pressure over the wing (the rest pushes from below)
const TIP_SUCTION: f32 = 1.25; // the pressure drop in a tip vortex's core, next to the one over the wing
const EXPANSION: f32 = 0.2857; // (γ - 1)/γ: how the air's temperature follows its pressure
// K past the dew point at which each is as thick as it gets
const WING_FULL: f32 = 12.0;
const TIP_FULL: f32 = 6.0;
const PLENTY: f32 = 800.0; // Pa of water vapor from which there's enough for a thick cloud
const ANSWER: f32 = 0.12; // seconds it takes to form or clear
const HIDDEN: f32 = 0.01; // less than this isn't drawn at all

// The sheets: how many, the lowest and highest over the wing (m), the part of the span they start at (the fuselage
// is inboard of it) and how far back they reach, in chords
const LAYERS: usize = 6;
const LOWEST: f32 = 0.04;
const HIGHEST: f32 = 0.5;
const INBOARD: f32 = 0.2;
const REACH: f32 = 1.3;
const ALONG_SPAN: usize = 8;
const ALONG_CHORD: usize = 12;

// The cone: the Mach numbers it forms between and the ones it clears between, how far the pressure drops inside it
// (a share of the dynamic pressure) and the K past the dew point at which it's as thick as it gets
const CONE_FORMS: (f32, f32) = (0.95, 0.975);
const CONE_CLEARS: (f32, f32) = (1.01, 1.04);
const CONE_SUCTION: f32 = 0.4;
const CONE_FULL: f32 = 14.0;
const CONE_FLICKER: f32 = 0.35; // how much of it comes and goes with the small changes in the air
const CONE_ANSWER: f32 = 0.04; // seconds it takes to form or clear: it snaps on and off
// The air's more humid in patches, so it comes in bursts: how long they are (m, two sizes mixed so they never
// repeat), and how humid one has to be to show it, 0..1, right at Mach 1 (higher: fewer and shorter bursts)
const PATCHES: (f32, f32) = (150.0, 100.0);
const PATCH_NEEDED: f32 = 0.55;
const CONE_LONGEST: f32 = 0.8; // seconds a burst lasts at most, however big the patch
const PATCH_LEFT: f32 = 0.04; // how much drier than that it gets before it clears, so it doesn't chatter at the edge
const CONE_TRAVEL: (f32, f32) = (-0.6, 1.2); // m its shock moves back along the jet, from forming to cleared
// Its shells: how many, the radius in front (m), how wide the innermost gets next to the outermost, how far past
// the wingtips that one reaches, and how far ahead of and behind the wings it starts and ends (m)
const CONE_LAYERS: usize = 6;
const CONE_FRONT: f32 = 0.9;
const CONE_INNERMOST: f32 = 0.5;
const CONE_PAST_TIPS: f32 = 1.1;
const CONE_PAST_WINGS: (f32, f32) = (0.3, 0.9);
const CONE_AROUND: usize = 40;
const CONE_ALONG: usize = 10;

#[derive(Default)]
pub struct Vapor {
    pub wings: f32, // how thick it is over the wings, 0..1
    pub tips: f32,  // the same for the wingtips' streaks
    pub cone: f32,  // and for the cone around it near Mach 1
    mach: f32,
    time: f32,  // seconds, what the cone flickers by
    flown: f32, // m through the air, where it is among its humid patches
    in_patch: bool, // in one humid enough for the cone
    patch_time: f32, // seconds since it got into it
    children: Vec<String>, // the child nodes' names, the sheets and then the trails
}

impl Vapor {
    // Adds its nodes to the aircraft's: one sheet stack and one trail for each wing, and the cone around them
    pub fn attach(&mut self, mut node: Node, surfaces: &[Surface], app: &mut App) -> Node {
        for (index, wing) in surfaces.iter().filter(|surface| is_wing(surface)).enumerate() {
            let mesh = mesh_name(wing);
            let (vertices, indices) = sheets(wing);
            // Every aircraft with this wing draws the same mesh: refused when another one added it already
            let _ = app.assets.add_mesh(mesh.clone(), vertices, indices);

            // Spawned shown (with nothing to see), so it's loaded with the scene and not on the first hard pull
            let cloud = format!("vapor-{index}");
            node = node.with_child(cloud_node(&cloud, mesh, SHADER));

            let trail = format!("vapor-tip-{index}");
            let planform = &wing.body.planform;
            let [_, _, tip, _] = planform.corners(); // its trailing edge
            node = node.with_child(
                Node::new(trail.clone())
                    .with_property(Transform3D { position: wing.on_aircraft(tip), ..Default::default() })
                    .with_property(Emitter::trail(tip_streak()).disabled()),
            );
            self.children.extend([cloud, trail]);
        }

        if let Some(cone) = Cone::around(surfaces) {
            let mesh = format!("vapor cone {cone:?}");
            let (vertices, indices) = cone.shells();
            let _ = app.assets.add_mesh(mesh.clone(), vertices, indices);
            node = node.with_child(cloud_node(CONE, mesh, CONE_SHADER));
        }
        node
    }

    // Once per physics step: how much there is, from how the jet flies and the air it's in
    pub fn step(&mut self, sensors: &Sensors, air: &Air, dt: f32) {
        let (wings, tips) = condensation(sensors.alpha, sensors.dynamic_pressure, air);
        let answer = 1.0 - (-dt / ANSWER).exp();
        self.wings += (wings - self.wings) * answer;
        self.tips += (tips - self.tips) * answer;

        self.mach = sensors.mach;
        self.time = (self.time + dt) % 1000.0;
        self.flown = (self.flown + sensors.airspeed * dt) % 1_000_000.0;
        // There or not, nothing in between: it snaps on and off however slowly the jet speeds up
        let needed = patch_needed(sensors.mach) - if self.in_patch { PATCH_LEFT } else { 0.0 };
        self.in_patch = patch(self.flown) > needed;
        self.patch_time = if self.in_patch { self.patch_time + dt } else { 0.0 };
        let cone = if self.in_patch && self.patch_time < CONE_LONGEST { transonic_condensation(sensors.dynamic_pressure, air) } else { 0.0 };
        self.cone += (cone * flicker(self.time) - self.cone) * (1.0 - (-dt / CONE_ANSWER).exp());
    }

    // None at all from now on (a wreck): every sheet, streak and the cone gone at once
    pub fn clear(&mut self) {
        self.wings = 0.0;
        self.tips = 0.0;
        self.cone = 0.0;
    }

    // Once per frame: its nodes as thick as it is
    pub fn place(&self, id: &str, scene: &mut SceneAccess) {
        for name in &self.children {
            let Some(child) = scene.child_mut(id, name) else { continue };
            if let Some(mesh) = child.get_property_mut::<Mesh>() {
                show(mesh, self.wings);
            }
            if let Some(emitter) = child.get_property_mut::<Emitter>() {
                emitter.enabled = self.tips > HIDDEN;
                emitter.intensity = self.tips;
            }
        }

        let cone = scene.child_mut(id, CONE).and_then(|child| child.get_property_mut::<Mesh>());
        if let Some(mesh) = cone {
            show(mesh, self.cone);
            // The faster, the farther back the shock it ends at
            let t = ((self.mach - CONE_FORMS.0) / (CONE_CLEARS.1 - CONE_FORMS.0)).clamp(0.0, 1.0);
            mesh.transform.position.z = CONE_TRAVEL.0 + (CONE_TRAVEL.1 - CONE_TRAVEL.0) * t;
        }
    }
}

fn cloud_node(name: &str, mesh: String, shader: &str) -> Node {
    Node::new(name).with_property(Transform3D::default()).with_property(
        Mesh::custom(mesh)
            .material(Material::shader(shader).param("strength", 0.0))
            .casts_shadows(false)
            .receives_shadows(false),
    )
}

fn show(mesh: &mut Mesh, strength: f32) {
    mesh.visible = strength > HIDDEN;
    if let Some(material) = &mut mesh.material {
        material.set("strength", strength);
    }
}

// How thick it is over the wings and off their tips, 0..1, flying at `alpha` (deg) with `dynamic_pressure` (Pa)
fn condensation(alpha: f32, dynamic_pressure: f32, air: &Air) -> (f32, f32) {
    let lift = (LIFT_SLOPE * alpha.clamp(-90.0, 90.0).to_radians().sin()).clamp(-MAX_LIFT, MAX_LIFT);
    let drop = lift * dynamic_pressure * SUCTION_SHARE / air.pressure;
    // Pushing, the low pressure is under the wing: nothing over it, but the tips still roll up their vortices
    (
        thickness(drop, WING_FULL, air),
        thickness(drop.abs() * TIP_SUCTION, TIP_FULL, air),
    )
}

// How humid a patch has to be for the cone to show at `mach`, 0..1: the farther from Mach 1 the more, and none is
// enough (past 1, and what it takes to clear) out of its range
fn patch_needed(mach: f32) -> f32 {
    let between = |(from, to): (f32, f32)| smooth((mach - from) / (to - from));
    let there = between(CONE_FORMS) * (1.0 - between(CONE_CLEARS));
    1.0 + 2.0 * PATCH_LEFT - (1.0 + 2.0 * PATCH_LEFT - PATCH_NEEDED) * there
}

// How thick the cone is in a patch humid enough, 0..1, flying with `dynamic_pressure` (Pa)
fn transonic_condensation(dynamic_pressure: f32, air: &Air) -> f32 {
    thickness(CONE_SUCTION * dynamic_pressure / air.pressure, CONE_FULL, air)
}

// How thick a cloud the air turns into, 0..1, its pressure down by `drop` of what it was: as thick as it gets
// `full` K past its dew point, less with little water in it
fn thickness(drop: f32, full: f32, air: &Air) -> f32 {
    let cooling = air.temperature * (1.0 - (1.0 - drop.clamp(0.0, 0.9)).powf(EXPANSION));
    let past = cooling - (air.temperature - air.dew_point);
    (air.vapor_pressure / PLENTY).sqrt().min(1.0) * smooth(past / full)
}

// How humid the air is next to the rest of it, 0..1, `flown` meters along the way
fn patch(flown: f32) -> f32 {
    let noise = |x: f32, seed: u32| {
        let cell = x.floor();
        let at = |offset: u32| {
            let mut hash = (cell as u32 + offset).wrapping_mul(374_761_393).wrapping_add(seed);
            hash = (hash ^ (hash >> 13)).wrapping_mul(1_274_126_177);
            ((hash ^ (hash >> 16)) & 0xffff) as f32 / 65_535.0
        };
        at(0) + (at(1) - at(0)) * smooth(x - cell)
    };
    noise(flown / PATCHES.0, 1) * 0.5 + noise(flown / PATCHES.1, 2) * 0.5
}

// What's left of the cone at `time`, up to 1: waves that don't line up, so it never looks like it repeats
fn flicker(time: f32) -> f32 {
    let waves = (time * 5.3).sin() * 0.5 + (time * 8.9 + 1.0).sin() * 0.3 + (time * 17.1 + 2.0).sin() * 0.2;
    1.0 - CONE_FLICKER * (0.5 + 0.5 * waves)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// A thin white wisp left hanging where the tip passed, spreading out and fading
fn tip_streak() -> TrailEffect {
    let mut streak = TrailEffect::new()
        .lifetime(4.0)
        .segment_spacing(2.0)
        .width_over_life(0.15, 1.6)
        .color_over_life([1.0, 1.0, 1.0, 0.6], [1.0, 1.0, 1.0, 0.0]);
    streak.soft_fade_distance = 0.1; // it starts right on the wingtip
    streak
}

// A wing: fixed and out to a side (not a stabilator, not the fin)
fn is_wing(surface: &Surface) -> bool {
    matches!(surface.body.motion, Motion::Fixed { .. }) && surface.span_axis.x.abs() > 0.5
}

// The same for the same wing, whichever aircraft it's on
fn mesh_name(wing: &Surface) -> String {
    let planform = &wing.body.planform;
    let shape = [planform.root_chord, planform.tip_chord, planform.span, planform.sweep];
    format!("vapor {shape:?} {:?} {:?}", wing.root.as_slice(), wing.span_axis.as_slice())
}

/*
    The sheets over `wing`, lowest first, in the aircraft's space. Each rises from just over the leading edge to its
    own height a quarter of the way back, and they all reach past the trailing edge.

    Texture coordinates, what the shader goes by: y is 0 at the leading edge and 1 at the sheets' back end. x is
    0 inboard and 1 at the tip, plus 2 for each sheet under it, so a single sheet (x 0..1) is fine too.
*/
fn sheets(wing: &Surface) -> (Vec<ModelVertex>, Vec<u32>) {
    let planform = &wing.body.planform;
    let sweep = planform.sweep.to_radians().tan();
    let up = wing.up();
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    for layer in 0..LAYERS {
        let top = LOWEST + (HIGHEST - LOWEST) * layer as f32 / (LAYERS - 1) as f32;
        let first = vertices.len() as u32;
        for i in 0..=ALONG_SPAN {
            let u = i as f32 / ALONG_SPAN as f32;
            let along = planform.span * (INBOARD + (1.0 - INBOARD) * u);
            let chord = planform.chord_at(along);
            for j in 0..=ALONG_CHORD {
                let v = j as f32 / ALONG_CHORD as f32;
                // Thinner toward the tip, like the wing
                let height = LOWEST + (top - LOWEST) * smooth(v * 4.0) * (1.0 - 0.5 * u);
                let point = wing.on_aircraft((along, along * sweep + chord * REACH * v))
                    + up * (wing.thickness() * chord / 2.0 + height);
                vertices.push(ModelVertex {
                    position: point.into(),
                    tex_coords: [2.0 * layer as f32 + u, v],
                    normal: up.into(),
                });
            }
        }
        indices.extend(grid(first, ALONG_SPAN, ALONG_CHORD));
    }
    (vertices, indices)
}

// The cone's size, in the aircraft's space
#[derive(Debug)]
struct Cone {
    front: f32, // z it starts at
    back: f32,  // z it ends at
    middle: f32, // y of its axis
    radius: f32, // at the back
}

impl Cone {
    // Around the wings, the jet's thickest part; None for an aircraft without any
    fn around(surfaces: &[Surface]) -> Option<Cone> {
        let wings: Vec<&Surface> = surfaces.iter().filter(|surface| is_wing(surface)).collect();
        let corners = || wings.iter().flat_map(|wing| wing.body.planform.corners().map(|corner| wing.on_aircraft(corner)));
        let first = wings.first()?;
        Some(Cone {
            front: corners().map(|corner| corner.z).fold(f32::MAX, f32::min) - CONE_PAST_WINGS.0,
            back: corners().map(|corner| corner.z).fold(f32::MIN, f32::max) + CONE_PAST_WINGS.1,
            middle: first.root.y,
            radius: corners().map(|corner| corner.x.abs()).fold(0.0, f32::max) * CONE_PAST_TIPS,
        })
    }

    /*
        Its shells, the innermost first, each flaring out from the body to its own radius at the back. Texture
        coordinates, what the shader goes by: y is 0 in front and 1 at the back, x is 0..1 around, plus 2 for each
        shell inside it.
    */
    fn shells(&self) -> (Vec<ModelVertex>, Vec<u32>) {
        let length = self.back - self.front;
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for layer in 0..CONE_LAYERS {
            let wide = CONE_INNERMOST + (1.0 - CONE_INNERMOST) * layer as f32 / (CONE_LAYERS - 1) as f32;
            let radius = |v: f32| CONE_FRONT + (self.radius * wide - CONE_FRONT) * v.powf(0.85);
            let first = vertices.len() as u32;
            for i in 0..=CONE_AROUND {
                let u = i as f32 / CONE_AROUND as f32;
                let (sin, cos) = (u * TAU).sin_cos();
                let out = Vector3::new(cos, sin, 0.0);
                for j in 0..=CONE_ALONG {
                    let v = j as f32 / CONE_ALONG as f32;
                    let (before, after) = ((v - 0.05).max(0.0), (v + 0.05).min(1.0));
                    let slope = (radius(after) - radius(before)) / ((after - before) * length);
                    let point = out * radius(v) + Vector3::new(0.0, self.middle, self.front + length * v);
                    vertices.push(ModelVertex {
                        position: point.into(),
                        tex_coords: [2.0 * layer as f32 + u, v],
                        normal: (out - Vector3::z() * slope).normalize().into(),
                    });
                }
            }
            indices.extend(grid(first, CONE_AROUND, CONE_ALONG));
        }
        (vertices, indices)
    }
}

// The triangles of a grid `rows` by `columns` cells, its vertices row by row from `first`. Drawn from both sides, so
// which way round they go doesn't matter
fn grid(first: u32, rows: usize, columns: usize) -> impl Iterator<Item = u32> {
    let row = columns as u32 + 1;
    (0..rows as u32).flat_map(move |i| {
        (0..columns as u32).flat_map(move |j| {
            let corner = first + i * row + j;
            [corner, corner + 1, corner + row, corner + row, corner + 1, corner + row + 1]
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefabs::aircraft::aircraft::Aircraft;
    use crate::prefabs::world::atmosphere::Atmosphere;

    // In level flight or a turn at `g`, at `speed` (m/s) and `height` (m): the angle of attack that takes
    fn at(g: f32, speed: f32, height: f32, humidity: f32) -> (f32, f32) {
        let air = Atmosphere::STANDARD.with_humidity(humidity).air_at(height);
        let dynamic_pressure = 0.5 * air.density * speed * speed;
        let lift = g * 11_900.0 * 9.81 / (27.87 * dynamic_pressure);
        condensation((lift / LIFT_SLOPE).asin().to_degrees(), dynamic_pressure, &air)
    }

    #[test]
    fn it_takes_a_hard_pull_in_humid_air() {
        assert_eq!(at(1.0, 200.0, 300.0, 0.65), (0.0, 0.0), "level");
        assert_eq!(at(1.0, 80.0, 50.0, 0.65), (0.0, 0.0), "on approach");
        let (wings, tips) = at(4.0, 220.0, 300.0, 0.65);
        assert!(wings > 0.0 && wings < tips, "the tips show first: {wings} {tips}");
        let (wings, tips) = at(8.0, 270.0, 300.0, 0.65);
        assert!(wings > 0.7 && tips > 0.95, "{wings} {tips}");
        assert_eq!(at(4.0, 220.0, 300.0, 0.15), (0.0, 0.0), "dry air");
        let (wings, tips) = at(5.0, 260.0, 8_000.0, 0.65);
        assert!(wings < 0.15 && tips < 0.15, "hardly any water up high: {wings} {tips}");
    }

    #[test]
    fn the_cone_is_only_there_near_mach_1() {
        let cone = |mach: f32, height: f32, humidity: f32| {
            let air = Atmosphere::STANDARD.with_humidity(humidity).air_at(height);
            let speed = mach * air.speed_of_sound;
            if patch_needed(mach) - PATCH_LEFT > 1.0 {
                return 0.0; // not in any patch
            }
            transonic_condensation(0.5 * air.density * speed * speed, &air)
        };
        assert_eq!(cone(0.9, 100.0, 0.65), 0.0);
        assert!(cone(1.0, 100.0, 0.65) > 0.9, "{}", cone(1.0, 100.0, 0.65));
        assert_eq!(cone(1.15, 100.0, 0.65), 0.0);
        assert!(cone(1.0, 9_000.0, 0.65) < 0.1, "{}", cone(1.0, 9_000.0, 0.65));
        assert_eq!(cone(1.0, 100.0, 0.1), 0.0, "dry air");
        for step in 0..2_000 {
            let left = flicker(step as f32 * 0.01);
            assert!((0.5..=1.0).contains(&left), "{left}");
        }
    }

    // Every time it shows, seconds: flying at `mach(time)` down low for `seconds`, `start` meters into the patches
    fn bursts(start: f32, seconds: f32, mach: impl Fn(f32) -> f32) -> Vec<f32> {
        let air = Atmosphere::STANDARD.with_humidity(0.65).air_at(100.0);
        let dt = 1.0 / 120.0;
        let mut vapor = Vapor { flown: start, ..Default::default() };
        let mut sensors = Sensors::default();
        let mut bursts: Vec<f32> = vec![];
        let mut shown = false;
        for step in 0..(seconds / dt) as usize {
            let mach = mach(step as f32 * dt);
            let airspeed = mach * air.speed_of_sound;
            let dynamic_pressure = 0.5 * air.density * airspeed * airspeed;
            (sensors.mach, sensors.airspeed, sensors.dynamic_pressure) = (mach, airspeed, dynamic_pressure);
            vapor.step(&sensors, &air, dt);
            let shows = vapor.cone > 0.3;
            if shows && !shown {
                bursts.push(0.0);
            }
            if shows {
                *bursts.last_mut().unwrap() += dt;
            }
            shown = shows;
        }
        bursts
    }

    #[test]
    fn the_cone_comes_in_short_bursts() {
        let mut held = bursts(0.0, 600.0, |_| 1.0);
        held.sort_by(f32::total_cmp);
        let shown: f32 = held.iter().sum::<f32>() / 600.0;
        let (typical, longest) = (held[held.len() / 2], held[held.len() - 1]);
        println!("held: {} in 10 min, {shown:.2} of the time, typically {typical:.2} s, longest {longest:.2} s", held.len());
        assert!((0.3..2.0).contains(&typical) && longest < CONE_LONGEST + 0.1 && (0.2..0.65).contains(&shown));

        // Speeding up through Mach 1 at 6 m/s²
        let crossings: Vec<_> = (0..200).map(|i| bursts(i as f32 * 4_321.0, 20.0, |time| 0.9 + time * 6.0 / 340.0)).collect();
        let seen = crossings.iter().filter(|bursts| !bursts.is_empty()).count();
        let all: Vec<f32> = crossings.concat();
        println!("crossing: seen {seen}/200, {:.2} bursts, {:.2} s each", all.len() as f32 / 200.0, all.iter().sum::<f32>() / all.len() as f32);
        assert!(seen > 160, "{seen}");
    }

    #[test]
    fn the_f16s_cone_is_behind_the_pilot_and_past_the_wingtips() {
        let cone = Cone::around(&Aircraft::f16().airframe.surfaces).unwrap();
        assert!(cone.front + CONE_TRAVEL.0 > -6.0, "{cone:?}");
        assert!(cone.back > 0.5 && cone.back + CONE_TRAVEL.1 < 3.7, "{cone:?}");
        assert!(cone.radius > 4.54, "{cone:?}");
        let (vertices, indices) = cone.shells();
        assert!(indices.iter().all(|&index| (index as usize) < vertices.len()));
        assert!(vertices.iter().all(|vertex| vertex.position.iter().chain(&vertex.normal).all(|x| x.is_finite())));
    }

    #[test]
    fn pushing_shows_only_at_the_tips() {
        let air = Atmosphere::STANDARD.with_humidity(0.8).air_at(300.0);
        let (wings, tips) = condensation(-8.0, 35_000.0, &air);
        assert!(wings == 0.0 && tips > 0.0, "{wings} {tips}");
    }

    #[test]
    fn the_f16s_sheets_are_over_its_two_wings() {
        let jet = Aircraft::f16();
        let wings: Vec<_> = jet.airframe.surfaces.iter().filter(|surface| is_wing(surface)).collect();
        assert_eq!(wings.len(), 2);
        assert_ne!(mesh_name(wings[0]), mesh_name(wings[1]));
        for wing in wings {
            let (vertices, indices) = sheets(wing);
            assert!(indices.iter().all(|&index| (index as usize) < vertices.len()));
            for vertex in &vertices {
                let [x, y, z] = vertex.position;
                assert!(x * wing.span_axis.x > 0.0 && x.abs() <= 4.51, "x {x}");
                assert!(y > 0.28 && y < 1.0, "y {y}");
                assert!(z > -4.8 && z < 1.5, "z {z}");
            }
        }
    }
}
