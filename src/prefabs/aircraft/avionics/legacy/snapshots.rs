/*
    What the first HUD system draws, page by page, written down: the display system (see ../display) has to draw
    the same, so these are what it's compared against. Each page is drawn from the F-16's glass for one fixed
    flight, as text (every line's points, every text's place), and held to the file in snapshots/.

    The pictures change when the HUD does on purpose: run the tests with UPDATE_SNAPSHOTS=1 to write them again,
    and read what changed in git before keeping it.
*/

#![cfg(test)]

use std::fmt::Write;
use std::path::PathBuf;

use nalgebra::{UnitQuaternion, Vector2, Vector3};

use super::gunsight::{GunCue, Impact};
use super::hmd::{Boresight, Hmd, Lock};
use super::hud::{Align, Ccip, Hud, Page, RangeScale, SeekerMark, Symbology, WeaponSymbols};
use crate::prefabs::aircraft::sensors::sensors::Sensors;

// A climbing right turn at 250 kt over 5,000 ft, 800 ft over the ground
pub(in crate::prefabs::aircraft::avionics) fn flight() -> Sensors {
    let mut sensors = Sensors::default();
    sensors.attitude = UnitQuaternion::from_euler_angles(0.15, 0.4, -0.35);
    sensors.velocity = sensors.attitude * -Vector3::z() * 128.0 + Vector3::new(0.0, -2.0, 0.0);
    sensors.airspeed = 128.0;
    sensors.calibrated_airspeed = 126.0;
    sensors.mach = 0.38;
    sensors.altitude = 1550.0;
    sensors.pressure_altitude = 1524.0;
    sensors.heading = 47.0;
    sensors.pitch = 8.5;
    sensors.bank = 20.0;
    sensors.alpha = 4.0;
    sensors.load_factor = 1.4;
    sensors.radar_altitude = Some(244.0);
    sensors
}

fn weapons(page: Page) -> WeaponSymbols {
    WeaponSymbols {
        page,
        status: "AIM-9X".to_string(),
        seeker: Some(SeekerMark::Diamond(Vector3::new(0.1, 0.05, -1.0).normalize())),
        range: Some(RangeScale {
            range: 6000.0,
            min_range: 900.0,
            max_range: 14_000.0,
            no_escape: 5000.0,
            closure: 120.0,
            top: 20_000.0,
            in_range: true,
        }),
        ..Default::default()
    }
}

fn gun() -> GunCue {
    GunCue {
        rounds: 480,
        impacts: (1..=8).map(|step| Impact { place: Vector2::new(0.0, -0.01 * step as f32), range: 150.0 * step as f32 }).collect(),
    }
}

// The picture as text, numbers to a thousandth: a change in the third decimal is no change in what's seen
pub(in crate::prefabs::aircraft::avionics) fn written(picture: &Symbology) -> String {
    let mut out = String::new();
    for line in &picture.lines {
        let points: Vec<String> = line.points.iter().map(|p| format!("{:.3},{:.3}", p.x, p.y)).collect();
        writeln!(out, "line closed={} round={} weight={:.2} {}", line.closed, line.round, line.weight, points.join(" ")).unwrap();
    }
    for text in &picture.texts {
        let align = match text.align {
            Align::Left => "left",
            Align::Center => "center",
            Align::Right => "right",
        };
        writeln!(out, "text {:.3},{:.3} size={:.3} {align} tilt={:.3} {:?}", text.at.x, text.at.y, text.size, text.tilt, text.text).unwrap();
    }
    out
}

// What each page is drawn with: the weapons system's cue and the gun's
pub(in crate::prefabs::aircraft::avionics) fn scenario(name: &str) -> (Option<WeaponSymbols>, Option<GunCue>) {
    match name {
        "nav" | "nav_low" | "nav_blink_dark" | "nav_blink_lit" => (None, None),
        "aam" => (Some(weapons(Page::Radar)), None),
        "aam_gun" => {
            let mut cue = weapons(Page::Radar);
            cue.gun_selected = true;
            (Some(cue), Some(gun()))
        }
        "dogfight" => (Some(weapons(Page::Dogfight)), Some(gun())),
        "ccip" => {
            let mut cue = weapons(Page::Ccip);
            cue.ccip = Some(Ccip { direction: Vector3::new(0.05, -0.2, -1.0).normalize(), range: 3200.0, seconds: 18.0 });
            cue.seeker = None;
            cue.range = None;
            (Some(cue), None)
        }
        "strafe" => {
            let mut cue = weapons(Page::Strafe);
            cue.gun_selected = true;
            cue.ccip = Some(Ccip { direction: Vector3::new(0.0, -0.15, -1.0).normalize(), range: 1200.0, seconds: 2.0 });
            cue.seeker = None;
            cue.range = None;
            (Some(cue), Some(gun()))
        }
        _ => panic!("no scenario {name}"),
    }
}

