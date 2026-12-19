/*
    A store's definition, shared by every hardpoint that carries one. Read once from its data.ron and kept
    (`StoreSpec::get`), so a hundred AIM-9s are one definition.

    The folder it's in says what it is: missiles/, bombs/, fuel_tanks/, pods/. Weapons (missiles, bombs) keep
    their old data.ron (see weapon.rs) with a `carried: ( ... )` block added; everything else is just this:

        (
            shape: (length: 5.3, diameter: 0.68), // or model: ( ... ) like a weapon's
            mass: 1290.0,                         // kg, as hung
            carried: (
                tags: ["370-gal"],   // what hardpoints can ask for (see loadout::Mount)
                drag_area: 0.12,     // m²: drag coefficient x area, its drag while carried is q x this
                hang: 0.45,          // m from the hardpoint down to its center line
            ),
        )
*/

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use nalgebra::{UnitQuaternion, Vector3};
use pankarta_software::prelude::*;
use serde::Deserialize;

use crate::prefabs::stores::carried::Carried;
use crate::prefabs::projectile::spec::{Warhead, ProjectileModel, ProjectileSpec, WEAPONS_DIR};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
pub enum StoreCategory {
    Missile,
    Bomb,
    FuelTank,
    Pod,
}

impl StoreCategory {
    pub fn from_folder(folder: &str) -> Option<StoreCategory> {
        match folder {
            "missiles" => Some(StoreCategory::Missile),
            "bombs" => Some(StoreCategory::Bomb),
            "fuel_tanks" => Some(StoreCategory::FuelTank),
            "pods" => Some(StoreCategory::Pod),
            _ => None,
        }
    }

    // Something fired or dropped at a target, not just carried
    pub fn is_weapon(self) -> bool {
        matches!(self, StoreCategory::Missile | StoreCategory::Bomb)
    }
}

// A plain body of revolution: a stand-in until the store has a model of its own
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Shape {
    pub length: f32,
    pub diameter: f32,
}

#[derive(Clone, Debug)]
pub enum StoreModel {
    File(ProjectileModel),
    Shape(Shape),
}

#[derive(Deserialize)]
struct StoreData {
    model: Option<ProjectileModel>,
    shape: Option<Shape>,
    mass: f32,
    #[serde(default)]
    carried: Carried,
    fall_drag: Option<f32>,   // bombs: drag coefficient x area falling, m²
    warhead: Option<Warhead>, // bombs
}

#[derive(Clone, Debug)]
pub struct StoreSpec {
    pub id: String, // its folder under assets/weapons: "missiles/aim-9x"
    pub category: StoreCategory,
    pub label: String, // how the HUD and the debug views name it: "AIM-9X"
    pub tags: Vec<String>,
    pub mass: f32,      // kg, as hung
    pub drag_area: f32, // m², while carried
    pub hang: f32,      // m below its hardpoint
    pub model: StoreModel,
    pub weapon: Option<Arc<ProjectileSpec>>, // how it flies once it's fired (missiles)
    pub warhead: Option<Warhead>,   // a dumb bomb's (see prefabs::projectile::bomb)
    pub fall_drag: f32,             // m², a dumb bomb falling
}

fn cache() -> &'static Mutex<HashMap<String, Arc<StoreSpec>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<StoreSpec>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn ron_options() -> ron::Options {
    ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
}

impl StoreSpec {
    // The store `id`, read the first time it's asked for
    pub fn get(id: &str) -> Result<Arc<StoreSpec>, String> {
        if let Some(spec) = cache().lock().unwrap().get(id) {
            return Ok(spec.clone());
        }
        let spec = Arc::new(StoreSpec::read(id)?);
        cache().lock().unwrap().insert(id.to_owned(), spec.clone());
        Ok(spec)
    }

    // Read `id` again and put it in the cache in place of the one there - a missile's weapon has to be reloaded
    // first, it's made from that (see stores::watch)
    pub fn reload(id: &str) -> Result<(), String> {
        let spec = Arc::new(StoreSpec::read(id)?);
        cache().lock().unwrap().insert(id.to_owned(), spec);
        Ok(())
    }

    // Every store read so far, by id
    pub fn cached_ids() -> Vec<String> {
        cache().lock().unwrap().keys().cloned().collect()
    }

