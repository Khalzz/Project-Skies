/*
    Loading a weapon by its id (`"missiles/aim-9x"`): its folder's data.ron read (data.rs), its model's path
    resolved, every block checked - and finding which weapons there are.

    `get` is what the game uses: each weapon is read the first time it's asked for and kept, and everything
    after shares that one (an `Arc`) - every SAM, every hardpoint, every missile in the air. Its store too
    (stores::spec) is made from it, `carried` block and all, so the file's read once. `read` and `load` always
    go to the file: for the tests and the tools that list what's there.
*/

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use super::data;
use super::{ProjectileCategory, ProjectileSpec};

/// Where every weapon's folder lives: `<category>/<name>` under it
/// (`assets/weapons/missiles/aim-9x/`).
pub const WEAPONS_DIR: &str = "assets/weapons";

// Every weapon read so far, by id
fn cache() -> &'static Mutex<HashMap<String, Arc<ProjectileSpec>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<ProjectileSpec>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

impl ProjectileSpec {
    // The weapon `id`, read the first time it's asked for and shared from then on
    pub fn get(id: &str) -> Result<Arc<ProjectileSpec>, String> {
        if let Some(spec) = cache().lock().unwrap().get(id) {
            return Ok(spec.clone());
        }
        let spec = Arc::new(Self::read(id)?);
        cache().lock().unwrap().insert(id.to_owned(), spec.clone());
        Ok(spec)
    }

    // Read `id` again and put it in the cache in place of the one there - missiles already in the air keep the
    // one they were fired with (see stores::watch)
    pub fn reload(id: &str) -> Result<(), String> {
        let spec = Arc::new(Self::read(id)?);
        cache().lock().unwrap().insert(id.to_owned(), spec);
        Ok(())
    }

    // Every weapon read so far, by id
    pub fn cached_ids() -> Vec<String> {
        cache().lock().unwrap().keys().cloned().collect()
    }

    // Whether its model file is there - what `load` asks on top of `read`
    pub fn has_model(&self) -> bool {
        Path::new(&self.model.model).is_file()
    }

    /// The folder of weapon `id` (`"missiles/aim-9x"`).
    pub fn folder(id: &str) -> PathBuf {
        Path::new(WEAPONS_DIR).join(id)
    }

    /// Every weapon folder with a data.ron, by id, sorted - whether it loads
    /// or not.
    pub fn ids() -> Vec<String> {
        let mut ids = Vec::new();
        let Ok(categories) = std::fs::read_dir(WEAPONS_DIR) else { return ids };
        let weapons_only = |entry: &std::fs::DirEntry| ProjectileCategory::from_folder(&entry.file_name().to_string_lossy())
            .is_some_and(|category| category != ProjectileCategory::Bomb);
        for category in categories.filter_map(Result::ok).filter(|entry| entry.path().is_dir() && weapons_only(entry)) {
            let Ok(weapons) = std::fs::read_dir(category.path()) else { continue };
            for weapon in weapons.filter_map(Result::ok) {
                if weapon.path().join("data.ron").is_file() {
                    ids.push(format!("{}/{}", category.file_name().to_string_lossy(), weapon.file_name().to_string_lossy()));
                }
            }
        }
        ids.sort();
        ids
    }

    /// Every weapon that loads, by id - ones that don't are reported and
    /// left out.
    pub fn available() -> Vec<String> {
        Self::ids().into_iter()
            .filter(|id| match Self::load(id) {
                Ok(_) => true,
                Err(error) => {
                    eprintln!("{error} - not available");
                    false
                }
            })
            .collect()
    }

    /// Loads weapon `id` (`"missiles/aim-9x"`) - its data checked (see
    /// `read`), its model file there.
    pub fn load(id: &str) -> Result<ProjectileSpec, String> {
        let spec = Self::read(id)?;
        if !spec.has_model() {
            return Err(format!("weapon '{id}': model '{}' doesn't exist (export it from Blender as .glb)", spec.model.model));
        }
        Ok(spec)
    }

    /// `load` without the model file having to exist yet - the data alone.
    pub fn read(id: &str) -> Result<ProjectileSpec, String> {
        Self::category(id)?;
        let data_path = Self::folder(id).join("data.ron");
        let text = std::fs::read_to_string(&data_path)
            .map_err(|error| format!("weapon '{id}': couldn't read {}: {error}", data_path.display()))?;
        Self::from_text(id, &text)
    }

