/*
    Battleground its a system of "tagging instances" and defining behaviour of units in the battle

    mostyle defining:

    - Player ID: The id of the player thats "controllable", this is optional so there could be NO PLAYER

    for allowing a specific behaviour for all the units appearing in the battleground itself.
*/

use pankarta_software::prelude::*;

use crate::prefabs::{
    aircraft::aircraft::Aircraft,
    aircraft::autopilot::autopilot::{Autopilot, Speed},
    ground_unit::{self, GroundUnit},
};
use crate::prefabs::plane::ai::pilot_skill::Difficulty;

use super::squad::{self, Formation, Squad, SquadRoute};

pub struct Player;

pub enum BattleUnit {
    Ground { unit: GroundUnit },
    Aircraft { unit: Aircraft },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coalition {
    Blue,
    Red,
    White,
}

pub struct Battleground {
    player_id: Option<String>,
    units: Vec<String>,
    spawned: usize, // how many there have been, so no two get the same id
    squads: Vec<Squad>,
    squads_made: usize,
}

// An aircraft still in the fight (not wrecked)
fn flying(scene: &Scene, id: &str) -> bool {
    scene
        .get_node(id)
        .and_then(|node| node.get_behavior::<Aircraft>())
        .is_some_and(|aircraft| !aircraft.damage.wrecked())
}

// `leader` takes the route of the member who flew it last, if its own autopilot is only following a slot (a
// one-point path) - the old leader's points, from the one it was flying to
fn hand_route_over(scene: &mut Scene, members: &[String], leader: &str) {
    let leading = |id: &str| {
        scene
            .get_node(id)
            .and_then(|node| node.get_behavior::<Aircraft>())
            .and_then(|aircraft| aircraft.autopilot.as_ref())
            .is_some_and(|autopilot| autopilot.route().0.len() > 1)
    };
    if leading(leader) {
        return;
    }
    let Some(route) = members.iter().filter(|member| member.as_str() != leader).find_map(|member| {
        let aircraft = scene.get_node(member)?.get_behavior::<Aircraft>()?;
        let autopilot = aircraft.autopilot.as_ref()?;
        let (points, looped) = autopilot.route();
        (points.len() > 1).then(|| {
            let next = autopilot.next_point().unwrap_or(0);
            let ordered: Vec<(f32, f32, f32)> =
                points[next..].iter().chain(&points[..next]).map(|p| (p.x, p.y, p.z)).collect();
            (ordered, looped, autopilot.speed(), autopilot.skill())
        })
    }) else {
        return;
    };
    if let Some(aircraft) = scene.get_node_mut(leader).and_then(|node| node.get_behavior_mut::<Aircraft>()) {
        aircraft.autopilot = Some(Autopilot::new(&route.0, route.2, route.3, route.1));
    }
}

impl Battleground {
    pub fn new() -> Battleground {
        Battleground {
            player_id: Some("Example for now".to_owned()),
            units: vec![],
            spawned: 0,
            squads: vec![],
            squads_made: 0,
        }
    }

    pub fn spawn(
        &mut self,
        scene: &mut Scene,
        app: &mut App,
        unit: BattleUnit,
        transform: Transform3D,
        coalition: Coalition,
    ) -> Result<String, String> {
        let id = format!("{coalition:?}-{}", self.spawned).to_lowercase();

        let node = match unit {
            BattleUnit::Aircraft { unit } => unit.prefab(app, id.clone(), transform),
            BattleUnit::Ground { unit } => {
                ground_unit::ground_unit(&id, transform.position, unit.unit_type().clone())
                    .with_property(transform)
            }
        };

        scene.spawn_node(app, node.with_property(coalition))?;
        self.units.push(id.clone());
        self.spawned += 1;
        Ok(id)
    }

    pub fn set_player(&mut self, scene: &mut Scene, id: &str) {
        if let Some(old) = &self.player_id {
            if let Some(node) = scene.get_node_mut(old) {
                node.remove_property::<Player>();
            }
        }
        if let Some(node) = scene.get_node_mut(id) {
            node.set_property(Player);
        }
        self.player_id = Some(id.to_string());
    }

    pub fn get_units(&mut self) -> Vec<String> {
        self.units.clone()
    }

    pub fn units(&self) -> &[String] {
        &self.units
    }

    pub fn player(&self) -> Option<&str> {
        self.player_id.as_deref()
    }

