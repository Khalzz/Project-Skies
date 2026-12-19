/*
    Live edits to the stores' data.ron: every WATCH_INTERVAL_SECONDS
    it looks at each store and weapon read so far, and one whose file changed is read again and put in the caches
    in place of the old one. A file that doesn't read keeps the old values (and says why).

    What picks the new values up: every missile fired from then on (a launch takes its weapon from the cache, see
    Aircraft and Sam) and every store hung from then on. What doesn't: missiles already in the air, and what a
    hardpoint already carries - its mass, drag and hang stay until it's loaded again.
*/

use std::collections::HashMap;
use std::path::Path;
use std::time::SystemTime;

use super::spec::StoreSpec;
use crate::prefabs::projectile::spec::{ProjectileSpec, WEAPONS_DIR};

const WATCH_INTERVAL_SECONDS: f32 = 0.5;

#[derive(Default)]
pub struct StoreWatch {
    since_last_check: f32,
    modified: HashMap<String, Option<SystemTime>>, // each watched file's last change, by store id
}

impl StoreWatch {
    pub fn update(&mut self, delta_time: f32) {
        self.since_last_check += delta_time;
        if self.since_last_check < WATCH_INTERVAL_SECONDS {
            return;
        }
        self.since_last_check = 0.0;

        let weapons = ProjectileSpec::cached_ids();
        let stores = StoreSpec::cached_ids();
        let mut ids: Vec<&String> = weapons.iter().chain(stores.iter()).collect();
        ids.sort();
        ids.dedup();
        for id in ids {
            let modified = modified_time(id);
            // Seen for the first time: that's the version already read
            let Some(last) = self.modified.insert(id.clone(), modified) else { continue };
            if last == modified {
                continue;
            }
            // The weapon first: a missile's store is made from it
            let reloaded = if weapons.contains(id) { ProjectileSpec::reload(id) } else { Ok(()) }
                .and_then(|_| if stores.contains(id) { StoreSpec::reload(id) } else { Ok(()) });
            match reloaded {
                Ok(()) => println!("{id}: data.ron reloaded"),
                Err(error) => eprintln!("{error} - keeping the previous values"),
            }
        }
    }
}

fn modified_time(id: &str) -> Option<SystemTime> {
    std::fs::metadata(Path::new(WEAPONS_DIR).join(id).join("data.ron"))
        .and_then(|metadata| metadata.modified())
        .ok()
}
