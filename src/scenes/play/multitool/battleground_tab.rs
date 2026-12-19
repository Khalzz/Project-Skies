//! The multitool's Battleground tab: spawns units ahead of the camera, and lists the ones there are, to watch,
//! fly or remove.

use pankarta_software::prelude::*;
use pankarta_software::ui::ui_node::UiNode;
use pankarta_software::ui::ui_transform::SizeValue;
use pankarta_software::ui::widgets::{dropdown, scrollable, DropdownStyle, ScrollableStyle};

use crate::prefabs::aircraft::aircraft::Aircraft;
use crate::prefabs::aircraft::autopilot::autopilot::{Autopilot, Speed};
use crate::prefabs::camera::camera::Camera;
use crate::prefabs::ground_unit::{
    air_defense::{radar::Radar, sam::Sam, AirDefenseType},
    Destroyed, GroundUnit, UnitType,
};
use crate::scenes::play::battleground::battleground::{BattleUnit, Battleground, Coalition};
use crate::scenes::play::battleground::squad::{Formation, SquadRoute};
use crate::prefabs::plane::ai::pilot_skill::Difficulty;
use crate::ui::label;

use super::{column, heading, name, row, Commands};

const UNITS: [&str; 4] = ["F-16", "MQ-9", "SAM", "Search radar"];
const TEAMS: [(Coalition, &str); 3] = [(Coalition::Blue, "Blue"), (Coalition::Red, "Red"), (Coalition::White, "White")];
const DISTANCES: [(f32, &str); 4] = [(100.0, "100 m"), (500.0, "500 m"), (2000.0, "2 km"), (5000.0, "5 km")];
// Aircraft only: how high over the ground they appear
const HEIGHTS: [(f32, &str); 4] = [(300.0, "300 m"), (1000.0, "1 000 m"), (2500.0, "2 500 m"), (6000.0, "6 000 m")];

#[derive(Clone)]
pub(super) enum Command {
    Unit(usize),
    Team(usize),
    Distance(usize),
    Height(usize),
    Squad(SquadPick),
    Formation(usize),
    RouteMode(usize),
    NextFormation(String), // a squad's
    ToggleRoute(String),   // a squad's: squad route or each its own
    AddWaypoint,           // the camera's place, onto the route being drawn
    ClearWaypoints,
    ApplyRoute(String),    // the drawn route, to a squad's leader
    Spawn,
    Watch(String),
    Fly(String),
    Remove(String),
}

// What squad a spawned aircraft goes into
#[derive(Clone, Debug, PartialEq)]
pub(super) enum SquadPick {
    None,
    New,
    Join(String),
}

const ROUTE_MODES: [(SquadRoute, &str); 2] = [(SquadRoute::Squad, "Squad route"), (SquadRoute::Individual, "Each its own")];

pub(super) struct BattlegroundTab {
    squad: SquadPick,
    formation: usize,
    route_mode: usize,
    unit: usize,
    team: usize,
    distance: usize,
    height: usize,
    message: String, // what the last spawn did
    waypoints: Vec<(f32, f32, f32)>, // the route being drawn: where the camera was put
}

impl BattlegroundTab {
    pub fn new() -> Self {
        Self {
            squad: SquadPick::None,
            formation: 0,
            route_mode: 0,
            unit: 0,
            team: 1,
            distance: 2,
            height: 1,
            message: String::new(),
            waypoints: Vec::new(),
        }
    }