    // Takes a unit out of the level, with what was put down beside it (and out of its squad)
    pub fn remove(&mut self, scene: &mut Scene, app: &mut App, id: &str) {
        scene.despawn_node(app, &format!("{id}-chocks"));
        scene.despawn_node(app, id);
        self.units.retain(|unit| unit != id);
        self.leave_squad(id);
    }

    // A new squad, empty: its id
    pub fn create_squad(&mut self, coalition: Coalition, formation: Formation, route: SquadRoute) -> String {
        self.squads_made += 1;
        let id = format!("{coalition:?}-squad-{}", self.squads_made).to_lowercase();
        self.squads.push(Squad { id: id.clone(), coalition, formation, route, members: vec![] });
        id
    }

    // `unit` into the squad `squad`, at the back (out of any other first)
    pub fn join_squad(&mut self, squad: &str, unit: &str) -> Result<(), String> {
        self.leave_squad(unit);
        let squad = self.squads.iter_mut().find(|s| s.id == squad).ok_or(format!("No squad {squad}"))?;
        squad.members.push(unit.to_owned());
        Ok(())
    }

    pub fn leave_squad(&mut self, unit: &str) {
        for squad in &mut self.squads {
            squad.members.retain(|member| member != unit);
        }
        self.squads.retain(|squad| !squad.members.is_empty());
    }

    pub fn squads(&self) -> &[Squad] {
        &self.squads
    }

    pub fn squad_of(&self, unit: &str) -> Option<&Squad> {
        self.squads.iter().find(|squad| squad.members.iter().any(|member| member == unit))
    }

    pub fn squad_mut(&mut self, squad: &str) -> Option<&mut Squad> {
        self.squads.iter_mut().find(|s| s.id == squad)
    }

    // The squad's route: flown by its leader (the others in formation), round and round or once
    pub fn set_squad_route(
        &mut self,
        scene: &mut Scene,
        squad: &str,
        route: &[(f32, f32, f32)],
        speed: Speed,
        looped: bool,
    ) -> Result<(), String> {
        let leader = self
            .squads
            .iter()
            .find(|s| s.id == squad)
            .ok_or(format!("No squad {squad}"))?
            .members
            .iter()
            .find(|member| flying(scene, member))
            .cloned()
            .ok_or("The squad has nobody flying")?;
        let aircraft = scene.get_node_mut(&leader).and_then(|node| node.get_behavior_mut::<Aircraft>()).ok_or("No leader")?;
        let skill = aircraft.autopilot.as_ref().map_or(Difficulty::Medium, Autopilot::skill);
        aircraft.autopilot = Some(Autopilot::new(route, speed, skill, looped));
        Ok(())
    }

    /*
        Every frame: each squad flying as a squad keeps its wingmen in their slots round the leader. A new leader (the
        last one gone) takes the route over from the old one.
    */
    pub fn update(&mut self, scene: &mut Scene, app: &App) {
        for squad in &mut self.squads {
            if squad.route != SquadRoute::Squad {
                continue;
            }
            let alive: Vec<String> = squad.members.iter().filter(|member| flying(scene, member)).cloned().collect();
            let Some(leader) = alive.first() else { continue };
            // The route goes to whoever leads now, if it hasn't one: the last leader's, still where it was
            hand_route_over(scene, &squad.members, leader);
            let Some((position, rotation)) = scene
                .get_node(leader)
                .and_then(|node| node.get_property::<Transform3D>())
                .map(|transform| (transform.position, transform.rotation))
            else {
                continue;
            };
            let velocity = app.physics.body(leader).map_or(Vector3::zeros(), |body| *body.linvel());
            for (slot, wingman) in alive.iter().enumerate().skip(1) {
                let Some(node) = scene.get_node_mut(wingman) else { continue };
                if node.get_property::<Player>().is_some() {
                    continue;
                }
                let Some(at) = node.get_property::<Transform3D>().map(|transform| transform.position) else { continue };
                let (aim, speed) = squad::slot_steering(squad.formation, slot, position, rotation, velocity, at);
                if let Some(aircraft) = node.get_behavior_mut::<Aircraft>() {
                    aircraft
                        .autopilot
                        .get_or_insert_with(|| Autopilot::new(&[], Speed::Hold(speed), Difficulty::Medium, true))
                        .follow(aim, speed);
                }
            }
        }
    }
}
