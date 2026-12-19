/*
    The weapons system (the stores management and fire control): the weapon picked, the seeker and its lock,
    the trigger - the old play scene's, moved onto the aircraft.

    - The master mode first: NAV (no weapons), A-A (master_mode_aa, 1) or A-G (master_mode_ag, 2) - the same
      key again goes back to NAV. Each mode keeps what was set in it: going back to A-A or A-G picks the weapon
      that was picked there last (the first one on the hardpoints the first time, or once that kind's gone).
    - In A-A there are two pages: the radar one (BVR, the first time A-A is entered) and the dogfight one (DGFT).
      aa_bvr and aa_dogfight pick one, whatever weapon's picked, and A-A opens on it again next time.
      Dogfight is the gun and the short-range missile together: whichever is picked, the TMS and fire_weapon
      work the heat seeker (while there's one on board), and fire_gun the gun.
    - next_weapon: in A-A, the next kind of air-to-air weapon on the hardpoints, then the gun, round to the first.
      With no missiles left it's the gun. In A-G: the
      bombs, then the gun (strafing) - aimed with the HUD's CCIP pipper, no lock.
    - The gun selected, the TMS works the same with the radar's air combat modes instead of a seeker
      (`gun_radar`). With a lock the HUD marks in the funnel where to put it (see gunsight).
    - The TMS (target management switch, see tms.rs) - each way tapped, or held past tms::HOLD:
      - up, tap: locks the seeker on what's where it rests (the diamond). Held: the vertical lock, a mode that
        stays on after the switch is let go (the HUD shows its line): the first aircraft through the strip over
        the nose is locked, by itself.
      - down, tap: one step back - the vertical lock off, else the lock let go (and the seeker back to SPOT),
        else SCAN back to SPOT. Held: all of it at once.
      - right, tap: the lock onto the next aircraft the seeker could hold, nearest first (the nearest, unlocked).
      - left, tap: a heat seeker's SPOT / SCAN (see fire_control) - in SCAN it looks round the diamond by itself.
      A lock only goes with TMS down, losing it, or another weapon or mode.
    - The radar's lock (see radar::airborne), in NAV and on the A-A radar page (BVR): TMS up, tapped with the radar
      cursor over a contact, locks the radar on it - not a seeker's lock, nothing to launch at yet, but it stays
      through every mode change until TMS down (tapped with no seeker lock to let go first, or held) or the radar
      loses it. The weapons system only says so (`radar_command`); the radar does it.
    - The radar's lock handed off: with a radar missile picked (an AIM-120), what the radar's locked on is its
      seeker's lock too - the HUD's lock box, the range scale, the launch - while it's inside the missile's
      gimbal limit and lock range. The radar picks it: locked on another, the seeker follows; unlocked (TMS down
      goes to the radar, not the seeker, then), it's let go. Without a radar lock the seeker locks by itself,
      like a heat seeker's.
    - The HSD worked (the screen the DMS picked shows it, see mfd): TMS up and down are its - up marks the track
      under its cursor, down lets the mark go (`mark_command`). A mark is only "there's one there": nothing locks
      or launches at it. Left and right still work the seeker.
    - fire_weapon: held for the weapon's `hold_to_launch`, the next one goes - from the other side than the
      last, outboard first - at whatever the seeker's locked on (or what's in the diamond, or nothing).

    `cue` is what the HUD shows of it (see hud::WeaponSymbols).
*/

use std::sync::Arc;

use nalgebra::Vector3;

use crate::prefabs::aircraft::avionics::fire_control::{self, Contact, FireControl, OwnShip, MIN_RANGE};
use crate::prefabs::aircraft::avionics::tms::{Tms, TmsDirection, TmsEvent, TmsInput};
use crate::prefabs::loadout::Loadout;
use crate::prefabs::projectile::spec::{ActiveRadar, Guidance, Seeker};
use crate::prefabs::stores::{StoreCategory, StoreSpec};

