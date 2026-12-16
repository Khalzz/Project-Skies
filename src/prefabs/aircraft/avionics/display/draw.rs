/*
    The components of a display's mode as the picture the renderer projects (the HUD's `Symbology`): each symbol
    drawn in the order the mode lists them, with the settings the file gives.

    The symbols are the legacy HUD's functions for now (see ../legacy): what's being proved here is the choosing and
    placing of them from the file. They move out of legacy as each page is matched. A symbol this doesn't draw yet
    is returned in `skipped` and the test for its page isn't there.
*/

use nalgebra::{Vector2, Vector3};

use super::resolve::{Flags, Resolved};
use super::spec::{DisplaySet, Master, Param};
use crate::prefabs::aircraft::avionics::legacy::hud::{
    airspeed_tape, altitude_tape, at, boresight, clamp_to, data, deg, flight_path, scaled, flight_path_marker, heading_tape,
    attitude_arc, launch_zone, on_hud, pipper_symbols, pitch_ladder, radar_altitude, range_scale, seeker_mark, vertical_scan, use_layout, Align, Hud, Placing, Symbology, WeaponSymbols,
    Page, BLINK_PERIOD, FEET_PER_M, FLASH_PERIOD, G_Y, KNOTS_PER_MS, TAPE_CENTER, TAPE_HALF,
};
use crate::prefabs::aircraft::avionics::legacy::gunsight::{self, GunCue};
use crate::prefabs::aircraft::sensors::sensors::Sensors;

// What a frame is drawn from: the aircraft's state as the first HUD keeps it, and what it sees
pub struct Frame<'a> {
    pub hud: &'a Hud,
    pub sensors: &'a Sensors,
    pub area: &'a [Vector2<f32>], // what shows from the eye (see Optics::visible)
    pub resting_eye: Vector3<f32>,
    pub weapons: Option<&'a WeaponSymbols>, // the weapons system's cue; none in NAV
    pub gun: Option<&'a GunCue>,
}

