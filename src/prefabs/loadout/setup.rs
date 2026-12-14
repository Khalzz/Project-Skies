// What to hang where when a unit is spawned: hardpoint name -> store id ("missiles/aim-9x")
#[derive(Clone, Debug, Default)]
pub struct LoadoutSetup {
    pub stores: Vec<(String, String)>,
}

impl LoadoutSetup {
    pub fn new() -> LoadoutSetup {
        LoadoutSetup::default()
    }

    pub fn with(mut self, hardpoint: &str, store: &str) -> LoadoutSetup {
        self.stores.push((hardpoint.to_owned(), store.to_owned()));
        self
    }
}
