use std::f32::consts::PI;

use pankarta_software::prelude::*;

use crate::prefabs::aircraft::airframe::Airframe;
use crate::prefabs::aircraft::autopilot::autopilot::{Autopilot, Envelope, Handling};
use crate::prefabs::aircraft::flight_controls::controls::gear::GearLever;
use crate::prefabs::aircraft::avionics::avionics::Avionics;
use crate::prefabs::aircraft::flight_controls::flight_controls::FlightControls;
use crate::prefabs::aircraft::powerplant::powerplant::Powerplant;
use crate::prefabs::aircraft::powerplant::EngineRole;
use crate::prefabs::aircraft::sensors::sensors::Sensors;
use crate::prefabs::aircraft::armament::{Armament, Countermeasure};
use crate::prefabs::aircraft::armament::countermeasures::Release;
use crate::prefabs::plane::ai::pilot_skill::Difficulty;
use crate::prefabs::decoys;
use crate::prefabs::aircraft::damage::{self, effects as damage_effects, Damage, Event, Fate};
use crate::prefabs::projectile::bomb;
use crate::prefabs::projectile::bullet;
use crate::prefabs::ground_unit::GroundUnit;
use crate::prefabs::kill_feed::{self, Report};
use crate::ext::emitters::{Emitter as GameEmitter, ParticleEmitters};
use crate::prefabs::aircraft::avionics::fire_control::{Contact, OwnShip};
use crate::prefabs::aircraft::avionics::tms::TmsInput;
use crate::prefabs::aircraft::avionics::weapons::{MarkCommand, MasterMode, RadarCommand, WeaponInput};
use crate::prefabs::loadout::{Loadout, LoadoutSetup};
use crate::prefabs::projectile::missile::{self, fuze::{self, FuzeCollider}, heat, TargetTrack};
use crate::prefabs::stores::dropped::dropped;
use crate::prefabs::projectile::spec::ProjectileSpec;
use crate::prefabs::stores::StoreCategory;
use crate::prefabs::aircraft::vapor::Vapor;
use crate::prefabs::aircraft::water::Water;
use crate::prefabs::world::atmosphere::Atmosphere;
use crate::prefabs::camera::camera_view::{CameraKind, Cameras};
use crate::scenes::play::battleground::battleground::{Coalition, Player};
use crate::ext::input::InputExt;
use crate::prefabs::projectile::missile::airspace::{Airspace, AIRSPACE};
use crate::prefabs::aircraft::avionics::mfd::pages::{PageInputs, Station};
use crate::prefabs::radar::{self, airborne::{RadarInput, RADAR_NODE}, datalink::{Datalink, LinkTrack}, AircraftRadar, Candidate, MountPose};
use pankarta_software::scene_manager::node::properties::Parent;

/*
    An aircraft its the main playable vehicle, mostly made for flying, it contains multiple systems
    allowing this behaviour

    in itself it should be able of flying obivously but also his capabilities include:

    Airframe: the definition of the main airfoils of the plane, each setting, and each aero calculation
        should or might belong here, also here we contain elements like flaps, airbrakes and landing gear
    Flight controls: a definition of tools designated to control the plane
        (alerons, rudders, elevators and fly by wire).
    Avionics: a definition of electronic systems that affect the flight of the aircraft (HUD, the weapons
        system: the weapon picked, the seeker, the trigger).
    Loadout: its hardpoints (pylons) and what hangs on them - a property on its node (see prefabs::loadout),
        handed over when it's spawned.
    Armament: what's built in - the gun, the flares and chaff.
    Autopilot: flies a route of points by moving the cockpit like the player would, for every jet the player
        isn't in (see autopilot/).
    Powerplant: the definition of engines, their force and how they work
    Damage: what each part can take, and what happens when it can't - surfaces torn off, the engine burning, the
        jet breaking up or crashing (see damage/).
*/


pub struct Aircraft {
    pub player: bool,
    pub airframe: Airframe,
    pub avionics: Avionics,
    pub powerplant: Powerplant,
    pub armament: Armament,
    pub loadout: Option<Loadout>, // its hardpoints until it's spawned: then they're its node's Loadout property
    pub hit_shapes: Vec<FuzeCollider>, // what a missile's fuze goes off against, in its frame
    pub flight_controls: FlightControls,
    pub cameras: Cameras,
    pub sensors: Sensors,
    pub radar: Option<AircraftRadar>, // its fire control radar, from the plane's radar.ron - none: it has none
    pub damage: Damage,
    // For the kill feed: hits since the last frame (by, part, hit points, part gone), the last weapon to hit it,
    // and whether it's been told it's down
    pub hurt: Vec<(String, String, f32, bool)>,
    pub last_weapon: Option<String>,
    pub downed: bool,
    pub vapor: Vapor, // the condensation over its wings and off their tips
    pub water: Water, // the sea holding it up and dragging at it, once it's in
    pub model: &'static str,          // its glb, nose along -Z, and the scale it's drawn at
    pub model_scale: f32,
    pub handling: Handling,           // how the autopilot flies this airframe
    pub autopilot: Option<Autopilot>, // flies it while the player isn't in it
    pub(crate) start_speed: Option<f32>,        // spawned already flying, this fast (see airborne)
    pub debug: bool, // draws its forces and aero gizmos (F5 in the sandbox)
    pub(crate) chocks_placed: bool, // the chocks' model is on the ground at its wheels
    pub(crate) defense: crate::prefabs::plane::ai::defense::AiDefense, // a bot's answer to heat seekers: flares
    pub(crate) debris_spawned: u32,
}

// How far (deg) the belly can be from straight down and tanks and bombs still be let go
const DROP_MAX_TILT_DEG: f32 = 60.0;
// What a jet running into a ground unit takes off it, hp per m/s of closing speed over a nudge
const UNIT_COLLISION_DAMAGE: f32 = 12.0;


impl Aircraft {
    // The F-16 unless another preset is asked for
    pub fn new() -> Aircraft {
        Aircraft::f16()
    }

    pub fn prefab(mut self, app: &mut App, id: String, transform: Transform3D) -> Node {
        // The node takes the colliders; the aircraft doesn't need them after spawning
        let colliders = self.airframe.take_colliders();

        let mut body = RigidBodyBuilder::dynamic()
            .additional_mass_properties(self.mass_properties(self.loadout.as_ref()))
            .angular_damping(2.0);
        if let Some(speed) = self.start_speed {
            body = body.linvel(transform.rotation * Vector3::new(0.0, 0.0, -speed));
        }

        let node = Node::new(id)
            .with_property(transform)
            .with_property(
                Model::file(self.model).transform(Transform3D {
                    scale: Vector3::repeat(self.model_scale),
                    ..Default::default()
                }),
            )
            .with_property(body)
            .with_property(colliders)
            .with_child(damage_effects::damage_node());
        // What hangs on its hardpoints, each store its child, carried along by the hierarchy
        let loadout = self.loadout.take().unwrap_or_default();
        let node = loadout
            .store_nodes()
            .into_iter()
            .fold(node, |node, store| node.with_child(store))
            .with_property(loadout);
        let node = self.gun_emitters(node);
        // The radar's antenna, where its radar.ron mounts it: a child, so it can be seen and moved in the editor
        let node = match &self.radar {
            Some(radar) => node.with_child(radar.mount_node()),
            None => node,
        };
        self.vapor
            .attach(node, &self.airframe.surfaces, app)
            .with_behavior(self)
    }
}