/*
    `display` in the mode its master mode and `flags` pick (see DisplaySet::active_mode), drawn; with the names of the components that weren't (a symbol not drawn yet). None
    when the display or the mode isn't in the file.
*/
pub fn draw(set: &DisplaySet, display: &str, master: Master, flags: &Flags, frame: &Frame) -> Option<(Symbology, Vec<String>)> {
    let mode = set.active_mode(display, master, flags)?;
    let components = set.resolve(display, mode, flags)?;
    let mut picture = Symbology::default();
    let mut skipped = Vec::new();
    let hud = frame.hud;
    // Blinking when something leaves the jet: nothing for its dark half
    if hud.blink > 0.0 && (hud.blink / BLINK_PERIOD) as u32 % 2 == 1 {
        return Some((picture, skipped));
    }
    let layout = hud.layout;
    use_layout(layout);
    let placing = Placing { shift: hud.layout_shift(frame.resting_eye, &layout), fixed: 1.0, reach: None };
    let below = TAPE_CENTER - TAPE_HALF;
    let sensors = frame.sensors;
    // Where the flight path marker is: held inside what shows
    let path = flight_path(sensors);
    let marker = on_hud(sensors.attitude.inverse() * path)
        .map_or(Vector2::zeros(), |marker| clamp_to(frame.area, marker, deg(1.0)));

    for component in &components {
        let setting = Settings(component);
        match component.symbol.as_str() {
            "airspeed_tape" => {
                let scales = setting.bool("scales", true);
                picture.shifted(placing, |picture| airspeed_tape(picture, sensors.calibrated_airspeed * KNOTS_PER_MS, scales));
            }
            "altitude_tape" => {
                let scales = setting.bool("scales", true);
                picture.shifted(placing, |picture| altitude_tape(picture, sensors.pressure_altitude * FEET_PER_M, scales));
            }
            "mach_readout" => {
                let place = setting.pair("at", (-10.0, below - 1.5));
                picture.shifted(placing, |picture| {
                    picture.text(at(place.0, place.1), format!("{:.2}", sensors.mach), Align::Left)
                });
            }
            "pitch_ladder" => pitch_ladder(&mut picture, sensors, path, sensors.attitude.inverse(), placing.reach, 1.0),
            "flight_path_marker" => flight_path_marker(&mut picture, marker, placing.fixed),
            "heading_tape" => picture.shifted(placing, |picture| heading_tape(picture, sensors.heading)),
            "boresight_cross" => boresight(&mut picture, &layout, placing.fixed),
            "radar_altitude" => {
                let flash_off = setting.bool("flashes", true) && hud.low_altitude && hud.clock >= FLASH_PERIOD / 2.0;
                let feet = sensors.radar_altitude.map(|height| height * FEET_PER_M);
                picture.shifted(placing, |picture| radar_altitude(picture, feet, hud.alow, flash_off));
            }
            "data_readout" => picture.shifted(placing, |picture| data(picture, sensors, hud.max_g)),
            "mode_label" => {
                let place = setting.pair("at", (-10.0, below - 3.9));
                let text = setting.text("text", "");
                picture.shifted(placing, |picture| picture.text(at(place.0, place.1), text, Align::Left));
            }
            "load_factor" => {
                let place = setting.pair("at", (-10.5, G_Y));
                picture.shifted(placing, |picture| {
                    picture.text(at(place.0, place.1), format!("{:.1}", sensors.load_factor), Align::Left)
                });
            }
            "weapon_status" => {
                let place = setting.pair("at", (-10.0, below - 3.9));
                if let Some(weapons) = frame.weapons.filter(|weapons| !weapons.status.is_empty()) {
                    picture.shifted(placing, |picture| {
                        picture.text(at(place.0, place.1), weapons.status.clone(), Align::Left)
                    });
                }
            }
            "gun_rounds" => {
                let place = setting.pair("at", (-10.0, below - 5.1));
                if let Some(gun) = frame.gun {
                    picture.shifted(placing, |picture| {
                        picture.text(at(place.0, place.1), format!("GUN {}", gun.rounds), Align::Left)
                    });
                }
            }
            "ccip_pipper" => {
                if let Some(weapons) = frame.weapons {
                    pipper_symbols(&mut picture, sensors, frame.area, weapons, marker, placing);
                }
            }
            "gun_funnel" => {
                if let (Some(gun), Some(weapons)) = (frame.gun, frame.weapons) {
                    // Locked, where to put the enemy: the pipper at its range
                    let range = weapons.range.map_or(gunsight::DEFAULT_RANGE, |scale| scale.range);
                    let pipper = setting.bool("pipper", true) || weapons.gun_locked;
                    gunsight::draw(&mut picture, &gun.impacts, pipper.then_some(range));
                }
            }
            "attitude_arc" => {
                // Its size from the file, else the layout's; the middle of the layout, between the tapes
                let radius = setting.number("radius", layout.arc_radius);
                let middle = Vector2::new(deg(layout.arc_x), scaled(TAPE_CENTER) + deg(layout.arc_y));
                picture.shifted(placing.moved(middle), |picture| attitude_arc(picture, sensors, scaled(radius)));
            }
            "seeker" => {
                if let Some(weapons) = frame.weapons {
                    seeker_mark(&mut picture, sensors, frame.area, weapons, placing);
                }
            }
            "range_scale" | "launch_zone" => {
                if let Some(scale) = frame.weapons.and_then(|weapons| weapons.range) {
                    let launch = component.symbol == "launch_zone";
                    picture.shifted(placing, |picture| {
                        if launch { launch_zone(picture, &scale) } else { range_scale(picture, &scale) }
                    });
                }
            }
            "vertical_scan" => {
                if frame.weapons.is_some_and(|weapons| weapons.vertical_scan) {
                    vertical_scan(&mut picture);
                }
            }
            _ => skipped.push(component.name.clone()),
        }
    }
    Some((picture, skipped))
}

