/*
    The types a plane's `hud.ron` is read into (`assets/planes/<plane>/hud.ron`). Roughly:

        (displays: {
            "hud": (
                mount: Glass(node: Some("Glass")),
                components: { "airspeed": (symbol: "airspeed_tape", params: {"scales": Bool(true)}) },
                always: [Plain("airspeed")],                    // every mode shows these
                modes: [ (name: "nav", master: Nav, show: [...], change: {...}) ],
            ),
            "hmd": ( mount: Head, uses: {"hud": ["airspeed"]}, ... ),
        })
*/

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

// A setting's value
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub enum Param {
    Number(f32),
    Bool(bool),
    Text(String),
    Pair(f32, f32),
}

// What a mode belongs to: the three master modes every plane's modes hang from (a plane may have only some)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Master {
    Nav,
    AA,
    AG,
}

// When a component shows: the fixed list, and `All`, `Any` and `Not` to combine them
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub enum Cond {
    GunSelected,
    Fox2, // a heat-seeker is selected (and left)
    Dogfight, // the air-to-air page picked is the close-in one
    Locked,
    LowAltitude,
    GearDown,
    MasterArm,
    InRange,
    All(Vec<Cond>),
    Any(Vec<Cond>),
    Not(Box<Cond>),
}

// A name in a list of what shows, alone or only `When` something holds
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub enum Entry {
    Plain(String),
    When(String, Cond),
}

impl Entry {
    pub fn name(&self) -> &str {
        match self {
            Entry::Plain(name) | Entry::When(name, _) => name,
        }
    }
}

// A symbol (see symbols.rs) with its settings; the ones left out take the symbol's own
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ComponentSpec {
    pub symbol: String,
    #[serde(default)]
    pub params: BTreeMap<String, Param>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Mode {
    pub name: String,
    pub master: Master,
    // The mode is the master mode's while this holds; the first of them that does wins, and the ones without a
    // `select` are what's left when none does (the first of those)
    #[serde(default)]
    pub select: Option<Cond>,
    // What the mode shows besides the display's `always`
    #[serde(default)]
    pub show: Vec<Entry>,
    // Settings changed for this mode only, by component
    #[serde(default)]
    pub change: BTreeMap<String, BTreeMap<String, Param>>,
}

// Where the display is: on the glass in front of the pilot, on the helmet, or over the picture of a camera
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub enum MountSpec {
    // The glass is the model's node `node`, or else these `corners` (the jet's frame, meters)
    Glass { node: Option<String>, corners: Option<Vec<(f32, f32, f32)>> },
    Head,
    Screen,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DisplaySpec {
    pub mount: MountSpec,
    #[serde(default)]
    pub components: BTreeMap<String, ComponentSpec>,
    // Components taken from another display, by display: `{"hud": ["airspeed"]}`
    #[serde(default)]
    pub uses: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub always: Vec<Entry>,
    // In the order the modes are cycled
    #[serde(default)]
    pub modes: Vec<Mode>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DisplaySet {
    pub displays: BTreeMap<String, DisplaySpec>,
}

impl DisplaySet {
    pub fn parse(text: &str) -> Result<DisplaySet, String> {
        let set: DisplaySet = ron::from_str(text).map_err(|error| error.to_string())?;
        let problems = set.check();
        if problems.is_empty() { Ok(set) } else { Err(problems.join("\n")) }
    }

    // `assets/planes/<plane>/hud.ron`
    pub fn load(plane: &str) -> Result<DisplaySet, String> {
        let path = Path::new("assets/planes").join(plane).join("hud.ron");
        let text = std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        DisplaySet::parse(&text).map_err(|error| format!("{}:\n{error}", path.display()))
    }
}