// The gun's emitters on the jet, by name: the tracers and the muzzle flash, lit while it fires
const GUN_TRACERS: &str = "gun-tracers";
const GUN_FLASH: &str = "gun-flash";

impl Aircraft {
    // The radar's frame: the pilot's switches (`piloted`: the player flying it), the beam swept over the airspace, and
    // F5's aircraft radars view for the player's jet. A wreck's radar is off
    fn run_radar(&mut self, node: &Node, scene: &SceneAccess, app: &mut App, piloted: bool) {
        let wrecked = self.damage.wrecked();
        let debug = self.debug && node.get_property::<Player>().is_some();
        let Some(radar) = self.radar.as_mut() else { return };
        if wrecked {
            radar.clear();
            return;
        }
        let Some(mount) = radar_mount(node, scene, app, radar) else { return };
        let delta_time = app.time.delta_time;
        if piloted {
            let input = &app.input;
            // Keys move the scan up or down at full rate, an axis bound to them as far as it's pushed
            let elevation = input.action_axis("radar_elevation_down", "radar_elevation_up");
            // The cursor: keys push it all the way, an axis bound to the same actions as far as it's pushed
            let mut cursor = (
                input.action_axis("radar_cursor_left", "radar_cursor_right"),
                input.action_axis("radar_cursor_down", "radar_cursor_up"),
            );
            // The HSD worked: the cursor keys are its cursor's, the radar's stays put
            if let Some(mfds) = self.avionics.mfds.as_mut().filter(|mfds| mfds.hsd_worked()) {
                mfds.move_cursor(cursor, delta_time);
                cursor = (0.0, 0.0);
            }
            radar.control(
                RadarInput {
                    next_scan: input.is_action_just_pressed("radar_scan"),
                    next_range: input.is_action_just_pressed("radar_range"),
                    elevation,
                    elevation_lever: input.absolute_value("radar_elevation_axis"),
                    cursor,
                },
                delta_time,
            );
        }
        // Everything flying (not the flares): the airspace this frame
        let candidates: Vec<Candidate> = scene
            .get_node(AIRSPACE)
            .and_then(|airspace| airspace.get_property::<Airspace>())
            .map(|airspace| {
                airspace
                    .aircraft
                    .iter()
                    .filter(|track| !track.decoy)
                    .map(|track| Candidate { id: track.name.clone(), position: track.position, velocity: track.velocity })
                    .collect()
            })
            .unwrap_or_default();
        // The datalink: what the rest of its coalition's radars hold - not its own reports, nor itself
        let coalition = node.get_property::<Coalition>().copied();
        let link: Vec<LinkTrack> = match (coalition, scene.get_node(AIRSPACE).and_then(|airspace| airspace.get_property::<Datalink>())) {
            (Some(coalition), Some(datalink)) => datalink
                .tracks(coalition)
                .iter()
                .filter(|known| known.track.source != node.id && known.track.id != node.id)
                .cloned()
                .collect(),
            _ => Vec::new(),
        };
        radar.set_link(link);
        let sea_level = Atmosphere::from_world(scene.get_node("world"), &app.origin).sea_level;
        let physics = &app.physics;
        radar.scan(
            mount,
            &node.id,
            &candidates,
            sea_level,
            delta_time,
            |candidate| !radar::line_of_sight(physics, mount.position, candidate.position, &node.id, &candidate.id),
            |id| scene.get_node(id).and_then(|other| other.get_property::<Coalition>()).copied(),
        );
        if debug && app.gizmos.is_enabled(radar::AIRCRAFT_RADAR_GIZMOS) {
            radar.draw(app, mount);
            if let Some(picture) = radar.picture() {
                radar::scope::draw(app, &picture);
            }
        }
    }

    // Flown by `autopilot` whenever the player isn't in it
    pub fn autopilot(mut self, autopilot: Autopilot) -> Aircraft {
        self.autopilot = Some(autopilot);
        self
    }

    // Spawned in the air: flying along its nose at `speed` (m/s), gear up, at military power
    pub fn airborne(mut self, speed: f32) -> Aircraft {
        self.start_speed = Some(speed);
        self.airframe.landing_gear.stow();
        let military = self.military_lever();
        let cockpit = self.flight_controls.cockpit_mut();
        cockpit.gear_lever = GearLever::Up;
        cockpit.throttle.set(military);
        self
    }

    // The throttle lever at military power: just inside the detent, where the afterburner goes out
    pub(crate) fn military_lever(&self) -> f32 {
        self.powerplant
            .engines()
            .first()
            .and_then(|engine| engine.thrust_map.detent())
            .map_or(self.handling.cruise_lever, |(start, _)| start - 0.005)
    }

    // The autopilot's turn at the cockpit, for a physics step
    fn fly_autopilot(&mut self, node: &Node, app: &App, dt: f32) {
        if node.get_property::<Player>().is_some() || self.damage.wrecked() {
            return;
        }
        let military = self.military_lever();
        let Some(autopilot) = self.autopilot.as_mut() else { return };
        let Some(body) = app.physics.body(&node.id) else { return };
        let position = *body.translation();
        // Its crew's chocks come out before it goes anywhere
        if self.airframe.landing_gear.chocked() {
            self.airframe.landing_gear.toggle_chocks();
        }
        let (g_limits, roll_rate) = self.flight_controls.limits();
        let envelope = Envelope { g_limits, roll_rate, military, handling: self.handling };
        autopilot.fly(self.flight_controls.cockpit_mut(), &self.sensors, position, envelope, dt);
    }

    // The gun's tracers and muzzle flash at its muzzle, pointing along the nose (an emitter fires along its +Z)
    fn gun_emitters(&self, node: Node) -> Node {
        let Some(gun) = &self.armament.gun else { return node };
        let along_nose = UnitQuaternion::from_axis_angle(&Vector3::y_axis(), PI);
        let tracers = bullet::tracers(gun.rounds_per_second, gun.muzzle_velocity);
        // The tracers start out ahead along the line of fire (see bullet::TRACER_START), the flash at the muzzle
        let tracers_from = gun.muzzle + Vector3::new(0.0, 0.0, -bullet::TRACER_START);
        node.with_property(
            ParticleEmitters::new()
                .add(GUN_TRACERS, GameEmitter::particles(tracers).at(tracers_from).facing(along_nose).disabled())
                .add(GUN_FLASH, GameEmitter::particles(bullet::flash()).at(gun.muzzle).facing(along_nose).disabled()),
        )
    }

