/*
    From a display and a mode, what to draw now: `always` and the mode's `show`, the conditions that hold, each
    component with its settings (the mode's changes over the component's own). And the check of a whole file.
*/

use std::collections::BTreeMap;

use super::spec::{Cond, DisplaySet, DisplaySpec, Entry, Master, Param};
use super::symbols;

// The facts conditions read, worked out by the aircraft each frame
#[derive(Clone, Copy, Debug, Default)]
pub struct Flags {
    pub gun_selected: bool,
    pub dogfight: bool,
    pub fox2: bool,
    pub locked: bool,
    pub low_altitude: bool,
    pub gear_down: bool,
    pub master_arm: bool,
    pub in_range: bool,
}

impl Cond {
    pub fn holds(&self, flags: &Flags) -> bool {
        match self {
            Cond::GunSelected => flags.gun_selected,
            Cond::Dogfight => flags.dogfight,
            Cond::Fox2 => flags.fox2,
            Cond::Locked => flags.locked,
            Cond::LowAltitude => flags.low_altitude,
            Cond::GearDown => flags.gear_down,
            Cond::MasterArm => flags.master_arm,
            Cond::InRange => flags.in_range,
            Cond::All(all) => all.iter().all(|cond| cond.holds(flags)),
            Cond::Any(any) => any.iter().any(|cond| cond.holds(flags)),
            Cond::Not(cond) => !cond.holds(flags),
        }
    }
}

// A component to draw: its name, the symbol, and every setting the symbol takes that the file gave
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub name: String,
    pub symbol: String,
    pub params: BTreeMap<String, Param>,
}

impl DisplaySet {
    /*
        What `display` shows in mode `mode`, in order: its `always`, then the mode's `show`. None if the display
        or the mode isn't there.
    */
    pub fn resolve(&self, display: &str, mode: &str, flags: &Flags) -> Option<Vec<Resolved>> {
        let spec = self.displays.get(display)?;
        let mode = spec.modes.iter().find(|candidate| candidate.name == mode)?;
        let shown = spec.always.iter().chain(&mode.show).filter(|entry| match entry {
            Entry::Plain(_) => true,
            Entry::When(_, cond) => cond.holds(flags),
        });
        Some(
            shown
                .filter_map(|entry| {
                    let name = entry.name();
                    let (symbol, mut params) = self.component(spec, name)?;
                    if let Some(change) = mode.change.get(name) {
                        params.extend(change.clone());
                    }
                    Some(Resolved { name: name.to_string(), symbol, params })
                })
                .collect(),
        )
    }

    // The mode after `mode` of the same master mode, or the first when it was the last
    pub fn next_submode(&self, display: &str, mode: &str) -> Option<&str> {
        let modes = &self.displays.get(display)?.modes;
        let current = modes.iter().position(|candidate| candidate.name == mode)?;
        let same: Vec<usize> = (0..modes.len()).filter(|&at| modes[at].master == modes[current].master).collect();
        let at = same.iter().position(|&at| at == current)?;
        Some(&modes[same[(at + 1) % same.len()]].name)
    }

    /*
        The mode `display` is in when its master mode is `master` (the weapons system's) and `flags` hold: the
        first of the master mode's modes whose `select` holds, else the first without one, else its first. None
        when the display has no mode for that master mode.
    */
    pub fn active_mode(&self, display: &str, master: Master, flags: &Flags) -> Option<&str> {
        let modes: Vec<_> = self.displays.get(display)?.modes.iter().filter(|mode| mode.master == master).collect();
        let chosen = modes
            .iter()
            .find(|mode| mode.select.as_ref().is_some_and(|cond| cond.holds(flags)))
            .or_else(|| modes.iter().find(|mode| mode.select.is_none()))
            .or(modes.first())?;
        Some(&chosen.name)
    }

    // The first mode of `master`, None when the plane doesn't have that master mode
    pub fn first_of(&self, display: &str, master: Master) -> Option<&str> {
        self.displays.get(display)?.modes.iter().find(|mode| mode.master == master).map(|mode| mode.name.as_str())
    }

