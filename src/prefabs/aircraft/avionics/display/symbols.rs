/*
    The symbols a component can be, and the settings each one takes. This is the list a hud.ron is checked
    against: a symbol or setting that isn't here is an error the file's author sees, named.

    Drawing them is draw.rs's (the legacy HUD's functions for now); this says only what exists. A setting is listed
    only once the drawing reads it, so a file can't set what does nothing.
*/

use super::spec::Param;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Number,
    Bool,
    Text,
    Pair,
}

impl Kind {
    pub fn of(param: &Param) -> Kind {
        match param {
            Param::Number(_) => Kind::Number,
            Param::Bool(_) => Kind::Bool,
            Param::Text(_) => Kind::Text,
            Param::Pair(..) => Kind::Pair,
        }
    }
}

pub struct Setting {
    pub name: &'static str,
    pub kind: Kind,
}

const fn setting(name: &'static str, kind: Kind) -> Setting {
    Setting { name, kind }
}

pub struct Symbol {
    pub name: &'static str,
    pub settings: &'static [Setting],
}

const AT: Setting = setting("at", Kind::Pair);

pub const SYMBOLS: &[Symbol] = &[
    Symbol { name: "airspeed_tape", settings: &[setting("scales", Kind::Bool)] },
    Symbol { name: "altitude_tape", settings: &[setting("scales", Kind::Bool)] },
    Symbol { name: "mach_readout", settings: &[AT] },
    Symbol { name: "pitch_ladder", settings: &[] },
    Symbol { name: "heading_tape", settings: &[] },
    Symbol { name: "flight_path_marker", settings: &[] },
    Symbol { name: "boresight_cross", settings: &[] },
    Symbol { name: "attitude_arc", settings: &[setting("radius", Kind::Number)] },
    Symbol { name: "radar_altitude", settings: &[setting("flashes", Kind::Bool)] },
    Symbol { name: "data_readout", settings: &[] },
    Symbol { name: "load_factor", settings: &[AT] },
    Symbol { name: "mode_label", settings: &[AT, setting("text", Kind::Text)] },
    Symbol { name: "weapon_status", settings: &[AT] },
    Symbol { name: "ccip_pipper", settings: &[] },
    Symbol { name: "gun_funnel", settings: &[setting("pipper", Kind::Bool)] },
    Symbol { name: "gun_rounds", settings: &[AT] },
    Symbol { name: "seeker", settings: &[] },
    Symbol { name: "range_scale", settings: &[] },
    Symbol { name: "launch_zone", settings: &[] },
    Symbol { name: "vertical_scan", settings: &[] },
    // The helmet display's
    Symbol { name: "hmd_cross", settings: &[] },
    Symbol { name: "bearing_readout", settings: &[] },
    Symbol { name: "speed_readout", settings: &[] },
    Symbol { name: "altitude_readout", settings: &[] },
    Symbol { name: "hmd_seeker", settings: &[] },
    Symbol { name: "hmd_lock", settings: &[] },
];

pub fn symbol(name: &str) -> Option<&'static Symbol> {
    SYMBOLS.iter().find(|symbol| symbol.name == name)
}

// Why `param` isn't a setting of `symbol`, or None if it is
pub fn check_setting(symbol: &Symbol, name: &str, value: &Param) -> Option<String> {
    match symbol.settings.iter().find(|setting| setting.name == name) {
        None => {
            let known: Vec<&str> = symbol.settings.iter().map(|setting| setting.name).collect();
            Some(format!("{} has no setting \"{name}\" (it has: {})", symbol.name, known.join(", ")))
        }
        Some(setting) if setting.kind != Kind::of(value) => {
            Some(format!("{}'s \"{name}\" is a {:?}, not a {:?}", symbol.name, setting.kind, Kind::of(value)))
        }
        Some(_) => None,
    }
}
