use crate::prefabs::stores::{StoreCategory, StoreSpec};

/*
    What a hardpoint takes: any one of its mounts allowing a store is enough, and a hardpoint with none takes
    anything. `Tag` is how to be specific without naming every store: "air-to-air" for every air-to-air
    missile, "370-gal" for one size of tank, "mk-80" for a family of bombs.
*/
#[derive(Clone, Debug, PartialEq)]
pub enum Mount {
    Category(StoreCategory),
    Tag(String),
    Store(String),
}

impl Mount {
    pub fn tag(tag: &str) -> Mount {
        Mount::Tag(tag.to_owned())
    }

    pub fn store(id: &str) -> Mount {
        Mount::Store(id.to_owned())
    }

    pub fn allows(&self, store: &StoreSpec) -> bool {
        match self {
            Mount::Category(category) => store.category == *category,
            Mount::Tag(tag) => store.has_tag(tag),
            Mount::Store(id) => store.id == *id,
        }
    }
}