    // The gun's emitters lit while it's firing
    fn light_gun(&self, node: &mut Node) {
        let firing = self.armament.gun.as_ref().is_some_and(|gun| gun.is_firing());
        if let Some(emitters) = node.get_property_mut::<ParticleEmitters>() {
            for name in [GUN_TRACERS, GUN_FLASH] {
                if let Some(emitter) = emitters.get_mut(name) {
                    emitter.enabled = firing;
                }
            }
        }
    }

    // A gun round's hit at `point` (in the world), the jet at `position`, turned `rotation` - by `by`
    pub fn take_hit(&mut self, point: Vector3<f32>, position: Vector3<f32>, rotation: UnitQuaternion<f32>, by: &str) {
        let local = rotation.inverse() * (point - position);
        let before = self.part_health();
        self.damage.hit(&mut self.airframe.surfaces, local, damage::ROUND_DAMAGE, by);
        self.note_hurt(before, by, "GUN");
    }

    // A warhead going off at `center` (in the world) - see damage::Damage::blast
    pub fn take_blast(
        &mut self,
        center: Vector3<f32>,
        position: Vector3<f32>,
        rotation: UnitQuaternion<f32>,
        radius: f32,
        amount: f32,
        by: &str,
        weapon: &str,
    ) {
        let local = rotation.inverse() * (center - position);
        let before = self.part_health();
        self.damage.blast(&mut self.airframe.surfaces, local, radius, amount, by);
        self.note_hurt(before, by, weapon);
    }

    // Every part's hit points, by name
    fn part_health(&self) -> Vec<(String, f32)> {
        let surfaces = self.airframe.surfaces.iter().map(|surface| (surface.label.to_string(), surface.integrity.hp));
        surfaces.chain([("fuselage".to_owned(), self.damage.fuselage.hp), ("engine".to_owned(), self.damage.engine.hp)]).collect()
    }

    // What a hit by `by`'s `weapon` took off since `before`: kept for the kill feed (see act_on_damage)
    fn note_hurt(&mut self, before: Vec<(String, f32)>, by: &str, weapon: &str) {
        let after = self.part_health();
        let lost = before.iter().zip(&after).map(|((_, was), (part, is))| (part.as_str(), was - is, *is));
        let total: f32 = lost.clone().map(|(_, dealt, _)| dealt).sum();
        let worst = lost.max_by(|a, b| a.1.total_cmp(&b.1)).map(|(part, _, left)| (part.to_string(), left <= 0.0));
        let Some((part, destroyed)) = worst.filter(|_| total >= 0.5) else { return };
        self.last_weapon = Some(weapon.to_owned());
        // A wreck's hits aren't news
        if !self.downed {
            self.hurt.push((by.to_owned(), part, total, destroyed));
        }
    }

    // Downed, told to the kill feed once: by whoever hit it last, or its own doing
    fn report_down(&mut self, id: &str, scene: &mut SceneAccess) {
        if std::mem::replace(&mut self.downed, true) {
            return;
        }
        let by = self.damage.last_hit_by.clone().filter(|by| by != id).zip(self.last_weapon.clone());
        kill_feed::report(scene, Report::Down { target: id.to_owned(), by });
    }

    /*
        What the damage did since last frame, seen and acted on: a surface torn off, the engine on fire, the jet
        breaking up, the crash.
    */
    fn act_on_damage(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App) {
        for (by, part, dealt, destroyed) in std::mem::take(&mut self.hurt) {
            let target = node.id.clone();
            kill_feed::report(scene, Report::Damaged { by, target, part: Some(part), dealt, destroyed });
        }
        let events = self.damage.take_events();
        if events.is_empty() {
            return;
        }
        let by = self.damage.last_hit_by.clone().map(|by| format!(" by {by}")).unwrap_or_default();
        for event in events {
            match event {
                Event::TornOff(index) => self.tear_off(index, node),
                Event::EngineFire => {
                    println!("{}'s engine is on fire{by}", node.id);
                    self.powerplant.fail();
                }
                Event::Exploded => {
                    println!("{} destroyed{by}", node.id);
                    self.report_down(&node.id, scene);
                    self.powerplant.fail();
                    let center = app.physics.body(&node.id).map(|body| body.center_of_mass().coords);
                    if let Some(center) = center {
                        scene.spawn(damage_effects::explosion(&self.effect_id(&node.id, "explosion"), center, 1.0));
                    }
                }
                Event::Crashed { at, water, speed } => {
                    println!("{} crashed into the {} at {speed:.0} m/s", node.id, if water { "sea" } else { "ground" });
                    self.powerplant.fail();
                    self.report_down(&node.id, scene);
                    // Into the sea, its splash is the sea's own (world::splashes)
                    if !water {
                        let size = if speed > damage::OBLITERATING_SPEED { 1.6 } else { 1.1 };
                        scene.spawn(damage_effects::explosion(&self.effect_id(&node.id, "explosion"), at, size));
                    }
                }
            }
        }
    }

    fn effect_id(&mut self, jet: &str, what: &str) -> String {
        self.debris_spawned += 1;
        format!("{jet}:{what}:{}", self.debris_spawned)
    }

    // Surface `index` torn off: it doesn't lift any more (see Airframe::step); the jet stays whole to look at
    fn tear_off(&mut self, index: usize, node: &Node) {
        if let Some(surface) = self.airframe.surfaces.get(index) {
            println!("{}'s {} is gone", node.id, surface.label);
        }
    }