/*
    The master mode the weapons system's page is in, for now (it has the page, not the master mode): none, NAV.
*/
pub fn master_of(weapons: Option<&WeaponSymbols>) -> Master {
    match weapons.map(|weapons| weapons.page) {
        None => Master::Nav,
        Some(Page::Radar | Page::Dogfight) => Master::AA,
        Some(Page::Ccip | Page::Strafe) => Master::AG,
    }
}

// What a mode's conditions read, from what the HUD is drawing
pub fn flags_of(hud: &Hud, weapons: Option<&WeaponSymbols>) -> Flags {
    Flags {
        gun_selected: weapons.is_some_and(|weapons| weapons.gun_selected),
        dogfight: weapons.is_some_and(|weapons| weapons.page == Page::Dogfight),
        locked: weapons.is_some_and(|weapons| weapons.gun_locked),
        low_altitude: hud.low_altitude,
        in_range: weapons.and_then(|weapons| weapons.range).is_some_and(|scale| scale.in_range),
        ..Flags::default()
    }
}

// A component's settings, the symbol's own default where the file has none
struct Settings<'a>(&'a Resolved);

impl Settings<'_> {
    fn bool(&self, name: &str, default: bool) -> bool {
        match self.0.params.get(name) {
            Some(Param::Bool(value)) => *value,
            _ => default,
        }
    }

    fn number(&self, name: &str, default: f32) -> f32 {
        match self.0.params.get(name) {
            Some(Param::Number(value)) => *value,
            _ => default,
        }
    }

    fn pair(&self, name: &str, default: (f32, f32)) -> (f32, f32) {
        match self.0.params.get(name) {
            Some(Param::Pair(x, y)) => (*x, *y),
            _ => default,
        }
    }

    fn text(&self, name: &str, default: &str) -> String {
        match self.0.params.get(name) {
            Some(Param::Text(text)) => text.clone(),
            _ => default.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefabs::aircraft::avionics::legacy::snapshots::{expected, flight, hud_of, scenario, written};

    // The first HUD system's picture of the F-16 in the snapshots' flight, from the file's page `mode`
    fn drawn(page: &str) -> (String, Vec<String>) {
        let set = DisplaySet::load("f16").unwrap();
        let hud = hud_of(page);
        let eye = Vector3::new(0.0, 0.99, -6.375);
        let area = hud.optics.visible(eye);
        let sensors = flight();
        let (weapons, gun) = scenario(page);
        let frame = Frame { hud: &hud, sensors: &sensors, area: &area, resting_eye: eye, weapons: weapons.as_ref(), gun: gun.as_ref() };
        let flags = flags_of(&hud, weapons.as_ref());
        let (picture, skipped) = draw(&set, "hud", master_of(weapons.as_ref()), &flags, &frame).unwrap();
        (written(&picture), skipped)
    }

    // Each page of hud.ron drawn, is what the first HUD system's snapshot of it has
    fn matches(page: &str) {
        let (picture, skipped) = drawn(page);
        assert!(skipped.is_empty(), "{page}: not drawn yet: {skipped:?}");
        assert!(picture == expected(page), "the {page} page from hud.ron differs from legacy/snapshots/{page}.txt");
    }

    #[test]
    fn the_warning_and_the_blink_are_drawn_as_the_first_hud_draws_them() {
        for state in ["nav_low", "nav_blink_dark", "nav_blink_lit"] {
            matches(state);
        }
    }

    #[test]
    fn the_nav_page_is_drawn_as_the_first_hud_draws_it() {
        matches("nav");
    }

    #[test]
    fn the_ccip_page_is_drawn_as_the_first_hud_draws_it() {
        matches("ccip");
    }

    #[test]
    fn the_dogfight_page_is_drawn_as_the_first_hud_draws_it() {
        matches("dogfight");
    }

    #[test]
    fn the_aam_page_is_drawn_as_the_first_hud_draws_it() {
        matches("aam");
    }

    #[test]
    fn the_aam_page_with_the_gun_is_drawn_as_the_first_hud_draws_it() {
        matches("aam_gun");
    }

    #[test]
    fn the_strafe_page_is_drawn_as_the_first_hud_draws_it() {
        matches("strafe");
    }
}
