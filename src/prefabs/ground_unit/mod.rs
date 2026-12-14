/*
    A ground unit its a unit thats capable of interacting with ground or air units mainly defined in the type
    it has

    Ground units can be separated in multiple types and subtypes, the main ones are:

    Infantry: On foot soldiers that battle in the ground
    Vehicle: Mostly for war or logistics, this category includes tanks, trucks, and others
    Air Defense: Anti-aircraft waponry but also service ones, stuff like radar vehicles, manpads, sams and others
    Structure: Stationary targets like buildings, bunkers and other ground structures
*/

use nalgebra::Vector3;
use pankarta_software::prelude::*;

use crate::ext::emitters::{Emitter, ParticleEmitters};
use crate::prefabs::aircraft::damage::effects;
use crate::prefabs::kill_feed::{self, Report};

pub mod air_defense;
mod utils;

use air_defense::AirDefenseType;

fn char_model(model: &mut Model) {
    let charred = Material::standard().color(Color::Rgb(22, 20, 18));
    let parts: Vec<String> = model.parts().map(|(name, _)| name.to_owned()).collect();
    for part in parts {
        model.set_part_material(&part, charred.clone());
    }
}

/// What a ground unit is - set once, when it's placed (see `ground_unit`).
#[derive(Clone, Debug)]
pub enum UnitType {
    Infantry,                   // On foot soldiers that battle in the ground
    Vehicle,                    // Tanks, trucks, and other vehicles that battle in the ground
    AirDefense(AirDefenseType), // Anti-aircraft like sams, manpads, and others
    Structure, // Stationary targets like buildings, bunkers and other ground structures
}

pub fn ground_unit(name: &str, position: Vector3<f32>, kind: UnitType) -> Node {
    let node = Node::new(name)
        .with_property(Transform3D {
            position,
            ..Default::default()
        })
        .with_behavior(GroundUnit::new(kind.clone()));
    match kind {
        UnitType::AirDefense(air_defense) => air_defense::air_defense(node, air_defense),
        // Nothing of their own yet - just the unit.
        UnitType::Infantry | UnitType::Vehicle | UnitType::Structure => node,
    }
}

/// What every ground unit has, whatever it is.
pub struct GroundUnit {
    pub debug: bool, // draws its debug gizmos (F5 in the sandbox)
    unit_type: UnitType,
    health: f32,
    wrecked: bool, // destroyed, and already shown as it
    hurt: Vec<(String, String, f32)>, // (by, weapon, hit points) since the last update, for the kill feed
}

// On a destroyed unit's node: what it does (a radar's sweep...) stops
pub struct Destroyed;

impl GroundUnit {
    pub fn new(unit_type: UnitType) -> Self {
        GroundUnit {
            debug: false,
            health: match unit_type {
                UnitType::Infantry => 20.0,
                UnitType::Vehicle | UnitType::AirDefense(_) => 100.0,
                UnitType::Structure => 300.0,
            },
            unit_type,
            wrecked: false,
            hurt: Vec::new(),
        }
    }

    // Hurt by a blast or a gun round; at 0 it's destroyed (shown on its next update)
    pub fn take_damage(&mut self, amount: f32, by: &str, weapon: &str) {
        if amount < 0.5 || self.health <= 0.0 {
            return;
        }
        self.health -= amount;
        self.hurt.push((by.to_owned(), weapon.to_owned(), amount));
    }

    /// What it is.
    pub fn unit_type(&self) -> &UnitType {
        &self.unit_type
    }
}

impl Behavior for GroundUnit {
    fn update(&mut self, node: &mut Node, scene: &mut SceneAccess, _app: &mut App) {
        let _timed = pankarta_software::core::tooling::profile::scope("ground unit update");
        let hurt = std::mem::take(&mut self.hurt);
        if self.health > 0.0 {
            for (by, _, dealt) in hurt {
                let target = node.id.clone();
                kill_feed::report(scene, Report::Damaged { by, target, part: None, dealt, destroyed: false });
            }
            return;
        }
        if self.wrecked {
            return;
        }
        self.wrecked = true;
        println!("{} destroyed", node.id);
        // The hit that finished it
        let by = hurt.into_iter().last().map(|(by, weapon, _)| (by, weapon));
        kill_feed::report(scene, Report::Down { target: node.id.clone(), by });
        node.set_property(Destroyed);
        // Burnt black, its parts and what turns on top of it
        if let Some(model) = node.get_property_mut::<Model>() {
            char_model(model);
        }
        if let Some(model) = scene.child_mut(&node.id, "antenna").and_then(|child| child.get_property_mut::<Model>()) {
            char_model(model);
        }
        node.set_property(
            ParticleEmitters::new()
                .add("wreck-smoke", Emitter::particles(effects::wreck_smoke()))
                .add("wreck-fire", Emitter::particles(effects::wreck_fire())),
        );
        if let Some(transform) = node.get_property::<Transform3D>() {
            scene.spawn(effects::explosion(&format!("{}:explosion", node.id), transform.position, 0.8));
        }
    }
}
