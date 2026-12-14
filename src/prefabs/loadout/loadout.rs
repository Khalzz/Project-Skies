use std::sync::Arc;

use nalgebra::{UnitQuaternion, Vector3};
use pankarta_software::core::app::App;
use pankarta_software::prelude::*;
use pankarta_software::gizmos::Pose;

use crate::prefabs::loadout::hardpoint::Hardpoint;
use crate::prefabs::loadout::setup::LoadoutSetup;
use crate::prefabs::stores::StoreSpec;

// A store let go of: where it was (the unit's frame), which way it pointed, what it is, and its node's name
pub struct Released {
    pub hardpoint: String,
    pub position: Vector3<f32>,
    pub rotation: UnitQuaternion<f32>,
    pub store: Arc<StoreSpec>,
    pub node_name: String,
}

#[derive(Clone, Debug, Default)]
pub struct Loadout {
    pub hardpoints: Vec<Hardpoint>,
    changed: bool, // something was hung or let go since the unit last asked (`take_changed`)
}

impl Loadout {
    pub fn new(hardpoints: Vec<Hardpoint>) -> Loadout {
        Loadout { hardpoints, changed: false }
    }

    pub fn hardpoint(&self, name: &str) -> Option<&Hardpoint> {
        self.hardpoints.iter().find(|hardpoint| hardpoint.name == name)
    }

    // Hangs the store `id` on `hardpoint` - refused when the hardpoint doesn't take it
    pub fn equip(&mut self, hardpoint: &str, id: &str) -> Result<(), String> {
        let store = StoreSpec::get(id)?;
        let Some(slot) = self.hardpoints.iter_mut().find(|candidate| candidate.name == hardpoint) else {
            return Err(format!("there's no hardpoint '{hardpoint}'"));
        };
        if !slot.accepts(&store) {
            return Err(format!("'{hardpoint}' doesn't take {} ({:?})", store.label, store.category));
        }
        slot.store = Some(store);
        self.changed = true;
        Ok(())
    }

    // Everything in `setup` hung where it can be; what couldn't, and why
    pub fn setup(&mut self, setup: &LoadoutSetup) -> Vec<String> {
        setup
            .stores
            .iter()
            .filter_map(|(hardpoint, id)| self.equip(hardpoint, id).err())
            .collect()
    }

    pub fn release(&mut self, hardpoint: &str) -> Option<Released> {
        let slot = self.hardpoints.iter_mut().find(|candidate| candidate.name == hardpoint)?;
        let position = slot.store_center();
        let store = slot.store.take()?;
        self.changed = true;
        Some(Released {
            hardpoint: slot.name.clone(),
            position,
            rotation: slot.rotation,
            store,
            node_name: slot.node_name(),
        })
    }

    pub fn mounted(&self) -> impl Iterator<Item = (&Hardpoint, &Arc<StoreSpec>)> {
        self.hardpoints
            .iter()
            .filter_map(|hardpoint| hardpoint.store.as_ref().map(|store| (hardpoint, store)))
    }

    // Each kind of store carried that `keep` wants, in hardpoint order, and how many of it
    pub fn kinds(&self, keep: impl Fn(&StoreSpec) -> bool) -> Vec<(Arc<StoreSpec>, usize)> {
        let mut kinds: Vec<(Arc<StoreSpec>, usize)> = Vec::new();
        for (_, store) in self.mounted().filter(|(_, store)| keep(store)) {
            match kinds.iter_mut().find(|(kind, _)| kind.id == store.id) {
                Some((_, count)) => *count += 1,
                None => kinds.push((store.clone(), 1)),
            }
        }
        kinds
    }

    pub fn mass(&self) -> f32 {
        self.hardpoints.iter().map(Hardpoint::mass).sum()
    }

    // Mass times where it hangs, summed: with `mass`, where the stores' center of mass is
    pub fn moment(&self) -> Vector3<f32> {
        self.hardpoints
            .iter()
            .map(|hardpoint| hardpoint.store_center() * hardpoint.mass())
            .sum()
    }

    // Where each store's drag acts (the unit's frame) and its drag area
    pub fn drag(&self) -> impl Iterator<Item = (Vector3<f32>, f32)> + '_ {
        self.hardpoints
            .iter()
            .filter_map(|hardpoint| hardpoint.store.as_ref().map(|store| (hardpoint.store_center(), store.drag_area)))
    }

    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    // The stores as the unit's children, to spawn with it: each one's model where it hangs
    pub fn store_nodes(&self) -> Vec<Node> {
        self.mounted()
            .map(|(hardpoint, store)| {
                Node::new(hardpoint.node_name())
                    .with_property(Transform3D {
                        position: hardpoint.store_center(),
                        rotation: hardpoint.rotation * store.model_rotation(),
                        ..Default::default()
                    })
                    .with_property(store.model())
            })
            .collect()
    }

    pub fn debug(&self, app: &mut App, pose: Pose) {
        app.gizmos.channel("hardpoints", |g| {
            for hardpoint in &self.hardpoints {
                hardpoint.debug(g, pose);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefabs::loadout::mount::Mount;
    use crate::prefabs::stores::StoreCategory;

    fn loadout() -> Loadout {
        Loadout::new(vec![
            Hardpoint::new("tip", Vector3::new(4.0, 0.0, 0.0)).accepting(vec![Mount::tag("air-to-air")]),
            Hardpoint::new("wet", Vector3::new(2.0, -0.1, 0.0))
                .accepting(vec![Mount::tag("370-gal"), Mount::Category(StoreCategory::Bomb)]),
            Hardpoint::new("any", Vector3::new(0.0, -0.8, 0.0)),
        ])
    }

    #[test]
    fn hardpoints_take_only_what_they_accept() {
        let mut loadout = loadout();
        assert!(loadout.equip("tip", "fuel_tanks/370-gal").is_err());
        assert!(loadout.equip("wet", "missiles/aim-9x").is_err());
        assert!(loadout.equip("wet", "fuel_tanks/300-gal").is_err());
        assert!(loadout.equip("tip", "missiles/aim-9x").is_ok());
        assert!(loadout.equip("wet", "fuel_tanks/370-gal").is_ok());
        assert!(loadout.equip("any", "missiles/aim-9x").is_ok());
        assert!(loadout.equip("nowhere", "missiles/aim-9x").is_err());
        assert!(loadout.take_changed() && !loadout.take_changed());
    }

    #[test]
    fn releasing_takes_the_store_and_its_mass_off() {
        let mut loadout = loadout();
        loadout.equip("tip", "missiles/aim-9x").unwrap();
        let mass = loadout.mass();
        assert!(mass > 80.0);
        let released = loadout.release("tip").unwrap();
        assert_eq!(released.store.id, "missiles/aim-9x");
        assert_eq!(loadout.mass(), 0.0);
        assert!(loadout.release("tip").is_none());
        assert_eq!(loadout.kinds(|_| true).len(), 0);
    }
}