    // `read` from data.ron's `text`, already off the disk
    pub fn from_text(id: &str, text: &str) -> Result<ProjectileSpec, String> {
        let category = Self::category(id)?;
        let folder = Self::folder(id);
        let data_path = folder.join("data.ron");
        let data = data::parse(text)
            .map_err(|error| format!("weapon '{id}': {} isn't valid: {error}", data_path.display()))?;

        let mut model = data.model;
        model.model = folder.join(&model.model).to_string_lossy().into_owned();
        let spec = ProjectileSpec {
            id: id.to_owned(),
            category,
            model,
            physics: data.physics,
            motor: data.motor,
            aero: data.aero,
            guidance: data.guidance,
            fuze: data.fuze,
            warhead: data.warhead,
            hold_to_launch: data.hold_to_launch,
            carried: data.carried,
        };
        spec.check().map_err(|error| format!("weapon '{id}': {error}"))?;
        Ok(spec)
    }

    // What kind of weapon `id` is, from its category folder
    fn category(id: &str) -> Result<ProjectileCategory, String> {
        let category_folder = id.split('/').next().unwrap_or_default();
        ProjectileCategory::from_folder(category_folder)
            .ok_or_else(|| format!("weapon '{id}': '{category_folder}' isn't a weapon category (missiles, bombs or guns)"))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::prefabs::projectile::spec::{Seeker, ProjectileCategory, ProjectileSpec, SPEED_OF_SOUND};

    #[test]
    fn every_weapon_folders_data_is_valid() {
        // The data only - a model still to be exported doesn't fail this.
        let errors: Vec<String> = ProjectileSpec::ids().iter().filter_map(|id| ProjectileSpec::read(id).err()).collect();
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }

    #[test]
    fn the_aim_9x_reads_like_the_real_one() {
        let aim9 = ProjectileSpec::read("missiles/aim-9x").expect("assets/weapons/missiles/aim-9x should read");
        assert_eq!(aim9.category, ProjectileCategory::Missile);
        let guidance = aim9.guidance.as_ref().expect("the AIM-9X is guided");
        assert!(matches!(guidance.seeker, Seeker::InfraRed(_)));
        assert_eq!(aim9.physics.colliders.len(), 1);
        assert!(aim9.model.model.ends_with("aim-9.glb"));
        // Burns ~5 s, ~27 kg of propellant gone after.
        assert!((aim9.burn_time() - 5.2).abs() < 0.5);
        assert!(aim9.thrust_at(1.0) > 0.0);
        assert_eq!(aim9.thrust_at(aim9.burn_time() + 0.1), 0.0);
        assert!((aim9.mass_at(0.0) - aim9.physics.rigidbody.mass).abs() < 1e-3);
        assert!(aim9.mass_at(100.0) < aim9.physics.rigidbody.mass - 20.0);
        // Enough motor to pass Mach 2 - its impulse over its average mass,
        // no drag: a rough upper bound on what it can reach.
        let impulse: f32 = aim9.motor.phases.iter().map(|phase| phase.thrust * phase.duration).sum();
        let average_mass = (aim9.mass_at(0.0) + aim9.mass_at(aim9.burn_time())) * 0.5;
        assert!(impulse / average_mass > 2.0 * SPEED_OF_SOUND, "delta-v {:.0} m/s", impulse / average_mass);
    }

    #[test]
    fn the_aim_9x_loads_with_its_model() {
        let aim9 = ProjectileSpec::load("missiles/aim-9x").expect("the AIM-9X and its model should load");
        assert!(Path::new(&aim9.model.model).is_file());
        assert!(ProjectileSpec::available().contains(&"missiles/aim-9x".to_owned()));
    }

    #[test]
    fn get_reads_it_once_and_shares_it() {
        let first = ProjectileSpec::get("missiles/aim-9x").unwrap();
        let second = ProjectileSpec::get("missiles/aim-9x").unwrap();
        assert!(std::sync::Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn a_bad_category_folder_is_an_error() {
        assert!(ProjectileSpec::read("rockets/nothing").is_err());
    }
}