    // A component of `spec`: its own, or one it takes from another display with `uses` (that one's own settings)
    fn component(&self, spec: &DisplaySpec, name: &str) -> Option<(String, BTreeMap<String, Param>)> {
        if let Some(own) = spec.components.get(name) {
            return Some((own.symbol.clone(), own.params.clone()));
        }
        let (from, _) = spec.uses.iter().find(|(_, names)| names.iter().any(|used| used == name))?;
        let borrowed = self.displays.get(from)?.components.get(name)?;
        Some((borrowed.symbol.clone(), borrowed.params.clone()))
    }

    // Everything wrong with the file, each as a sentence naming where; empty when it's sound
    pub fn check(&self) -> Vec<String> {
        let mut problems = Vec::new();
        for (display, spec) in &self.displays {
            for (name, component) in &spec.components {
                check_component(&mut problems, display, name, component);
            }
            for (from, names) in &spec.uses {
                for name in names {
                    let there = self.displays.get(from).is_some_and(|other| other.components.contains_key(name));
                    if from == display || !there {
                        problems.push(format!("{display}: uses \"{name}\" from \"{from}\", which has no such component"));
                    }
                }
            }
            let known = |name: &str| self.component(spec, name).is_some();
            for entry in &spec.always {
                if !known(entry.name()) {
                    problems.push(format!("{display}: always shows \"{}\", which isn't a component", entry.name()));
                }
            }
            for (at, mode) in spec.modes.iter().enumerate() {
                if spec.modes[..at].iter().any(|earlier| earlier.name == mode.name) {
                    problems.push(format!("{display}: two modes called \"{}\"", mode.name));
                }
                for entry in &mode.show {
                    if !known(entry.name()) {
                        problems.push(format!("{display}/{}: shows \"{}\", which isn't a component", mode.name, entry.name()));
                    }
                }
                for (name, change) in &mode.change {
                    let shown = spec.always.iter().chain(&mode.show).any(|entry| entry.name() == name);
                    let Some((symbol, _)) = self.component(spec, name) else {
                        problems.push(format!("{display}/{}: changes \"{name}\", which isn't a component", mode.name));
                        continue;
                    };
                    if !shown {
                        problems.push(format!("{display}/{}: changes \"{name}\", which it doesn't show", mode.name));
                    }
                    if let Some(symbol) = symbols::symbol(&symbol) {
                        for (setting, value) in change {
                            if let Some(problem) = symbols::check_setting(symbol, setting, value) {
                                problems.push(format!("{display}/{}: {problem}", mode.name));
                            }
                        }
                    }
                }
            }
        }
        problems
    }
}