// The HUD's own state in each: the warnings and the blink, which the flight's numbers don't give
pub(in crate::prefabs::aircraft::avionics) fn hud_of(name: &str) -> Hud {
    let mut hud = Hud::f16();
    match name {
        // Under the ALOW with the gear up, in the dark half of the flash: the radar altitude's gone
        "nav_low" => {
            hud.low_altitude = true;
            hud.clock = 0.3;
            hud.alow = 500.0;
            hud.max_g = 6.5;
        }
        // Blinking (something left the jet): the dark tenth of a second shows nothing, the lit one the page
        "nav_blink_dark" => hud.blink = 0.15,
        "nav_blink_lit" => hud.blink = 0.05,
        _ => {}
    }
    hud
}

// What the helmet display is drawn from in each of its snapshots
pub(in crate::prefabs::aircraft::avionics) struct HmdScene {
    pub head: UnitQuaternion<f32>,
    pub half_view: Vector2<f32>,
    pub boresight: Option<Boresight>,
    pub lock: Option<Lock>,
    pub fox2: bool,
}

pub(in crate::prefabs::aircraft::avionics) fn hmd_scene(name: &str) -> HmdScene {
    let head = UnitQuaternion::from_euler_angles(0.1, -0.5, 0.0);
    let half_view = Vector2::new(0.9, 0.5);
    let mut scene = HmdScene { head, half_view, boresight: None, lock: None, fox2: false };
    match name {
        "hmd_plain" => {}
        // A heat-seeker selected and unlocked: the cross, the seeker's circle and diamond
        "hmd_fox2" => {
            scene.fox2 = true;
            scene.boresight = Some(Boresight::Seeker);
        }
        // Locked, the target in view: its box
        "hmd_lock" => {
            scene.fox2 = true;
            scene.lock = Some(Lock { direction: head * Vector3::new(0.12, 0.05, -1.0), boxed: true });
        }
        // Locked, the target behind: the arrow; the seeker past its gimbal limit: crossed out
        "hmd_arrow" => {
            scene.fox2 = true;
            scene.boresight = Some(Boresight::PastGimbal);
            scene.lock = Some(Lock { direction: head * Vector3::new(1.0, 0.2, 0.8), boxed: true });
        }
        _ => panic!("no helmet scenario {name}"),
    }
    scene
}

fn hmd_picture(name: &str) -> Symbology {
    let scene = hmd_scene(name);
    Hmd::symbology(&flight(), scene.head, scene.half_view, scene.boresight, scene.lock, scene.fox2, 1.0)
}

fn picture(name: &str) -> Symbology {
    let (page, gun) = scenario(name);
    let hud = hud_of(name);
    let eye = Vector3::new(0.0, 0.99, -6.375);
    let area = hud.optics.visible(eye);
    hud.symbology(&flight(), &area, eye, page.as_ref(), gun.as_ref())
}

fn path_of(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/prefabs/aircraft/avionics/legacy/snapshots").join(format!("{name}.txt"))
}

// What the first HUD system drew for page `name`, as the snapshot file has it
pub(in crate::prefabs::aircraft::avionics) fn expected(name: &str) -> String {
    std::fs::read_to_string(path_of(name)).unwrap_or_else(|_| panic!("no snapshot {name}"))
}

fn held_to(name: &str, picture: Symbology) {
    let path = path_of(name);
    let now = written(&picture);
    assert!(name.ends_with("_dark") || (!picture.lines.is_empty() && !picture.texts.is_empty()), "{name} drew nothing");
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(&path, &now).unwrap();
        return;
    }
    let before = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("no snapshot {}: run the tests with UPDATE_SNAPSHOTS=1", path.display()));
    assert!(before == now, "{name} no longer draws what snapshots/{name}.txt has (UPDATE_SNAPSHOTS=1 to take the new one)");
}

#[test]
fn nav() {
    held_to("nav", picture("nav"));
}

#[test]
fn aam() {
    held_to("aam", picture("aam"));
}

#[test]
fn aam_with_the_gun() {
    held_to("aam_gun", picture("aam_gun"));
}

#[test]
fn dogfight() {
    held_to("dogfight", picture("dogfight"));
}

#[test]
fn ccip() {
    held_to("ccip", picture("ccip"));
}

#[test]
fn strafe() {
    held_to("strafe", picture("strafe"));
}

#[test]
fn nav_low_altitude() {
    held_to("nav_low", picture("nav_low"));
}

#[test]
fn nav_blinking_dark() {
    held_to("nav_blink_dark", picture("nav_blink_dark"));
}

#[test]
fn nav_blinking_lit() {
    held_to("nav_blink_lit", picture("nav_blink_lit"));
}

#[test]
fn helmet_plain() {
    held_to("hmd_plain", hmd_picture("hmd_plain"));
}

#[test]
fn helmet_fox2() {
    held_to("hmd_fox2", hmd_picture("hmd_fox2"));
}

#[test]
fn helmet_lock() {
    held_to("hmd_lock", hmd_picture("hmd_lock"));
}

#[test]
fn helmet_arrow() {
    held_to("hmd_arrow", hmd_picture("hmd_arrow"));
}