    /*
        The smoke and fire it shows (see damage::effects): off each holed surface and the engine while it flies,
        the wreck's own once it's done for - none once it's in the sea.
    */
    fn show_damage(&self, node: &Node, scene: &mut SceneAccess) {
        let center = self.airframe.mass.center_of_mass;
        let nozzle = self.powerplant.engines().first().map_or(center, |engine| engine.nozzle);
        let Some(emitters) = scene
            .child_mut(&node.id, damage_effects::DAMAGE_NODE)
            .and_then(|child| child.get_property_mut::<ParticleEmitters>())
        else {
            return;
        };
        // In the sea, nothing burns; into the ground, the wreck (or where it went in) burns on
        let ended = matches!(self.damage.fate, Fate::Crashed { water: true });
        let aloft = !self.damage.wrecked();
        // Adds an emitter the first time it's wanted (an emitter costs even while off), then sets it
        let mut show = |name: &str, effect: fn() -> pankarta_software::particles::ParticleEffect, at: Vector3<f32>, on: bool, intensity: f32| {
            if emitters.get(name).is_none() {
                if !on {
                    return;
                }
                emitters.insert(name, GameEmitter::particles(effect()).at(at));
            }
            if let Some(emitter) = emitters.get_mut(name) {
                emitter.enabled = on;
                emitter.intensity = intensity;
            }
        };
        for (index, surface) in self.airframe.surfaces.iter().enumerate() {
            let hurt = 1.0 - surface.integrity.fraction();
            let at = surface.on_aircraft(surface.body.planform.middle());
            let standing = aloft && !surface.integrity.destroyed();
            show(&damage_effects::surface_smoke(index), damage_effects::smoke, at, standing && hurt > 0.1, hurt.max(0.3));
            let burning = ((hurt - 0.6) / 0.4).clamp(0.0, 1.0);
            show(&damage_effects::surface_fire(index), damage_effects::fire, at, standing && burning > 0.0, burning.max(0.3));
        }
        let engine_hurt = 1.0 - self.damage.engine.fraction();
        let engine_at = nozzle + Vector3::new(0.0, 0.0, -0.5);
        show(damage_effects::ENGINE_SMOKE, damage_effects::smoke, engine_at, aloft && engine_hurt > 0.4, engine_hurt);
        show(damage_effects::ENGINE_FIRE, damage_effects::fire, engine_at, aloft && self.damage.engine_burning(), 1.0);
        let wreck = self.damage.wrecked() && !ended;
        show(damage_effects::WRECK_SMOKE, damage_effects::wreck_smoke, center, wreck, 1.0);
        show(damage_effects::WRECK_FIRE, damage_effects::wreck_fire, center, wreck, 1.0);
    }

    /*
        The ground and the sea, after a physics step: the jet's colliders that hit the ground hard (a crash, or a
        surface torn off), the jet going into the sea, and a burning engine eating the fuselage.
    */
    fn check_impacts(&mut self, node: &Node, app: &App, dt: f32) {
        let speed = self.sensors.velocity.norm();
        let contacts = damage::ground_contacts(&app.physics, &node.id);
        if !contacts.is_empty() {
            self.damage.strike(&mut self.airframe.surfaces, &self.airframe.surface_colliders, &contacts, speed);
        }
        self.damage.step(&mut self.airframe.surfaces, dt);
    }

    /*
        Running into another aircraft or a ground unit, after a physics step. How fast they closed is read from the
        impulse it took to stop them: over the two masses' reduced mass. This jet takes its share here (another
        jet does its own); a ground unit is damaged from here.
    */
    fn check_collisions(&mut self, node: &Node, scene: &mut SceneAccess, app: &App) {
        let mass = app.physics.body(&node.id).map_or(0.0, |body| body.mass());
        for other in damage::touching(&app.physics, &node.id) {
            let is_unit = scene.get_node(&other).is_some_and(|node| node.get_behavior::<GroundUnit>().is_some());
            let is_aircraft = scene.get_node(&other).is_some_and(|node| node.get_behavior::<Aircraft>().is_some());
            if !is_unit && !is_aircraft {
                continue;
            }
            let contacts = damage::unit_contacts(&app.physics, &node.id, &other);
            let other_mass = app.physics.body(&other).map_or(0.0, |body| body.mass());
            let reduced = mass * other_mass / (mass + other_mass).max(1.0);
            let impulse: f32 = contacts.iter().map(|(_, impulse, _)| impulse).sum();
            let closing = impulse / reduced.max(1.0);
            if closing < damage::BUMP_SPEED {
                continue;
            }
            let colliders: Vec<usize> = contacts.iter().map(|(collider, _, _)| *collider).collect();
            let at = contacts.iter().map(|(_, _, at)| at).sum::<Vector3<f32>>() / contacts.len() as f32;
            let speed = self.sensors.velocity.norm();
            let before = self.part_health();
            self.damage.collide(
                &mut self.airframe.surfaces,
                &self.airframe.surface_colliders,
                &colliders,
                closing,
                at,
                speed,
                &other,
            );
            self.note_hurt(before, &other, "collision");
            if let Some(unit) = scene.get_node_mut(&other).and_then(|node| node.get_behavior_mut::<GroundUnit>()) {
                unit.take_damage((closing - damage::BUMP_SPEED) * UNIT_COLLISION_DAMAGE, &node.id, "collision");
            }
        }
    }

    // Hangs `setup` on its hardpoints before it's spawned; what doesn't fit them is reported and left off
    pub fn equip(mut self, setup: &LoadoutSetup) -> Aircraft {
        let loadout = self.loadout.get_or_insert_with(Loadout::default);
        for problem in loadout.setup(setup) {
            eprintln!("loadout: {problem}");
        }
        self
    }

    // The body's mass: empty, plus the fuel left in the tanks, the rounds and cartridges, and what hangs on it
    /*
        The body's mass: empty, plus the fuel left in the tanks, the rounds and cartridges, and what hangs on it -
        less the torn-off surfaces' structure (Airframe::lost_structure). A surface gone takes its mass and its
        share of the inertia with it, and moves the centre of mass away from where it was: a wing lost on one side
        leaves the jet lopsided.
    */
    pub(crate) fn mass_properties(&self, loadout: Option<&Loadout>) -> MassProperties {
        let design_center = self.airframe.mass.center_of_mass;
        let lost = self.airframe.lost_structure();
        let lost_mass: f32 = lost.iter().map(|(kg, _)| kg).sum();
        let lost_moment: Vector3<f32> = lost.iter().map(|(kg, at)| at * *kg).sum();
        let base = (self.airframe.mass.empty + self.powerplant.fuel.kg + self.armament.mass() - lost_mass).max(1.0);
        // Where what's left of it balances, without the stores
        let base_center = (design_center * (base + lost_mass) - lost_moment) / base;
        let (hung, moment) = loadout.map_or((0.0, Vector3::zeros()), |loadout| (loadout.mass(), loadout.moment()));
        let mass = base + hung;
        let center_of_mass = (base_center * base + moment) / mass.max(1.0);
        // About each axis, how far off it `offset` is, squared (the parallel axis theorem's distance)
        let off_axis = |offset: Vector3<f32>| {
            Vector3::new(offset.y.powi(2) + offset.z.powi(2), offset.x.powi(2) + offset.z.powi(2), offset.x.powi(2) + offset.y.powi(2))
        };
        // The lost surfaces' inertia out (as masses at their middles), then moved onto the new balance point
        let design = self.airframe.mass.inertia;
        let mut inertia = design;
        for (kg, at) in &lost {
            inertia -= off_axis(at - design_center) * *kg;
        }
        inertia -= off_axis(base_center - design_center) * base;
        let inertia = inertia.zip_map(&design, |left, whole| left.max(whole * 0.2));
        MassProperties::new(center_of_mass.into(), mass, inertia)
    }