    pub fn run(&mut self, command: Command, scene: &mut Scene, app: &mut App, battleground: &mut Battleground) {
        match command {
            Command::Unit(unit) => self.unit = unit,
            Command::Team(team) => self.team = team,
            Command::Distance(distance) => self.distance = distance,
            Command::Height(height) => self.height = height,
            Command::Squad(pick) => self.squad = pick,
            Command::Formation(formation) => self.formation = formation,
            Command::RouteMode(mode) => self.route_mode = mode,
            Command::NextFormation(id) => {
                if let Some(squad) = battleground.squad_mut(&id) {
                    let index = Formation::ALL.iter().position(|f| *f == squad.formation).unwrap_or(0);
                    squad.formation = Formation::ALL[(index + 1) % Formation::ALL.len()];
                }
            }
            Command::ToggleRoute(id) => {
                if let Some(squad) = battleground.squad_mut(&id) {
                    squad.route = match squad.route {
                        SquadRoute::Squad => SquadRoute::Individual,
                        SquadRoute::Individual => SquadRoute::Squad,
                    };
                }
            }
            Command::AddWaypoint => {
                if let Some(at) = scene.get_node("Camera").and_then(|node| node.get_property::<Transform3D>()) {
                    self.waypoints.push((at.position.x, at.position.y, at.position.z));
                }
            }
            Command::ClearWaypoints => self.waypoints.clear(),
            Command::ApplyRoute(id) => {
                self.message = if self.waypoints.len() < 2 {
                    "A route needs at least 2 points".to_owned()
                } else {
                    match battleground.set_squad_route(scene, &id, &self.waypoints, Speed::Hold(220.0), true) {
                        Ok(()) => format!("{id} flies the {}-point route", self.waypoints.len()),
                        Err(error) => error,
                    }
                };
            }
            Command::Spawn => {
                self.message = match self.spawn(scene, app, battleground) {
                    Ok(id) => format!("Spawned {id}"),
                    Err(error) => error,
                };
            }
            Command::Watch(id) => watch(scene, &id),
            Command::Fly(id) => {
                battleground.set_player(scene, &id);
                watch(scene, &id);
            }
            Command::Remove(id) => {
                let watched = scene
                    .get_node("Camera")
                    .and_then(|node| node.get_behavior::<Camera>())
                    .is_some_and(|camera| camera.following() == Some(id.as_str()));
                // The camera off it first: back on the player's
                if watched {
                    if let Some(player) = battleground.player().map(str::to_owned) {
                        watch(scene, &player);
                    }
                }
                battleground.remove(scene, app, &id);
            }
        }
    }

    fn spawn(&self, scene: &mut Scene, app: &mut App, battleground: &mut Battleground) -> Result<String, String> {
        let camera = scene
            .get_node("Camera")
            .and_then(|node| node.get_property::<Transform3D>())
            .copied()
            .ok_or("no camera")?;
        // Level, the way the camera looks
        let look = camera.rotation * -Vector3::z();
        let forward = Vector3::new(look.x, 0.0, look.z).try_normalize(1e-3).unwrap_or(-Vector3::z());
        let right = forward.cross(&Vector3::y());
        let mut at = camera.position + forward * DISTANCES[self.distance].0;
        let ground = app
            .physics
            .cast_ray(at + Vector3::y() * 3000.0, -Vector3::y(), 10_000.0, None)
            .map(|hit| hit.point.y);
        let coalition = TEAMS[self.team].0;

        // Joining a squad that flies together: it appears in its slot by the leader, going its way
        let slot_start = match (&self.squad, self.unit) {
            (SquadPick::Join(id), 0 | 1) => join_slot(scene, app, battleground, id),
            _ => None,
        };
        let (unit, transform) = match self.unit {
            0 | 1 => {
                at.y = ground.unwrap_or(camera.position.y) + HEIGHTS[self.height].0;
                let (aircraft, speed) = if self.unit == 0 {
                    (Aircraft::f16().equip(&crate::scenes::play::scene::f16_loadout()), 220.0)
                } else {
                    (Aircraft::mq9(), 90.0)
                };
                // It flies a square from here, the first leg straight on
                const SIDE: f32 = 3000.0;
                let route = [at + forward * SIDE, at + forward * SIDE + right * SIDE, at + right * SIDE, at]
                    .map(|point| (point.x, point.y, point.z));
                let autopilot = Autopilot::new(&route, Speed::Hold(speed), Difficulty::Medium, true);
                let (transform, speed) = match slot_start {
                    Some((transform, leader_speed)) => (transform, leader_speed.max(speed * 0.5)),
                    None => (
                        Transform3D {
                            position: at,
                            rotation: UnitQuaternion::face_towards(&-forward, &Vector3::y()),
                            ..Default::default()
                        },
                        speed,
                    ),
                };
                (BattleUnit::Aircraft { unit: aircraft.autopilot(autopilot).airborne(speed) }, transform)
            }
            _ => {
                // Dropped onto the ground from a little above it
                at.y = ground.ok_or("No ground there")? + 5.0;
                let kind = if self.unit == 2 {
                    AirDefenseType::Sam(Sam::new(true, 10_000.0))
                } else {
                    AirDefenseType::Radar(Radar::new(40_000.0, false))
                };
                let unit = GroundUnit::new(UnitType::AirDefense(kind));
                (BattleUnit::Ground { unit }, Transform3D { position: at, rotation: UnitQuaternion::face_towards(&-forward, &Vector3::y()), ..Default::default() })
            }
        };
        let aircraft = matches!(unit, BattleUnit::Aircraft { .. });
        let id = battleground.spawn(scene, app, unit, transform, coalition)?;
        if aircraft {
            match &self.squad {
                SquadPick::None => {}
                SquadPick::New => {
                    let squad = battleground.create_squad(
                        coalition,
                        Formation::ALL[self.formation],
                        ROUTE_MODES[self.route_mode].0,
                    );
                    battleground.join_squad(&squad, &id)?;
                    return Ok(format!("{id}, leading {squad}"));
                }
                SquadPick::Join(squad) => {
                    battleground.join_squad(squad, &id)?;
                    return Ok(format!("{id}, in {squad}"));
                }
            }
        }
        Ok(id)
    }