fn check_component(problems: &mut Vec<String>, display: &str, name: &str, component: &super::spec::ComponentSpec) {
    let Some(symbol) = symbols::symbol(&component.symbol) else {
        problems.push(format!("{display}/{name}: no symbol called \"{}\"", component.symbol));
        return;
    };
    for (setting, value) in &component.params {
        if let Some(problem) = symbols::check_setting(symbol, setting, value) {
            problems.push(format!("{display}/{name}: {problem}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"(displays: {
        "hud": (
            mount: Glass(node: Some("Glass"), corners: None),
            components: {
                "airspeed": (symbol: "airspeed_tape", params: {"scales": Bool(true)}),
                "ladder": (symbol: "pitch_ladder"),
                "arc": (symbol: "attitude_arc", params: {"radius": Number(6.0)}),
                "funnel": (symbol: "gun_funnel"),
            },
            always: [Plain("airspeed")],
            modes: [
                (name: "nav", master: Nav, show: [Plain("ladder")]),
                (name: "bvr", master: AA, show: [Plain("ladder")]),
                (name: "dogfight", master: AA, select: Some(Dogfight),
                    show: [Plain("arc"), When("funnel", All([GunSelected, Not(Locked)]))],
                    change: {"airspeed": {"scales": Bool(false)}}),
            ],
        ),
        "hmd": (
            mount: Head,
            uses: {"hud": ["airspeed"]},
            components: {"cue": (symbol: "seeker")},
            always: [Plain("airspeed"), Plain("cue")],
            modes: [(name: "aa", master: AA)],
        ),
    })"#;

    fn set() -> DisplaySet {
        DisplaySet::parse(FILE).unwrap()
    }

    fn names(resolved: Vec<Resolved>) -> Vec<String> {
        resolved.into_iter().map(|component| component.name).collect()
    }

    #[test]
    fn a_mode_shows_the_always_list_then_its_own() {
        let nav = set().resolve("hud", "nav", &Flags::default()).unwrap();
        assert_eq!(names(nav), ["airspeed", "ladder"]);
    }

    #[test]
    fn swapping_a_component_is_naming_another_one() {
        let dogfight = set().resolve("hud", "dogfight", &Flags::default()).unwrap();
        assert_eq!(names(dogfight), ["airspeed", "arc"]);
    }

    #[test]
    fn a_condition_shows_its_component_only_while_it_holds() {
        let set = set();
        let gun = Flags { gun_selected: true, ..Flags::default() };
        assert_eq!(names(set.resolve("hud", "dogfight", &gun).unwrap()), ["airspeed", "arc", "funnel"]);
        let locked = Flags { gun_selected: true, locked: true, ..Flags::default() };
        assert_eq!(names(set.resolve("hud", "dogfight", &locked).unwrap()), ["airspeed", "arc"]);
    }

    #[test]
    fn a_change_is_for_its_mode_alone() {
        let set = set();
        let scales = |mode| set.resolve("hud", mode, &Flags::default()).unwrap()[0].params["scales"].clone();
        assert_eq!(scales("nav"), Param::Bool(true));
        assert_eq!(scales("dogfight"), Param::Bool(false));
    }

    #[test]
    fn a_display_can_take_a_component_from_another() {
        let hmd = set().resolve("hmd", "aa", &Flags::default()).unwrap();
        assert_eq!(names(hmd.clone()), ["airspeed", "cue"]);
        assert_eq!(hmd[0].symbol, "airspeed_tape");
    }

    #[test]
    fn submodes_cycle_within_their_master_mode() {
        let set = set();
        assert_eq!(set.next_submode("hud", "bvr"), Some("dogfight"));
        assert_eq!(set.next_submode("hud", "dogfight"), Some("bvr"));
        assert_eq!(set.next_submode("hud", "nav"), Some("nav"));
        assert_eq!(set.first_of("hud", Master::AG), None, "this plane has no air-to-ground");
    }

    #[test]
    fn the_mode_is_the_master_modes_first_whose_condition_holds_else_its_plain_one() {
        let set = set();
        let calm = Flags::default();
        assert_eq!(set.active_mode("hud", Master::AA, &calm), Some("bvr"));
        let close = Flags { dogfight: true, ..Flags::default() };
        assert_eq!(set.active_mode("hud", Master::AA, &close), Some("dogfight"));
        assert_eq!(set.active_mode("hud", Master::Nav, &close), Some("nav"));
        assert_eq!(set.active_mode("hud", Master::AG, &close), None, "no air-to-ground on this plane");
    }

    #[test]
    fn mistakes_in_a_file_are_named() {
        let bad = FILE
            .replace("pitch_ladder", "pitch_ladderr")
            .replace(r#""scales": Bool(false)"#, r#""scale": Bool(false)"#)
            .replace(r#"Plain("cue")"#, r#"Plain("cuee")"#);
        let problems = DisplaySet::parse(&bad).unwrap_err();
        assert!(problems.contains(r#"hud/ladder: no symbol called "pitch_ladderr""#), "{problems}");
        assert!(problems.contains(r#"airspeed_tape has no setting "scale""#), "{problems}");
        assert!(problems.contains(r#"hmd: always shows "cuee""#), "{problems}");
    }
}