    /*
        How hot it looks to a heat-seeker (missile::heat): its engine by the throttle and the afterburner; on fire
        (the engine, or a wreck burning on land) the fire's heat; a dead engine only what's left of its idle heat;
        in the sea, nothing.
    */
    pub fn heat(&self) -> f32 {
        if matches!(self.damage.fate, Fate::Crashed { water: true }) {
            return 0.0;
        }
        let burning = self.damage.engine_burning() || self.damage.wrecked();
        let engines = self.powerplant.engines();
        let failed = !engines.is_empty() && engines.iter().all(|engine| engine.failed);
        if failed && !burning {
            return heat::IDLE_HEAT * 0.5;
        }
        let lever = engines.first().map_or(0.0, |engine| engine.lever);
        let afterburner = engines.iter().map(|engine| engine.afterburner()).fold(0.0, f32::max);
        heat::aircraft_heat(lever, afterburner, burning)
    }

    // Where its heat comes from, on the jet: the engine's nozzle (or, without an engine, the centre of mass)
    pub fn heat_point(&self) -> Vector3<f32> {
        self.powerplant.engines().first().map_or(self.airframe.mass.center_of_mass, |engine| engine.nozzle)
    }

    // How a missile sees it: where it is, how it moves, how hot it is, what its fuze can hit
    pub fn target_track(&self, id: &str, transform: &Transform3D, velocity: Vector3<f32>) -> TargetTrack {
        TargetTrack {
            name: id.to_owned(),
            position: transform.position,
            velocity,
            heat: self.heat(),
            decoy: false,
            rotation: transform.rotation,
            colliders: self.hit_shapes.clone(),
            reach: fuze::reach_of(&self.hit_shapes),
        }
    }

    /*
        The player's weapons, every frame: the weapons system with the keys, then whatever it lets go of off its
        hardpoint - a missile flying itself from where it hung - and the tanks jettisoned (jettison_tanks). What
        only falls (tanks, bombs) goes in the air with the belly toward the ground (see DROP_MAX_TILT_DEG), not
        inverted or on a wingtip; a missile goes at any attitude.
    */
    fn fight(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App) {
        let Some(transform) = node.get_property::<Transform3D>().copied() else { return };
        let velocity = app.physics.body(&node.id).map_or(Vector3::zeros(), |body| *body.linvel());
        // On its wheels nothing goes: no gun, no missile off the rails
        let airborne = !self.sensors.weight_on_wheels;
        let input = WeaponInput {
            air_to_air: app.input.is_action_just_pressed("master_mode_aa"),
            air_to_ground: app.input.is_action_just_pressed("master_mode_ag"),
            next_weapon: app.input.is_action_just_pressed("next_weapon"),
            tms: TmsInput {
                up: app.input.is_action_pressed("tms_up"),
                down: app.input.is_action_pressed("tms_down"),
                left: app.input.is_action_pressed("tms_left"),
                right: app.input.is_action_pressed("tms_right"),
            },
            fire_held: app.input.is_action_pressed("fire_weapon") && airborne,
            bvr: app.input.is_action_just_pressed("aa_bvr"),
            dogfight: app.input.is_action_just_pressed("aa_dogfight"),
            radar_designated: self.radar.as_ref().is_some_and(|radar| radar.designated().is_some()),
            radar_locked: self.radar.as_ref().is_some_and(|radar| radar.locked().is_some()),
            hsd_worked: self.avionics.mfds.as_ref().is_some_and(|mfds| mfds.hsd_worked()),
        };
        // The gun: its rounds out of the muzzle along the nose, flying on their own from there (see prefabs::projectile::bullet).
        // Armed in A-A or A-G only (NAV is safe), and only in the air
        let gun_armed = self.avionics.weapons.mode != MasterMode::Nav && airborne;
        if let Some(gun) = self.armament.gun.as_mut() {
            let count = gun.trigger(app.input.is_action_pressed("fire_gun") && gun_armed && !crate::ext::input::mouse_in_ui(), app.time.delta_time);
            if count > 0 {
                let muzzle = transform.position + transform.rotation * gun.muzzle;
                let along = transform.rotation * -Vector3::z();
                let gravity = app.physics.gravity();
                bullet::fire(scene, &node.id, muzzle, velocity, along, gun.muzzle_velocity, count, gravity, app.time.delta_time);
            }
        }
        // Flares and chaff: what a press lets go (any time), and letting them go (in the air only - on the ground
        // the dispensers are safed)
        if app.input.is_action_just_pressed("countermeasure_mode") {
            let countermeasures = &mut self.armament.countermeasures;
            countermeasures.release = countermeasures.release.next();
        }
        let single = app.input.is_action_just_pressed("countermeasure_single");
        let program = app.input.is_action_just_pressed("countermeasure_program");
        self.dispense(node, scene, &transform, velocity, airborne, single, program, app.time.delta_time);

        // What only falls needs the belly down: let go otherwise, it would come back into the jet
        let belly_down = (transform.rotation * Vector3::y()).y >= DROP_MAX_TILT_DEG.to_radians().cos();
        let can_drop = airborne && belly_down;
        let jettison = app.input.is_action_just_pressed("jettison_tanks") && can_drop;
        // The fire control's frame has the nose +Z (the old jets'): this one's is -Z, so it's turned round
        let own = OwnShip {
            position: transform.position,
            rotation: transform.rotation * UnitQuaternion::from_axis_angle(&Vector3::y_axis(), PI),
            velocity,
        };
        let contacts: Vec<Contact> = scene
            .nodes()
            // Only what's flying: on the ground it's clutter to the radar, an A-G target
            .filter(|other| {
                other.get_behavior::<Aircraft>().is_some_and(|aircraft| {
                    !aircraft.sensors.weight_on_wheels && !matches!(aircraft.damage.fate, Fate::Crashed { .. })
                })
            })
            .filter_map(|other| {
                Some(Contact {
                    name: other.id.clone(),
                    position: other.get_property::<Transform3D>()?.position,
                    velocity: app.physics.body(&other.id).map_or(Vector3::zeros(), |body| *body.linvel()),
                    falling: false,
                })
            })
            .collect();
        let Some(loadout) = node.get_property_mut::<Loadout>() else { return };
        let radar_lock = self.radar.as_ref().and_then(|radar| radar.locked());
        let launch = self.avionics.weapons.update(input, radar_lock, &own, &contacts, loadout, self.armament.gun.is_some(), true, app.time.delta_time);
        // The TMS on the radar: its lock taken or let go
        if let (Some(radar), Some(command)) = (self.radar.as_mut(), self.avionics.weapons.radar_command) {
            match command {
                RadarCommand::Lock => {
                    radar.lock();
                }
                RadarCommand::Unlock => radar.unlock(),
            }
        }
        // The TMS on the HSD: its mark on the track under its cursor, or let go
        if let Some(mfds) = self.avionics.mfds.as_mut() {
            match self.avionics.weapons.mark_command {
                Some(MarkCommand::Mark) => {
                    if let Some(picture) = self.radar.as_ref().and_then(|radar| radar.picture()) {
                        mfds.mark(&picture);
                    }
                }
                Some(MarkCommand::Unmark) => mfds.unmark(),
                None => {}
            }
        }

        let mut released = Vec::new();
        if let Some(launch) = launch.filter(|launch| can_drop || launch.store.category == StoreCategory::Missile) {
            released.extend(loadout.release(&launch.hardpoint).map(|store| (store, launch.target)));
        }
        if jettison {
            let tanks: Vec<String> = loadout
                .mounted()
                .filter(|(_, store)| store.category == StoreCategory::FuelTank)
                .map(|(hardpoint, _)| hardpoint.name.clone())
                .collect();
            released.extend(tanks.iter().filter_map(|tank| loadout.release(tank)).map(|store| (store, None)));
        }

        for (store, target) in released {
            // A bomb or a tank gone: the HUD blinks
            if matches!(store.store.category, StoreCategory::Bomb | StoreCategory::FuelTank) {
                self.avionics.hud.blink();
            }
            scene.despawn(format!("{}/{}", node.id, store.node_name));
            let position = transform.position + transform.rotation * store.position;
            let rotation = transform.rotation * store.rotation;
            match (&store.store.weapon, store.store.category) {
                (Some(weapon), StoreCategory::Missile) => {
                    let attitude = rotation * UnitQuaternion::from_axis_angle(&Vector3::y_axis(), PI);
                    // The cache's: its data.ron's latest, if it's been edited since it was hung (see stores::watch)
                    let weapon = ProjectileSpec::get(&weapon.id).unwrap_or_else(|_| weapon.clone());
                    scene.spawn(missile::missile(&node.id, weapon, position, attitude, velocity, target));
                }
                (_, StoreCategory::Bomb) => {
                    let leaving = bomb::release_velocity(velocity, transform.rotation);
                    scene.spawn(bomb::bomb(&node.id, store.store.clone(), position, rotation, leaving));
                }
                _ => {
                    // Pushed off down and away, nose dropping a little
                    let push = transform.rotation * Vector3::new(0.0, -1.5, 0.0);
                    let spin = transform.rotation * Vector3::new(-0.3, 0.0, 0.0);
                    scene.spawn(dropped(&store.store, position, rotation, velocity + push, spin));
                }
            }
        }
    }