    pub fn signature(&self, scene: &Scene, battleground: &Battleground) -> String {
        format!(
            "{} {} {} {} {} {:?} {:?} {} {} {:?} {}",
            self.unit,
            self.team,
            self.distance,
            self.height,
            self.message,
            units(scene, battleground),
            self.squad,
            self.formation,
            self.route_mode,
            battleground.squads().iter().map(|s| (&s.id, s.formation, s.route, &s.members)).collect::<Vec<_>>(),
            self.waypoints.len()
        )
    }

    pub fn build(&self, scene: &Scene, battleground: &Battleground, commands: &Commands) -> UiNode {
        let command = |command| super::Command::Battleground(command);
        let choose = |text: &str, options: &[&str], selected: usize, pick: fn(usize) -> Command| {
            let commands = commands.clone();
            let style = DropdownStyle { width: 200.0, ..DropdownStyle::default() };
            row().set_child("name", name(text)).set_child(
                "choice",
                dropdown(options, selected, &style).on_select(move |_, _, _, index| {
                    commands.push(super::Command::Battleground(pick(index)));
                }),
            )
        };

        let mut body = column()
            .set_child("spawn_title", heading("Spawn ahead of the camera"))
            .set_child("unit", choose("Unit", &UNITS, self.unit, Command::Unit))
            .set_child("team", choose("Team", &TEAMS.map(|team| team.1), self.team, Command::Team))
            .set_child("distance", choose("Distance", &DISTANCES.map(|d| d.1), self.distance, Command::Distance));
        if self.unit < 2 {
            body = body.set_child("height", choose("Height", &HEIGHTS.map(|h| h.1), self.height, Command::Height));
            // Its squad: none, a new one, or one of its team's
            let team = TEAMS[self.team].0;
            let joinable: Vec<String> =
                battleground.squads().iter().filter(|s| s.coalition == team).map(|s| s.id.clone()).collect();
            let mut picks = vec![SquadPick::None, SquadPick::New];
            picks.extend(joinable.iter().cloned().map(SquadPick::Join));
            let names: Vec<String> = picks
                .iter()
                .map(|pick| match pick {
                    SquadPick::None => "No squad".to_owned(),
                    SquadPick::New => "New squad".to_owned(),
                    SquadPick::Join(id) => format!("Join {id}"),
                })
                .collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let selected = picks.iter().position(|pick| *pick == self.squad).unwrap_or(0);
            let style = DropdownStyle { width: 200.0, ..DropdownStyle::default() };
            let pick_commands = commands.clone();
            body = body.set_child(
                "squad",
                row().set_child("name", name("Squad")).set_child(
                    "choice",
                    dropdown(&names, selected, &style).on_select(move |_, _, _, index| {
                        if let Some(pick) = picks.get(index) {
                            pick_commands.push(super::Command::Battleground(Command::Squad(pick.clone())));
                        }
                    }),
                ),
            );
            if self.squad == SquadPick::New {
                let formations: Vec<&str> = Formation::ALL.iter().map(|f| f.label()).collect();
                body = body
                    .set_child("formation", choose("Formation", &formations, self.formation, Command::Formation))
                    .set_child("route_mode", choose("Route", &ROUTE_MODES.map(|m| m.1), self.route_mode, Command::RouteMode));
            }
        }

        let mut list = scrollable(&ScrollableStyle::default().size(SizeValue::Pixels(445.0), SizeValue::Pixels(240.0)));
        for unit in units(scene, battleground) {
            let text = format!(
                "{}  {}{}{}",
                unit.id,
                unit.kind,
                if unit.player { "  (player)" } else { "" },
                if unit.dead { "  destroyed" } else { "" }
            );
            let mut line = row()
                .set_child("name", label(&text).set_font_size(14.0).set_size(SizeValue::Pixels(240.0), SizeValue::Fit));
            // Any unit can be watched (a ground unit from outside only); only aircraft flown
            line = line.set_child("watch", commands.button("Watch", command(Command::Watch(unit.id.clone()))));
            if unit.aircraft {
                if !unit.player && !unit.dead {
                    line = line.set_child("fly", commands.button("Fly", command(Command::Fly(unit.id.clone()))));
                }
            }
            if !unit.player {
                line = line.set_child("remove", commands.button("Remove", command(Command::Remove(unit.id.clone()))));
            }
            list = list.set_child(unit.id.clone(), line);
        }

        let mut squads = column();
        for squad in battleground.squads() {
            let text = format!(
                "{}  {}  {}\n  {}",
                squad.id,
                squad.formation.label(),
                ROUTE_MODES.iter().find(|m| m.0 == squad.route).map_or("", |m| m.1),
                squad.members.join(", ")
            );
            let line = row()
                .set_child("name", label(&text).set_font_size(13.0).set_size(SizeValue::Pixels(240.0), SizeValue::Fit))
                .set_child("formation", commands.button("Formation", command(Command::NextFormation(squad.id.clone()))))
                .set_child("route", commands.button("Route", command(Command::ToggleRoute(squad.id.clone()))))
                .set_child("apply", commands.button("Fly drawn route", command(Command::ApplyRoute(squad.id.clone()))));
            squads = squads.set_child(squad.id.clone(), line);
        }

        body.set_child("spawn", commands.button("Spawn", command(Command::Spawn)))
            .set_child("message", label(&self.message).set_font_size(13.0))
            .set_child("squads_title", heading("Squads"))
            .set_child(
                "waypoints",
                row()
                    .set_child("name", label(&format!("Route: {} points", self.waypoints.len())).set_font_size(13.0).set_size(SizeValue::Pixels(150.0), SizeValue::Fit))
                    .set_child("add", commands.button("Add camera spot", command(Command::AddWaypoint)))
                    .set_child("clear", commands.button("Clear", command(Command::ClearWaypoints))),
            )
            .set_child("squads", squads)
            .set_child("units_title", heading("Units"))
            .set_child("units", list)
    }
}

