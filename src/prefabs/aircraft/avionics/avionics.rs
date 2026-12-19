/*
    Avionics: the electronics between the sensors and the pilot. For now the head-up display (see hud.rs), the
    helmet-mounted display (hmd.rs)
    and the glareshield lights: the AOA indexer (aoa_indexer.rs) and AR/NWS (ar_nws.rs), and the weapons system: the weapon
    picked, the seeker, the trigger (weapons.rs); later the MFDs, the radar...
*/

use crate::prefabs::aircraft::avionics::aoa_indexer::AoaIndexer;
use crate::prefabs::aircraft::avionics::ar_nws::ArNws;
use crate::prefabs::aircraft::airframe::landing_gear::landing_gear::GearState;
use crate::prefabs::aircraft::avionics::gear_handle::GearHandle;
use crate::prefabs::aircraft::avionics::display::{glass, DisplaySet, MountSpec};
use crate::prefabs::aircraft::avionics::hmd::Hmd;
use crate::prefabs::aircraft::avionics::hud::Hud;
use crate::prefabs::aircraft::avionics::weapons::Weapons;
use crate::prefabs::aircraft::avionics::mfd::Mfds;
use crate::prefabs::aircraft::flight_controls::controls::gear::GearLever;
use pankarta_software::prelude::Model;
use crate::prefabs::aircraft::sensors::sensors::Sensors;

pub struct Avionics {
    pub hud: Hud,
    pub hmd: Hmd,
    // The new display system's definition (display/), loaded from the plane's hud.ron; not drawn yet - the
    // legacy `hud` and `hmd` still are
    pub displays: Option<DisplaySet>,
    // Whether the HUD is drawn from `displays` (hud.ron) and not by hud.rs: switched in the multitool (F9, HUD)
    pub use_displays: bool,
    pub aoa_indexer: AoaIndexer,
    pub ar_nws: ArNws,
    pub gear_handle: GearHandle,
    pub weapons: Weapons,
    // The multifunction displays (mfd/), from the plane's mfd.ron - none: it has no screens
    pub mfds: Option<Mfds>,
    pub rwr: Option<crate::prefabs::radar::rwr::Rwr>, // the radar warning receiver, from the plane's rwr.ron
}

impl Avionics {
    pub fn new(hud: Hud, hmd: Hmd) -> Avionics {
        Avionics {
            hud,
            hmd,
            displays: None,
            use_displays: false,
            aoa_indexer: AoaIndexer::default(),
            ar_nws: ArNws::default(),
            gear_handle: GearHandle::new(GearLever::Down),
            weapons: Weapons::new(),
            mfds: None,
            rwr: None,
        }
    }

    /*
        With the displays the plane's `hud.ron` defines. One that doesn't load or check leaves the plane without
        them, and says why. The HUD's glass is the mesh on the node its display names, in `model` (inside the assets
        folder) at `scale`; without one (or a model that doesn't have it) the glass stays as the preset measured it.
        Its screens too, from its `mfd.ron` (see mfd/), their glass found in the same model; and its radar warning
        receiver's threat table, its `rwr.ron` (see radar::rwr).
    */
    pub fn with_displays(mut self, plane: &str, model: &str, scale: f32) -> Avionics {
        self.displays = DisplaySet::load(plane).map_err(|error| eprintln!("{error}")).ok();
        self.mfds = Mfds::load(plane, model);
        self.rwr = crate::prefabs::radar::rwr::Rwr::load(plane);
        let node = self.displays.as_ref().and_then(|set| match &set.displays.get("hud")?.mount {
            MountSpec::Glass { node, .. } => node.clone(),
            _ => None,
        });
        if let Some(node) = node {
            let path = pankarta_software::asset_manager::asset_path(model);
            match glass::load_glass(&path, &node, scale) {
                Ok(pane) => self.hud.optics.glass = pane.outline,
                Err(error) => eprintln!("HUD glass from the model: {error}; keeping the preset's"),
            }
        }
        self
    }

    // The plane's hud.ron read again, for editing it while the game runs: what's wrong with it, or nothing
    pub fn reload_displays(&mut self, plane: &str) -> Result<(), String> {
        self.displays = Some(DisplaySet::load(plane)?);
        Ok(())
    }

    // Every physics step, after the sensors read; `gear`: the gear handle and where the gear is, `nws`: the
    // nose wheel steering engaged; `dt`: the step's seconds
    pub fn update(&mut self, sensors: &Sensors, gear: (GearLever, GearState), nws: bool, dt: f32) {
        let gear_down = gear.0 == GearLever::Down;
        self.hud.update(sensors, gear_down, dt);
        self.aoa_indexer.update(sensors, gear_down);
        self.ar_nws.update(nws);
        self.gear_handle.update(gear.0, gear.1, dt);
    }

    // The cockpit's lights and handles onto the model. The lights only on the player's jet (`lit`): seen
    // from outside nobody sees them, and each jet with lights of its own is drawn apart from the others
    pub fn place(&self, model: &mut Model, lit: bool) {
        if lit {
            self.aoa_indexer.place(model);
            self.ar_nws.place(model);
        }
        self.gear_handle.place(model, lit);
    }
}