    /*
        Flares and chaff: `single` lets one of each selected go, `program` starts a burst, and a burst under way
        goes on - in the air only (on the ground the dispensers are safed). Each one let go flies on its own.
    */
    #[allow(clippy::too_many_arguments)]
    fn dispense(
        &mut self,
        node: &Node,
        scene: &mut SceneAccess,
        transform: &Transform3D,
        velocity: Vector3<f32>,
        airborne: bool,
        single: bool,
        program: bool,
        dt: f32,
    ) {
        let countermeasures = &mut self.armament.countermeasures;
        let mut thrown = Vec::new();
        if airborne {
            if single {
                thrown.extend(countermeasures.release_one());
            }
            if program {
                thrown.extend(countermeasures.start_program());
            }
            thrown.extend(countermeasures.update(dt));
        } else {
            countermeasures.stop();
        }
        for (kind, dispenser) in thrown {
            let at = transform.position + transform.rotation * dispenser.position;
            let throw = transform.rotation * dispenser.direction.into_inner() * dispenser.speed;
            let name = match kind {
                Countermeasure::Flare => "flare",
                Countermeasure::Chaff => "chaff",
            };
            let id = self.effect_id(&node.id, name);
            scene.spawn(decoys::decoy(&id, kind, at, velocity + throw));
        }
    }

    /*
        A bot's defense: the heat seekers homing on it, noticed after its pilot's reaction time, answered with a
        flare burst (see plane::ai::defense) - flares only, whatever the dispensers were set to.
    */
    fn defend(&mut self, node: &Node, scene: &mut SceneAccess, app: &App) {
        let Some(transform) = node.get_property::<Transform3D>().copied() else { return };
        let velocity = app.physics.body(&node.id).map_or(Vector3::zeros(), |body| *body.linvel());
        let incoming: Vec<String> = scene
            .nodes()
            .filter_map(|other| {
                let missile = other.get_behavior::<missile::Missile>()?;
                (missile.heat_seeker_target() == Some(node.id.as_str())).then(|| other.id.clone())
            })
            .collect();
        let skill = self.autopilot.as_ref().map_or(Difficulty::Medium, Autopilot::skill);
        let dt = app.time.delta_time;
        let burst = self.defense.update(&node.id, skill, &incoming, dt);
        self.armament.countermeasures.release = Release::Flares;
        let airborne = !self.sensors.weight_on_wheels;
        self.dispense(node, scene, &transform, velocity, airborne, false, burst, dt);
    }

    /*
        What hangs on it drags: each store q x its drag area, along the airflow, where it hangs - so a load on one
        wing only also yaws the jet toward that side.
    */
    fn store_drag(&self, node: &Node, atmosphere: &Atmosphere, app: &mut App) {
        let Some(loadout) = node.get_property::<Loadout>() else { return };
        let Some(body) = app.physics.body_mut(&node.id) else { return };
        let (position, rotation) = (*body.translation(), *body.rotation());
        let air = atmosphere.wind_at(position) - *body.linvel();
        let Some(along) = air.try_normalize(1e-3) else { return };
        let dynamic_pressure = self.sensors.dynamic_pressure;
        for (center, drag_area) in loadout.drag() {
            let force = along * dynamic_pressure * drag_area;
            let at = position + rotation * center;
            body.add_force_at_point(force, at.into(), true);
        }
    }

    // The missiles on their rails don't burn: their plume hidden every frame (it's in their model)
    fn hide_plumes(node: &Node, scene: &mut SceneAccess) {
        let Some(loadout) = node.get_property::<Loadout>() else { return };
        for (hardpoint, store) in loadout.mounted() {
            if store.category != StoreCategory::Missile {
                continue;
            }
            if let Some(plume) = scene
                .child_mut(&node.id, &hardpoint.node_name())
                .and_then(|child| child.get_property_mut::<Model>())
                .and_then(|model| model.mesh_mut(missile::PLUME_MESH))
            {
                plume.visible = false;
            }
        }
    }

