use std::sync::Arc;

use nalgebra::{UnitQuaternion, Vector3};
use pankarta_software::gizmos::{GizmoColor, GizmoDrawer, Pose};

use crate::prefabs::loadout::mount::Mount;
use crate::prefabs::stores::StoreSpec;

/*
    One place a store hangs: `position` is where it attaches (meters in the unit's frame), `rotation` which way
    a store on it points - its nose along `rotation * -Z`, what a missile leaves along. The store hangs its own
    `hang` below it.
*/
#[derive(Clone, Debug)]
pub struct Hardpoint {
    pub name: String,
    pub position: Vector3<f32>,
    pub rotation: UnitQuaternion<f32>,
    pub accepts: Vec<Mount>,
    pub store: Option<Arc<StoreSpec>>,
    pub debug: bool, // draws its gizmo (F5 in the sandbox)
}

impl Hardpoint {
    pub fn new(name: &str, position: Vector3<f32>) -> Hardpoint {
        Hardpoint {
            name: name.to_owned(),
            position,
            rotation: UnitQuaternion::identity(),
            accepts: Vec::new(),
            store: None,
            debug: true,
        }
    }

    pub fn pointing(mut self, rotation: UnitQuaternion<f32>) -> Hardpoint {
        self.rotation = rotation;
        self
    }

    pub fn accepting(mut self, mounts: Vec<Mount>) -> Hardpoint {
        self.accepts = mounts;
        self
    }

    pub fn with_debug(mut self, debug: bool) -> Hardpoint {
        self.debug = debug;
        self
    }

    pub fn accepts(&self, store: &StoreSpec) -> bool {
        self.accepts.is_empty() || self.accepts.iter().any(|mount| mount.allows(store))
    }

    pub fn mass(&self) -> f32 {
        self.store.as_ref().map_or(0.0, |store| store.mass)
    }

    // Where the store on it sits, its center, in the unit's frame
    pub fn store_center(&self) -> Vector3<f32> {
        let hang = self.store.as_ref().map_or(0.0, |store| store.hang);
        self.position + self.rotation * (-Vector3::y() * hang)
    }

    // The name its store's node goes by, under the unit's
    pub fn node_name(&self) -> String {
        format!("store:{}", self.name)
    }

    pub fn debug(&self, g: &mut GizmoDrawer, pose: Pose) {
        if !self.debug {
            return;
        }
        let at = pose.point(self.position);
        let ahead = pose.point(self.position + self.rotation * -Vector3::z() * 0.6);
        let (color, contents) = match &self.store {
            Some(store) => (GizmoColor::GREEN, format!("{} ({:.0} kg)", store.label, store.mass)),
            None => (GizmoColor::GRAY, "empty".to_string()),
        };
        g.line(at, ahead).color(color).arrow().on_top();
        if self.store.is_some() {
            g.line(at, pose.point(self.store_center())).color(color).on_top();
        }
        g.cross(at, 0.25).color(color).on_top().label(format!("{}: {}", self.name, contents));
    }
}