pub const GUN: &str = "GUN"; // the gun's entry among the A-A weapons
// The radar's air combat modes the gun locks with: how far out (m), and how far off the nose it can follow (deg)
const GUN_LOCK_RANGE: f32 = 3_000.0;
const GUN_LOCK_GIMBAL: f32 = 60.0;
// The gun's range scale: shortest and longest range it's worth shooting at (m)
pub const GUN_MIN_RANGE: f32 = 150.0;
pub const GUN_MAX_RANGE: f32 = 1_200.0;

// The radar in its air combat modes, as a seeker the fire control can lock with
fn gun_radar() -> Guidance {
    Guidance {
        seeker: Seeker::ActiveRadar(ActiveRadar { lock_range: GUN_LOCK_RANGE }),
        gimbal_limit_deg: GUN_LOCK_GIMBAL,
        navigation_constant: 0.0,
        guidance_delay: 0.0,
        turnaround_time: 0.0,
        turnaround_rate_deg: 0.0,
    }
}
const SHOOT_FLASH_RATE: f32 = 4.0; // the lock box flashes this many times a second while in range

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MasterMode {
    #[default]
    Nav,
    AirToAir,
    AirToGround,
}

// The keys this frame
#[derive(Clone, Copy, Debug, Default)]
pub struct WeaponInput {
    pub air_to_air: bool,
    pub air_to_ground: bool,
    pub next_weapon: bool,
    pub tms: TmsInput,
    pub fire_held: bool,
    pub bvr: bool,      // in A-A: the radar page
    pub dogfight: bool, // in A-A: the dogfight page
    pub radar_designated: bool, // the radar's cursor is over a contact it could lock
    pub radar_locked: bool,     // the radar's locked on something
    pub hsd_worked: bool,       // the HSD's the screen worked: TMS up and down mark (see mfd)
}

// What the TMS asked of the HSD this frame
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkCommand {
    Mark,   // the track under its cursor
    Unmark,
}

// What the TMS asked of the radar this frame
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadarCommand {
    Lock,   // the contact under the cursor
    Unlock,
}

// A weapon to let go of: from which hardpoint, at what
pub struct Launch {
    pub hardpoint: String,
    pub store: Arc<StoreSpec>,
    pub target: Option<String>,
}

// What the seeker shows on the HUD
#[derive(Clone, Debug)]
pub enum SeekerCue {
    Diamond { direction: Vector3<f32> }, // where it rests, unlocked: a world direction
    Locked { target: String, flash_off: bool },
}

// The range scale with a lock (m)
#[derive(Clone, Copy, Debug)]
pub struct RangeCue {
    pub range: f32,
    pub min_range: f32,
    pub max_range: f32,
    pub no_escape: f32, // inside this even a target turning away can't outrun it (the gun's: its longest range)
    pub closure: f32,   // m/s the target's closing at, + closing
    pub scale_top: f32,
    pub in_range: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WeaponCue {
    pub status: String,
    pub seeker: Option<SeekerCue>,
    pub range: Option<RangeCue>,
}

pub struct Weapons {
    pub mode: MasterMode,
    pub fire_control: FireControl,
    pub selected: Option<String>, // a store id, in A-A; None: nothing to fire
    aa_dogfight: bool, // the A-A page picked: dogfight, or else the radar one (BVR) - kept out of A-A too
    // The weapon picked in A-A and in A-G when they were left - picked again on coming back
    last_aa: Option<String>,
    last_ag: Option<String>,
    launch_hold: f32,
    launch_hold_weapon: Option<String>,
    launch_spent: bool,
    tms: Tms,
    vertical_scan: bool,
    handed_off: bool, // the seeker's lock is the radar's, handed to a radar missile - not the pilot's own
    last_fired_side: f32,
    clock: f32,
    seeker: Option<Guidance>, // the selected weapon's seeker, as of the last update
    pub cue: WeaponCue,
    pub radar_command: Option<RadarCommand>, // this frame's, for the radar
    pub mark_command: Option<MarkCommand>,   // this frame's, for the HSD
}

impl Weapons {
    pub fn new() -> Weapons {
        Weapons {
            mode: MasterMode::Nav,
            fire_control: FireControl::new(),
            selected: None,
            aa_dogfight: false,
            last_aa: None,
            last_ag: None,
            launch_hold: 0.0,
            launch_hold_weapon: None,
            launch_spent: false,
            tms: Tms::new(),
            vertical_scan: false,
            handed_off: false,
            last_fired_side: 0.0,
            clock: 0.0,
            seeker: None,
            cue: WeaponCue { status: "WPN OFF".to_string(), ..Default::default() },
            radar_command: None,
            mark_command: None,
        }
    }