    /*
        The chocks as the crew leaves them: a block in front of and behind every wheel, on the ground where the
        wheels stand, its own node so it stays there in the world. Put down when the gear is chocked (with every
        wheel on the ground to know where), picked up when it isn't. Only what's seen: what they hold is the
        tyres' (see Wheel::chock_hold).
    */
    fn show_chocks(&mut self, node: &Node, scene: &mut SceneAccess) {
        let id = format!("{}-chocks", node.id);
        let gear = &self.airframe.landing_gear;
        if !gear.chocked() {
            if self.chocks_placed {
                scene.despawn(id);
                self.chocks_placed = false;
            }
            return;
        }
        if self.chocks_placed {
            return;
        }
        let (Some(wheels), Some(transform)) = (gear.wheels_on_ground(), node.get_property::<Transform3D>()) else {
            return;
        };
        scene.spawn(chocks(&id, *transform, &wheels));
        self.chocks_placed = true;
    }
}

const CHOCK_LENGTH: f32 = 0.22; // m, along the tyre's rolling
const CHOCK_WIDTH: f32 = 0.4; // m, across, wider than the tyre

// The blocks, `transform` the jet's where they were put
// Where the radar's antenna is in the world: its child node (moved in the editor), else where its radar.ron mounts it
fn radar_mount(node: &Node, scene: &SceneAccess, app: &App, radar: &AircraftRadar) -> Option<MountPose> {
    let transform = node.get_property::<Transform3D>()?;
    let (position, rotation) = scene
        .child(&node.id, RADAR_NODE)
        .and_then(|child| child.get_property::<Parent>())
        .map(|parent| (parent.local.position, parent.local.rotation))
        .unwrap_or_else(|| radar.spec.mount_local());
    Some(MountPose {
        position: transform.position + transform.rotation * position,
        rotation: transform.rotation * rotation,
        velocity: app.physics.body(&node.id).map_or(Vector3::zeros(), |body| *body.linvel()),
    })
}

fn chocks(id: &str, transform: Transform3D, wheels: &[(Vector3<f32>, f32)]) -> Node {
    use crate::prefabs::aircraft::airframe::landing_gear::landing_gear::CHOCK_HEIGHT;
    let mut model = Model::new().material(Material::standard().color(Color::Rgb(205, 170, 35)));
    for (index, &(axle, radius)) in wheels.iter().enumerate() {
        // Touching the tyre where it's CHOCK_HEIGHT off the ground: that far from under the axle
        let height = CHOCK_HEIGHT.min(radius * 0.9);
        let reach = (radius * radius - (radius - height) * (radius - height)).sqrt();
        for (side, name) in [(-1.0, "front"), (1.0, "back")] {
            let center = axle + Vector3::new(0.0, height / 2.0 - radius, side * (reach + CHOCK_LENGTH / 2.0));
            model = model.part(
                format!("chock-{index}-{name}"),
                Mesh::cube().transform(Transform3D {
                    position: center,
                    scale: Vector3::new(CHOCK_WIDTH, height, CHOCK_LENGTH),
                    ..Default::default()
                }),
            );
        }
    }
    Node::new(id)
        .with_property(Transform3D {
            position: transform.position,
            rotation: transform.rotation,
            ..Default::default()
        })
        .with_property(model)
}

impl Behavior for Aircraft {
    // The engine moves the node and its body; the world positions kept here have to follow
    fn on_origin_shift(&mut self, _node: &mut Node, _scene: &mut SceneAccess, _app: &mut App, shift: Vector3<f32>) {
        self.airframe.landing_gear.shift(shift);
        if let Some(radar) = self.radar.as_mut() {
            radar.shift(shift);
        }
        if let Some(autopilot) = self.autopilot.as_mut() {
            autopilot.shift(shift);
        }
    }

    fn update(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App) {
        let _timed = pankarta_software::core::tooling::profile::scope("aircraft update");
        self.act_on_damage(node, scene, app);
        // Paused, the keys are the pause menu's; a wreck has nobody flying it; with the free camera on (F4), the
        // keys fly the camera
        let flown = !app.time.is_paused() && !self.damage.wrecked() && !crate::prefabs::camera::camera::free_flying();
        if node.get_property::<Player>().is_some() && flown {
            self.flight_controls
                .read_input(&app.input, app.time.delta_time);
            // The ground crew: chocks in (stopped on the wheels) or out
            if app.input.is_action_just_pressed("toggle_chocks") {
                self.airframe.landing_gear.toggle_chocks();
            }
            // The helmet display on and off
            if app.input.is_action_just_pressed("toggle_hmd") {
                self.avionics.hmd.enabled = !self.avionics.hmd.enabled;
            }
            // The screens' pages
            if let Some(mfds) = self.avionics.mfds.as_mut() {
                mfds.read_input(&app.input);
            }
            self.fight(node, scene, app);
        } else {
            // Not flown by the player (or paused, or wrecked): the trigger's let go
            if let Some(gun) = self.armament.gun.as_mut() {
                gun.trigger(false, 0.0);
            }
            // A bot, flying: it answers what's coming at it
            if node.get_property::<Player>().is_none() && flown {
                self.defend(node, scene, app);
            }
        }
        let piloted = flown && node.get_property::<Player>().is_some();
        self.run_radar(node, scene, app, piloted);
        // The radar warning receiver: what the player's jet hears of the radars on it (nobody sees an AI's)
        if let Some(rwr) = self.avionics.rwr.as_mut() {
            let listening = node.get_property::<Player>().is_some() && !self.damage.wrecked();
            if listening {
                let heard = crate::prefabs::radar::rwr::listen(&node.id, scene.nodes());
                rwr.update(&heard, app.time.delta_time);
            } else {
                rwr.clear();
            }
            // Its tones: heard while it listens and the game runs
            let position = node.get_property::<Transform3D>().map_or(Vector3::zeros(), |transform| transform.position);
            rwr.sound(&mut app.audio, position, listening && !app.time.is_paused(), crate::game_settings::cockpit_volume());
        }
        self.light_gun(node);
        Aircraft::hide_plumes(node, scene);
        self.show_chocks(node, scene);
        // A wreck makes no condensation: gone the moment it's done for
        if self.damage.wrecked() {
            self.vapor.clear();
        }
        self.vapor.place(&node.id, scene);
        self.show_damage(node, scene);

        let player = node.get_property::<Player>().is_some();
        let coalition = node.get_property::<Coalition>().copied();
        let pose = node.get_property::<Transform3D>().map(|transform| (transform.position, transform.rotation));
        // The stations, for the weapons page: the player's only (nobody sees an AI's screens)
        let stations: Vec<Station> = match node.get_property::<Loadout>().filter(|_| player) {
            Some(loadout) => {
                let selected = self.avionics.weapons.selected.as_deref();
                loadout
                    .hardpoints
                    .iter()
                    .map(|hardpoint| Station {
                        name: hardpoint.name.clone(),
                        store: hardpoint.store.as_ref().map(|store| store.label.clone()),
                        selected: hardpoint.store.as_ref().is_some_and(|store| Some(store.id.as_str()) == selected),
                    })
                    .collect()
            }
            None => Vec::new(),
        };
        if let Some(model) = node.get_property_mut::<Model>() {
            self.airframe.landing_gear.place_wheels(model, self.model_scale);
            self.airframe.place_surfaces(model);
            self.powerplant.place_flames(model, app.time.delta_time);
            self.avionics.place(model, player);
            // The cockpit's screens, on the player's jet: what its radar sees, and the rest
            if let Some(mfds) = self.avionics.mfds.as_mut() {
                let picture = if player { self.radar.as_ref().and_then(|radar| radar.picture()) } else { None };
                let rwr = match (self.avionics.rwr.as_ref(), pose) {
                    (Some(rwr), Some((position, rotation))) if player => Some(rwr.picture(position, rotation)),
                    _ => None,
                };
                let inputs = PageInputs { radar: picture.as_ref(), coalition, stations: &stations, rwr: rwr.as_ref(), ..Default::default() };
                mfds.show(app, model, &inputs, player);
            }
        }

        if !self.debug {
            return;
        }
        let transform = node.get_property::<Transform3D>().unwrap();

        app.gizmos.channel("aircraft", |g| {
            let center_of_mass =
                transform.position + transform.rotation * self.airframe.mass.center_of_mass;

            g.icon(center_of_mass, Icon::Mass).on_top().label("CoM");
        });

        self.airframe.debug(app, transform.into());
        if let Some(autopilot) = &self.autopilot {
            let (route, looped) = autopilot.route();
            app.gizmos.channel(crate::scenes::play::scene::PATHS_GIZMOS, |g| {
                for (index, pair) in route.windows(2).enumerate() {
                    g.line(pair[0], pair[1]);
                    g.icon(pair[0], Icon::Mass).label(format!("{}", index + 1));
                }
                if let (true, Some(first), Some(last)) = (looped, route.first(), route.last()) {
                    g.line(*last, *first);
                }
                if let Some(next) = autopilot.next_point() {
                    g.line(transform.position, route[next]);
                }
            });
        }
        if let Some(loadout) = node.get_property::<Loadout>() {
            loadout.debug(app, transform.into());
        }
    }

