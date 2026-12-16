/*
    The helmet display's components as the picture the renderer projects: the head-fixed counterpart of draw.rs.
    It's drawn from the head (where it's turned, what's in view) and the seeker's state, not from the glass.
*/

use nalgebra::{UnitQuaternion, Vector2};

use super::resolve::Flags;
use super::spec::{DisplaySet, Master};
use crate::prefabs::aircraft::avionics::legacy::hmd::{
    altitude, bearing, cross, lock_mark, seeker_mark, speed, Boresight, Lock,
};
use crate::prefabs::aircraft::avionics::legacy::hud::Symbology;
use crate::prefabs::aircraft::sensors::sensors::Sensors;

// What a helmet frame is drawn from
pub struct HmdFrame<'a> {
    pub sensors: &'a Sensors,
    pub head: UnitQuaternion<f32>,   // where the head is turned
    pub half_view: Vector2<f32>,     // the tangents of half the view's width and height
    pub boresight: Option<Boresight>, // the seeker's symbol while a heat-seeker is cued
    pub lock: Option<Lock>,
    pub size: f32, // what its sizes are multiplied by (hmd::fixed_size)
}

// `display` in the mode its master mode picks, drawn; with the components not drawn. None: no such display or mode
pub fn draw_hmd(set: &DisplaySet, display: &str, master: Master, flags: &Flags, frame: &HmdFrame) -> Option<(Symbology, Vec<String>)> {
    let mode = set.active_mode(display, master, flags)?;
    let mut picture = Symbology::default();
    let mut skipped = Vec::new();
    for component in set.resolve(display, mode, flags)? {
        match component.symbol.as_str() {
            "hmd_cross" => cross(&mut picture, frame.size),
            "bearing_readout" => bearing(&mut picture, frame.sensors, frame.head, frame.size),
            "speed_readout" => speed(&mut picture, frame.sensors, frame.size),
            "altitude_readout" => altitude(&mut picture, frame.sensors, frame.size),
            "hmd_seeker" => seeker_mark(&mut picture, frame.boresight, frame.size),
            "hmd_lock" => lock_mark(&mut picture, frame.head, frame.half_view, frame.lock, frame.size),
            _ => skipped.push(component.name),
        }
    }
    Some((picture, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefabs::aircraft::avionics::legacy::snapshots::{expected, flight, hmd_scene, written};

    fn matches(name: &str) {
        let set = DisplaySet::load("f16").unwrap();
        let scene = hmd_scene(name);
        let sensors = flight();
        let frame = HmdFrame {
            sensors: &sensors,
            head: scene.head,
            half_view: scene.half_view,
            boresight: scene.boresight,
            lock: scene.lock,
            size: 1.0,
        };
        let flags = Flags { fox2: scene.fox2, ..Flags::default() };
        let (picture, skipped) = draw_hmd(&set, "hmd", Master::AA, &flags, &frame).unwrap();
        assert!(skipped.is_empty(), "{name}: not drawn yet: {skipped:?}");
        assert!(written(&picture) == expected(name), "the helmet's {name} from hud.ron differs from legacy/snapshots/{name}.txt");
    }

    #[test]
    fn the_helmet_display_is_drawn_as_the_first_system_draws_it() {
        for name in ["hmd_plain", "hmd_fox2", "hmd_lock", "hmd_arrow"] {
            matches(name);
        }
    }
}