#[derive(Debug)]
struct Unit {
    id: String,
    kind: &'static str,
    aircraft: bool,
    player: bool,
    dead: bool,
}

fn units(scene: &Scene, battleground: &Battleground) -> Vec<Unit> {
    battleground
        .units()
        .iter()
        .filter_map(|id| {
            let node = scene.get_node(id)?;
            let aircraft = node.get_behavior::<Aircraft>();
            let kind = match aircraft {
                Some(aircraft) if aircraft.model.contains("mq9") => "MQ-9",
                Some(_) => "F-16",
                None => match node.get_behavior::<GroundUnit>().map(GroundUnit::unit_type) {
                    Some(UnitType::AirDefense(AirDefenseType::Sam(_))) => "SAM",
                    Some(UnitType::AirDefense(AirDefenseType::Radar(_))) => "Radar",
                    _ => "Ground unit",
                },
            };
            Some(Unit {
                id: id.clone(),
                kind,
                aircraft: aircraft.is_some(),
                player: battleground.player() == Some(id.as_str()),
                dead: aircraft.is_some_and(|aircraft| aircraft.damage.wrecked()) || node.get_property::<Destroyed>().is_some(),
            })
        })
        .collect()
}

fn watch(scene: &mut Scene, id: &str) {
    if let Some(camera) = scene.get_node_mut("Camera").and_then(|node| node.get_behavior_mut::<Camera>()) {
        camera.follow(id);
    }
}

// Where a new member of the squad `id` appears, if it flies as a squad: its slot by the leader, turned the leader's
// way - and the leader's speed
fn join_slot(scene: &Scene, app: &App, battleground: &Battleground, id: &str) -> Option<(Transform3D, f32)> {
    let squad = battleground.squads().iter().find(|s| s.id == id && s.route == SquadRoute::Squad)?;
    let alive: Vec<&String> = squad
        .members
        .iter()
        .filter(|member| {
            scene
                .get_node(member)
                .and_then(|node| node.get_behavior::<Aircraft>())
                .is_some_and(|aircraft| !aircraft.damage.wrecked() && !aircraft.sensors.weight_on_wheels)
        })
        .collect();
    let leader = scene.get_node(alive.first()?)?.get_property::<Transform3D>()?;
    let velocity = app.physics.body(alive[0]).map_or(Vector3::zeros(), |body| *body.linvel());
    let nose = leader.rotation * -Vector3::z();
    let forward = Vector3::new(nose.x, 0.0, nose.z).try_normalize(1e-3)?;
    let level = UnitQuaternion::face_towards(&-forward, &Vector3::y());
    let position = leader.position + level * squad.formation.offset(alive.len());
    Some((Transform3D { position, rotation: level, ..Default::default() }, velocity.norm()))
}