    fn fixed_update(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App) {
        let _timed = pankarta_software::core::tooling::profile::scope("aircraft physics");
        // Rapier keeps added forces between steps, so each step starts from zero
        if let Some(body) = app.physics.body_mut(&node.id) {
            body.reset_forces(false);
            body.reset_torques(false);
        }

        let dt = app.physics.timestep();
        let atmosphere = Atmosphere::of(scene, &app.origin);

        if let Some(body) = app.physics.body(&node.id) {
            let grounded = self.airframe.landing_gear.grounded();
            self.sensors.measure(body, &atmosphere, grounded, dt);
            // The pilot's seat: where the cockpit's eye is
            let seat = self.cameras.of(CameraKind::FirstPerson).first().map_or(Vector3::zeros(), |view| view.offset);
            self.sensors.measure_seat(body, seat, dt);
        }
        self.check_collisions(node, scene, app);
        self.check_impacts(node, app, dt);
        // The sea: it holds the jet up and drags at it, and whatever part of it touches the water first, that's the
        // crash (or, for a wreck that burned on land, the fire out)
        if let Some(impact) = self.water.step(&mut app.physics, &node.id, atmosphere.sea_level, dt) {
            println!("{} went into the sea at {:.0} m/s (collider {})", node.id, impact.speed, impact.collider);
            let at = Vector3::new(impact.point.x, atmosphere.sea_level, impact.point.z);
            self.damage.into_water(at, impact.speed);
        }
        // Crashed: what's left is only a body on the ground
        if matches!(self.damage.fate, Fate::Crashed { .. }) {
            return;
        }
        let air = atmosphere.air_at(atmosphere.sea_level + self.sensors.altitude);
        self.vapor.step(&self.sensors, &air, dt);
        self.sensors.measure_radar_altitude(&node.id, &app.physics, &atmosphere);
        let gear = &self.airframe.landing_gear;
        let (lever, state, nws) = (gear.lever(), gear.get_state(), gear.nws_engaged());
        self.avionics.update(&self.sensors, (lever, state), nws, dt);
        self.fly_autopilot(node, app, dt);
        let mut commands = self.flight_controls.commands(&self.sensors, dt);
        self.damage.jam(&mut commands);
        self.airframe.command(&commands, dt);
        self.flight_controls
            .follow_gear(self.airframe.landing_gear.lever());
        self.powerplant
            .set_lever(EngineRole::Main, commands.throttle);

        self.airframe.step(&node.id, &mut app.physics, &atmosphere, self.damage.fate == Fate::Destroyed, dt);
        self.powerplant.step(&node.id, &mut app.physics, dt);
        self.store_drag(node, &atmosphere, app);

        // Lighter by the fuel burned (once a whole kilogram of it has gone) and by what's been fired or dropped
        let fuel_changed = self.powerplant.fuel.take_report().is_some();
        let stores_changed = node.get_property_mut::<Loadout>().is_some_and(|loadout| loadout.take_changed());
        let surfaces_changed = self.damage.take_torn_changed();
        if fuel_changed || stores_changed || surfaces_changed {
            let mass = self.mass_properties(node.get_property::<Loadout>());
            if let Some(body) = app.physics.body_mut(&node.id) {
                body.set_additional_mass_properties(mass, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_torn_off_wing_takes_its_mass_and_leaves_it_lopsided() {
        let mut jet = Aircraft::f16();
        let whole = jet.mass_properties(None);
        // The outermost surface on the left (-X) side: a wing
        let index = (0..jet.airframe.surfaces.len())
            .min_by(|&a, &b| {
                let x = |i: usize| jet.airframe.surfaces[i].on_aircraft(jet.airframe.surfaces[i].body.planform.middle()).x;
                x(a).total_cmp(&x(b))
            })
            .unwrap();
        jet.airframe.surfaces[index].integrity.hp = 0.0;
        let torn = jet.mass_properties(None);
        assert!(torn.mass() < whole.mass(), "lighter");
        assert!(torn.local_com.x > whole.local_com.x + 0.01, "balanced over to the right: {:?}", torn.local_com);
        assert!(torn.principal_inertia().z < whole.principal_inertia().z, "less to roll");
    }
}