    pub fn read(id: &str) -> Result<StoreSpec, String> {
        let folder = Path::new(WEAPONS_DIR).join(id);
        let category_folder = id.split('/').next().unwrap_or_default();
        let category = StoreCategory::from_folder(category_folder).ok_or_else(|| {
            format!("store '{id}': '{category_folder}' isn't a store category (missiles, bombs, fuel_tanks or pods)")
        })?;
        let label = id.rsplit('/').next().unwrap_or(id).to_uppercase();

        // Bombs are dumb: nothing flies them but the air, so they read like any other store, plus a warhead
        if category == StoreCategory::Missile {
            let weapon = ProjectileSpec::get(id)?;
            let carried = weapon.carried.clone();
            let radius = weapon.aero.diameter / 2.0;
            return Ok(StoreSpec {
                id: id.to_owned(),
                category,
                label,
                tags: carried.tags,
                mass: weapon.physics.rigidbody.mass,
                drag_area: carried
                    .drag_area
                    .unwrap_or_else(|| weapon.drag_coefficient(0.0) * weapon.reference_area()),
                hang: carried.hang.unwrap_or(radius),
                model: StoreModel::File(weapon.model.clone()),
                weapon: Some(weapon),
                warhead: None,
                fall_drag: 0.0,
            });
        }

        let data_path = folder.join("data.ron");
        let text = std::fs::read_to_string(&data_path)
            .map_err(|error| format!("store '{id}': couldn't read {}: {error}", data_path.display()))?;
        let data: StoreData = ron_options()
            .from_str(&text)
            .map_err(|error| format!("store '{id}': {} isn't valid: {error}", data_path.display()))?;
        let model = match (data.model, data.shape) {
            (Some(mut model), _) => {
                model.model = folder.join(&model.model).to_string_lossy().into_owned();
                StoreModel::File(model)
            }
            (None, Some(shape)) => StoreModel::Shape(shape),
            (None, None) => return Err(format!("store '{id}': needs a model or a shape")),
        };
        if data.mass <= 0.0 {
            return Err(format!("store '{id}': mass has to be more than 0"));
        }
        if category == StoreCategory::Bomb && data.warhead.is_none() {
            return Err(format!("store '{id}': a bomb needs a warhead"));
        }
        let radius = match &model {
            StoreModel::Shape(shape) => shape.diameter / 2.0,
            StoreModel::File(_) => 0.0,
        };
        Ok(StoreSpec {
            id: id.to_owned(),
            category,
            label,
            tags: data.carried.tags,
            mass: data.mass,
            drag_area: data.carried.drag_area.unwrap_or(0.0),
            hang: data.carried.hang.unwrap_or(radius),
            model,
            weapon: None,
            warhead: data.warhead,
            fall_drag: data.fall_drag.unwrap_or(0.0),
        })
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|own| own == tag)
    }

    // How long it is and how thick, for its inertia once it's dropped
    pub fn size(&self) -> (f32, f32) {
        match &self.model {
            StoreModel::Shape(shape) => (shape.length, shape.diameter),
            StoreModel::File(model) => (
                model.scale,
                self.weapon.as_ref().map_or(model.scale * 0.1, |weapon| weapon.aero.diameter),
            ),
        }
    }

    /*
        What it looks like, its nose along -Z like an aircraft's. `model_rotation` turns it that way: a weapon's
        model is built nose +Z (see ProjectileModel::rotation), so it's turned round; a shape is built that way.
    */
    pub fn model(&self) -> Model {
        match &self.model {
            StoreModel::File(model) => Model::file(crate::asset_relative(&model.model))
                .double_sided(DoubleSidedMeshes::Meshes(model.double_sided.clone()))
                .transform(Transform3D {
                    scale: Vector3::repeat(model.scale),
                    ..Default::default()
                }),
            StoreModel::Shape(shape) => Model::new()
                .material(Material::standard().color(match self.category {
                    StoreCategory::Bomb => Color::Rgb(75, 85, 55),
                    _ => Color::Rgb(150, 156, 150),
                }))
                .part("body", shape_mesh(shape)),
        }
    }

    pub fn model_rotation(&self) -> UnitQuaternion<f32> {
        match &self.model {
            StoreModel::File(model) => UnitQuaternion::from_axis_angle(&Vector3::y_axis(), PI) * model.rotation(),
            StoreModel::Shape(_) => UnitQuaternion::identity(),
        }
    }
}

// A tank-like body: a blunt tail, a long straight middle, a pointed nose - centered, nose along -Z
fn shape_mesh(shape: &Shape) -> Mesh {
    let (length, radius) = (shape.length, shape.diameter / 2.0);
    let profile = [(0.0, 0.2), (0.1, 0.75), (0.22, 1.0), (0.7, 1.0), (0.88, 0.65), (1.0, 0.0)];
    profile
        .iter()
        .fold(Mesh::profile_shape(16), |mesh, &(along, width)| mesh.ring(along * length, width * radius))
        .transform(Transform3D {
            position: Vector3::new(0.0, 0.0, length / 2.0),
            rotation: UnitQuaternion::from_axis_angle(&Vector3::x_axis(), -FRAC_PI_2),
            ..Default::default()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_aim_9x_is_an_air_to_air_missile() {
        let aim9 = StoreSpec::get("missiles/aim-9x").unwrap();
        assert_eq!(aim9.category, StoreCategory::Missile);
        assert!(aim9.has_tag("air-to-air"));
        assert!(aim9.weapon.is_some() && aim9.mass > 80.0 && aim9.drag_area > 0.0);
        assert_eq!(aim9.label, "AIM-9X");
    }

    #[test]
    fn fuel_tanks_are_shapes_with_a_mass() {
        for id in ["fuel_tanks/370-gal", "fuel_tanks/300-gal"] {
            let tank = StoreSpec::get(id).unwrap();
            assert_eq!(tank.category, StoreCategory::FuelTank);
            assert!(tank.weapon.is_none() && tank.mass > 0.0);
            assert!(matches!(tank.model, StoreModel::Shape(_)));
        }
    }
}