    pub fn vertical_scan(&self) -> bool {
        self.vertical_scan
    }

    // Everything the TMS set goes: the lock, the vertical lock, SCAN
    fn reset_lock(&mut self) {
        self.fire_control.drop_locks();
        self.fire_control.scan = false;
        self.vertical_scan = false;
        self.handed_off = false;
    }

    // The gun's the weapon picked (in A-A)
    pub fn gun_selected(&self) -> bool {
        self.mode == MasterMode::AirToAir && self.selected.as_deref() == Some(GUN)
    }

    // The A-A page: dogfight, or else radar (BVR)
    pub fn dogfight(&self) -> bool {
        self.mode == MasterMode::AirToAir && self.aa_dogfight
    }

    // The selected weapon's seeker (a guided missile's), None without one - the helmet display cues it
    pub fn seeker(&self) -> Option<&Guidance> {
        self.seeker.as_ref()
    }

    /*
        One frame. `own`: the jet (its rotation's +Z its nose - see fire_control::OwnShip), `contacts`: every
        other aircraft, `loadout`: what's hung on it, `alive`: it can fight (a player flying it). What to launch,
        if the trigger let one go.
    */
    pub fn update(
        &mut self,
        input: WeaponInput,
        radar_lock: Option<&str>, // what the radar's locked on, by name - handed to a radar missile's seeker
        own: &OwnShip,
        contacts: &[Contact],
        loadout: &Loadout,
        has_gun: bool,
        alive: bool,
        dt: f32,
    ) -> Option<Launch> {
        self.clock += dt;

        // The master mode: the same key again is back to NAV. The mode left keeps its weapon, the one entered
        // gets its own back; the lock goes
        // Picking an A-A page (BVR, dogfight) from any mode goes to A-A on it at once
        let page_key = input.bvr || input.dogfight;
        let enter_aa = page_key && self.mode != MasterMode::AirToAir;
        if alive && (input.air_to_air || input.air_to_ground || enter_aa) {
            let wanted = if input.air_to_air || enter_aa { MasterMode::AirToAir } else { MasterMode::AirToGround };
            match self.mode {
                MasterMode::AirToAir => self.last_aa = self.selected.take(),
                MasterMode::AirToGround => self.last_ag = self.selected.take(),
                MasterMode::Nav => {}
            }
            self.mode = if self.mode == wanted && !enter_aa { MasterMode::Nav } else { wanted };
            self.selected = match self.mode {
                MasterMode::AirToAir => self.last_aa.clone(),
                MasterMode::AirToGround => self.last_ag.clone(),
                MasterMode::Nav => None,
            };
            self.reset_lock();
        }
        let kinds = match self.mode {
            MasterMode::AirToAir => loadout.kinds(|store| store.category.is_weapon() && store.has_tag("air-to-air")),
            MasterMode::AirToGround => loadout.kinds(|store| store.category == StoreCategory::Bomb),
            MasterMode::Nav => Vec::new(),
        };

        // What can be picked: the missiles, then the gun
        let mut entries: Vec<String> = kinds.iter().map(|(kind, _)| kind.id.clone()).collect();
        if has_gun && self.mode != MasterMode::Nav {
            entries.push(GUN.to_string());
        }
        // The last one of a kind fired (or just entering A-A): the first one left; the key: the next one, round
        if self.selected.as_ref().is_none_or(|selected| !entries.contains(selected)) {
            self.selected = entries.first().cloned();
            self.reset_lock();
        }
        if alive && input.next_weapon && !entries.is_empty() {
            let current = self.selected.as_ref().and_then(|selected| entries.iter().position(|entry| entry == selected));
            let next = current.map_or(0, |index| (index + 1) % entries.len());
            self.selected = entries.get(next).cloned();
            self.reset_lock();
        }
        // The A-A page, kept until the other one's picked (leaving A-A too)
        if alive && self.mode == MasterMode::AirToAir {
            if input.bvr {
                self.aa_dogfight = false;
            }
            if input.dogfight {
                self.aa_dogfight = true;
            }
        }
        // The gun in A-A: the radar locks for it. In A-G (strafing) there's only the pipper
        let gun = self.gun_selected();
        let strafing = self.mode == MasterMode::AirToGround && self.selected.as_deref() == Some(GUN);
        let picked = self.selected.as_ref().and_then(|selected| kinds.iter().find(|(kind, _)| kind.id == *selected));
        // In dogfight the heat seeker's up beside the gun, whichever of the two is picked
        let heat_seeking = |(store, _): &&(Arc<StoreSpec>, _)| {
            store.weapon.as_ref().and_then(|weapon| weapon.guidance.as_ref()).is_some_and(Guidance::is_infrared)
        };
        let selected = if self.dogfight() {
            picked.filter(heat_seeking).or_else(|| kinds.iter().find(heat_seeking)).or(picked)
        } else {
            picked
        }
        .cloned();
        // The gun with nothing beside it: the radar locks for it
        let gun_only = gun && selected.is_none();

        self.cue = WeaponCue::default();
        self.seeker = None;
        self.radar_command = None;
        self.mark_command = None;
        if !alive {
            self.reset_lock();
            self.tms.reset();
            return None;
        }

        // What the selected weapon's seeker looks with - a guided missile's, or for the gun the radar's
        let missile_seeker = selected
            .as_ref()
            .and_then(|(store, _)| store.weapon.as_ref().filter(|_| store.category == StoreCategory::Missile))
            .and_then(|weapon| weapon.guidance.clone());
        self.seeker = missile_seeker.clone();
        let seeker = if gun_only { Some(gun_radar()) } else { missile_seeker };

        // SCAN's a heat seeker's
        let heat_seeker = !gun_only && seeker.as_ref().is_some_and(Guidance::is_infrared);
        if !heat_seeker {
            self.fire_control.scan = false;
        }
        // Where the radar takes the TMS: NAV and the A-A radar page
        let radar_page = self.mode == MasterMode::Nav || (self.mode == MasterMode::AirToAir && !self.aa_dogfight);
        for event in self.tms.update(input.tms, dt) {
            // A lock handed off by the radar isn't the seeker's own to let go: TMS down unlocks the radar
            let seeker_busy = (self.fire_control.seeker_target.is_some() && !self.handed_off) || self.vertical_scan;
            match event {
                TmsEvent::Tap(TmsDirection::Up) | TmsEvent::Hold(TmsDirection::Up) if input.hsd_worked => {
                    self.mark_command = Some(MarkCommand::Mark);
                    continue;
                }
                TmsEvent::Tap(TmsDirection::Down) | TmsEvent::Hold(TmsDirection::Down) if input.hsd_worked => {
                    self.mark_command = Some(MarkCommand::Unmark);
                    continue;
                }
                TmsEvent::Tap(TmsDirection::Up) if radar_page && input.radar_designated => {
                    self.radar_command = Some(RadarCommand::Lock);
                    continue;
                }
                TmsEvent::Tap(TmsDirection::Down) if input.radar_locked && !seeker_busy => {
                    self.radar_command = Some(RadarCommand::Unlock);
                    continue;
                }
                TmsEvent::Hold(TmsDirection::Down) if input.radar_locked => self.radar_command = Some(RadarCommand::Unlock),
                _ => {}
            }
            let Some(seeker) = &seeker else { continue };
            match event {
                // A lock already held stays
                TmsEvent::Tap(TmsDirection::Up) => {
                    if self.fire_control.seeker_target.is_none() && self.fire_control.lock(own, contacts, seeker) {
                        self.vertical_scan = false;
                    }
                }
                TmsEvent::Hold(TmsDirection::Up) => {
                    self.fire_control.drop_locks();
                    self.fire_control.scan = false;
                    self.vertical_scan = true;
                }
                TmsEvent::Tap(TmsDirection::Down) => {
                    if self.vertical_scan {
                        self.vertical_scan = false;
                    } else {
                        // With a lock, SCAN would only take it again: back to SPOT too
                        self.fire_control.drop_locks();
                        self.fire_control.scan = false;
                    }
                }
                TmsEvent::Hold(TmsDirection::Down) => self.reset_lock(),
                TmsEvent::Tap(TmsDirection::Right) => {
                    if self.fire_control.next_target(own, contacts, seeker) {
                        self.vertical_scan = false;
                    }
                }
                TmsEvent::Tap(TmsDirection::Left) if heat_seeker => {
                    self.fire_control.scan = !self.fire_control.scan;
                    if self.fire_control.scan {
                        self.vertical_scan = false;
                    }
                }
                TmsEvent::Tap(TmsDirection::Left) | TmsEvent::Hold(TmsDirection::Left | TmsDirection::Right) => {}
            }
        }
        match &seeker {
            Some(seeker) if self.vertical_scan => {
                if let Some(name) = fire_control::in_vertical_scan(own, contacts, seeker) {
                    self.fire_control.seeker_target = Some(name);
                    self.vertical_scan = false;
                }
            }
            _ => self.vertical_scan = false,
        }
        // The hand-off: a radar missile's seeker takes the radar's lock - every frame, so it follows the radar
        // onto another target, and fire_control.update lets it go (till the next frame) while it's past the
        // missile's gimbal limit or lock range. The radar's let go: so is the lock it handed off
        let radar_missile = !gun_only && seeker.as_ref().is_some_and(Guidance::is_radar);
        match radar_lock.filter(|_| radar_missile) {
            Some(target) => {
                self.fire_control.seeker_target = Some(target.to_owned());
                self.fire_control.scan = false;
                self.vertical_scan = false;
                self.handed_off = true;
            }
            None if self.handed_off => {
                self.fire_control.drop_locks();
                self.handed_off = false;
            }
            None => {}
        }
        self.fire_control.update(own, contacts, seeker.as_ref(), dt);

        let locked = self.fire_control.locked(contacts, own).map(str::to_owned);
        let locked_contact = locked.as_ref().and_then(|name| contacts.iter().find(|contact| contact.name == *name));
        let lock_range = seeker.as_ref().map_or(0.0, Guidance::lock_range);
        let range_to = |contact: &Contact| (contact.position - own.position).magnitude();
        let shoot = locked_contact.is_some_and(|contact| match gun_only {
            true => (GUN_MIN_RANGE..=GUN_MAX_RANGE).contains(&range_to(contact)),
            false => fire_control::in_range(own, contact, lock_range),
        });
        self.cue.range = locked_contact.map(|contact| RangeCue {
            range: range_to(contact),
            min_range: if gun_only { GUN_MIN_RANGE } else { MIN_RANGE },
            max_range: if gun_only { GUN_MAX_RANGE } else { fire_control::max_range(own, contact, lock_range) },
            no_escape: if gun_only { GUN_MAX_RANGE } else { fire_control::no_escape_range(own, contact, lock_range) },
            closure: fire_control::closure(own, contact),
            scale_top: lock_range,
            in_range: shoot,
        });

        // The trigger: held for `hold_to_launch`, one launch a press; let go early, nothing
        let selected_id = selected.as_ref().map(|(store, _)| store.id.clone());
        if !input.fire_held || self.launch_hold_weapon != selected_id {
            self.launch_hold = 0.0;
            self.launch_spent = false;
            self.launch_hold_weapon = if input.fire_held { selected_id.clone() } else { None };
        } else if !self.launch_spent {
            self.launch_hold += dt;
        }
        let hold_for = selected
            .as_ref()
            .and_then(|(store, _)| store.weapon.as_ref())
            .map_or(0.0, |weapon| weapon.hold_to_launch);
        let mut launch = None;
        if input.fire_held && !self.launch_spent && self.launch_hold >= hold_for {
            self.launch_spent = true;
            match &selected {
                Some((store, _)) if store.category == StoreCategory::Missile => {
                    launch = self.next_hardpoint(loadout, &store.id).map(|(hardpoint, side)| {
                        self.last_fired_side = side;
                        // Its lock - or, without one, whatever its seeker sees in the diamond coming off the rail
                        let target = locked.clone().or_else(|| {
                            seeker.as_ref().and_then(|seeker| {
                                fire_control::in_seeker_view(own, contacts, seeker, self.fire_control.rest_direction(own, seeker))
                            })
                        });
                        Launch { hardpoint, store: store.clone(), target }
                    });
                }
                Some((store, _)) if store.category == StoreCategory::Bomb => {
                    launch = self.next_hardpoint(loadout, &store.id).map(|(hardpoint, side)| {
                        self.last_fired_side = side;
                        Launch { hardpoint, store: store.clone(), target: None }
                    });
                }
                Some(_) => {}
                None => {}
            }
        }

        self.cue.status = match &selected {
            Some((store, count)) if self.mode == MasterMode::AirToGround => format!("{} x{count}", store.label),
            // The HUD shows the page's name, and the gun's rounds, on their own
            None if strafing => String::new(),
            Some((store, count)) => {
                let state = match () {
                    _ if locked.is_some() => "LOCK",
                    _ if self.fire_control.scan => "SCAN",
                    _ => "",
                };
                format!("{} x{count}  {state}", store.label).trim_end().to_string()
            }
            None if gun_only => String::new(),
            None => match self.mode {
                MasterMode::AirToAir => "NO WPN".to_string(),
                MasterMode::AirToGround | MasterMode::Nav => String::new(),
            },
        };
        if let Some(seeker) = &seeker {
            self.cue.seeker = match &self.fire_control.seeker_target {
                // The gun's lock box doesn't flash
                Some(target) => Some(SeekerCue::Locked {
                    target: target.clone(),
                    flash_off: !gun_only && shoot && (self.clock * SHOOT_FLASH_RATE).fract() > 0.5,
                }),
                // Where it rests: the nose, or where the helmet cues it - a missile's seeker only
                None if gun_only => None,
                // In SCAN: where it's sweeping
                None if self.fire_control.scan => Some(SeekerCue::Diamond { direction: self.fire_control.seeker_direction }),
                None => Some(SeekerCue::Diamond { direction: self.fire_control.rest_direction(own, seeker) }),
            };
        }
        launch
    }

    // The next hardpoint carrying `store`: the other side from the last one fired, outboard first
    pub fn next_hardpoint(&self, loadout: &Loadout, store: &str) -> Option<(String, f32)> {
        let ready: Vec<(String, Vector3<f32>)> = loadout
            .mounted()
            .filter(|(_, mounted)| mounted.id == store)
            .map(|(hardpoint, _)| (hardpoint.name.clone(), hardpoint.position))
            .collect();
        let outboard = |a: &&(String, Vector3<f32>), b: &&(String, Vector3<f32>)| a.1.x.abs().total_cmp(&b.1.x.abs());
        ready
            .iter()
            .filter(|(_, position)| position.x.signum() != self.last_fired_side)
            .max_by(outboard)
            .or_else(|| ready.iter().max_by(outboard))
            .map(|(name, position)| (name.clone(), position.x.signum()))
    }
}
