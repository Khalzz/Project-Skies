/*
    The multifunction displays: screens in the cockpit, each showing one of its pages - the radar's B-scope, and
    whatever comes later. Three layers, each swappable without the others:

    - pages.rs (and fcr.rs, hsd.rs: one file a page, plan.rs what the radar pages share): WHAT a page shows, drawn into a `Canvas` (canvas.rs) in its own units,
      from what the jet's systems give it (`PageInputs`). A page knows nothing about screens.
    - spec.rs: WHICH screens a plane has, where they are in its model, and which pages each steps through - the
      plane's `assets/planes/<plane>/mfd.ron`. Every plane its own; one without the file has no screens.
    - present.rs: HOW a page reaches a screen - rendered into a display slot's image, which the screen's glass shows
      as its texture.

    Only the player's jet draws its screens (nobody sees an AI's); one that stops being the player's has its glass
    put back as the model draws it.

    The DMS (display management switch, four ways on the stick) works them:
    - down: the next screen is the one the pilot's working (its edge framed green), round the screens in turn;
    - up: none of them (the HUD's);
    - left, right: the screen worked steps to its previous or next page.
    A screen's own page button still steps it, worked or not. The HSD worked has its own cursor (the radar's cursor
    keys move it instead of the radar's) and takes the TMS: up marks the track under it (see hsd.rs), down lets it go.
*/

pub mod canvas;
pub mod fcr;
pub mod hsd;
pub mod plan;
pub mod pages;
pub mod present;
pub mod rwr;
pub mod spec;
pub mod wpns;

use nalgebra::{Matrix3, Vector3};
use pankarta_software::prelude::*;

use super::display::glass;

use canvas::Canvas;
use pages::{Page, PageInputs, GREEN, THICK};
use crate::prefabs::radar::airborne::Picture;

/// The HSD's cursor: how fast it moves with its keys pushed all the way (page units a second).
const HSD_CURSOR_SPEED: f32 = 0.9;
/// The frame round the screen worked: how far out from the middle (page units).
const WORKED_FRAME: f32 = 0.985;
/// How square to the pilot a face of a screen's glass has to be to be its front (its normal's share along +z).
const FACING_THE_PILOT: f32 = 0.7;
/// What the DMS's four ways are, in the input settings.
const DMS: [&str; 4] = ["dms_up", "dms_down", "dms_left", "dms_right"];
use spec::{MfdSpec, ScreenSpec};

/// A screen of the jet's.
struct Screen {
    spec: ScreenSpec,
    pages: Vec<Box<dyn Page>>,
    /// The page showing, in `pages`.
    page: usize,
    /// Its glass in the model (see Model::set_part_material): an object, or one part of it.
    part: String,
    /// From the glass's texture coordinates to the page's (see `uv_map`).
    uv_map: UvMap,
}

/// Where a spot of a screen's glass is on its page, from the glass's texture coordinates (u, v): x across the page
/// = `[0]`·(u, v, 1), y down it = `[1]`·(u, v, 1), 0..1 each. A screen modelled with its texture in a corner of an
/// atlas, or turned, still shows its page upright and filling it.
pub type UvMap = [[f32; 3]; 2];

/// The texture coordinates as they are: the glass's whole texture is the page.
pub const STRAIGHT: UvMap = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

/// The `UvMap` of a glass with these `vertices` (where the model places each, and its texture coordinates): the
/// page's left edge on the glass's left as the pilot sees it (the jet's -x), its top up (toward the jet's +y). The
/// best fit, for a glass that isn't quite a flat rectangle. None: not a flat pane, or its texture coordinates don't
/// spread over it.
pub fn uv_map(vertices: &[(Vector3<f32>, [f32; 2])]) -> Option<UvMap> {
    let positions: Vec<Vector3<f32>> = vertices.iter().map(|(position, _)| *position).collect();
    let pane = glass::pane_of(&positions)?;
    let [bottom_left, bottom_right, top_left] = pane.frame;
    let (across, up) = (bottom_right - bottom_left, top_left - bottom_left);
    // Least squares: (u, v, 1) to the page's x and y, through the normal equations
    let mut normal = Matrix3::zeros();
    let (mut to_x, mut to_y) = (Vector3::zeros(), Vector3::zeros());
    for (position, [u, v]) in vertices {
        let offset = position - bottom_left;
        let x = offset.dot(&across) / across.norm_squared();
        let y = 1.0 - offset.dot(&up) / up.norm_squared();
        let row = Vector3::new(*u, *v, 1.0);
        normal += row * row.transpose();
        to_x += row * x;
        to_y += row * y;
    }
    let inverse = normal.try_inverse()?;
    let (x, y) = (inverse * to_x, inverse * to_y);
    Some([[x.x, x.y, x.z], [y.x, y.y, y.z]])
}

/// Of a screen's glass, the face toward the pilot (its normal along the jet's +z, back from the nose): a screen
/// modelled as a box (a panel with sides and a back) shows its page on its front, not stretched over all of it.
/// A flat pane, or a mesh without normals, as it is.
fn facing_the_pilot(glass: &crate::ext::mesh_data::Part) -> Vec<(Vector3<f32>, [f32; 2])> {
    if glass.normals.len() != glass.vertices.len() {
        return glass.vertices.clone();
    }
    let front: Vec<(Vector3<f32>, [f32; 2])> = glass
        .vertices
        .iter()
        .zip(&glass.normals)
        .filter(|(_, normal)| normal.z > FACING_THE_PILOT)
        .map(|(vertex, _)| *vertex)
        .collect();
    if front.len() >= 3 { front } else { glass.vertices.clone() }
}

/// The jet's screens.
pub struct Mfds {
    screens: Vec<Screen>,
    /// Whether its screens' glass shows the display slots now (it's the player's jet).
    showing: bool,
    /// The screen the pilot's working (the DMS's), in `screens` - none: the HUD.
    worked: Option<usize>,
    /// The HSD's cursor (page units).
    hsd_cursor: (f32, f32),
    /// The HSD's mark: the track it's on, by id.
    mark: Option<String>,
}

impl Mfds {
    /// From `spec`, the glass looked up in the model file `model` (a path in the assets folder). A screen whose
    /// glass isn't in the model is left out, and says why.
    pub fn new(spec: MfdSpec, model: &str) -> Mfds {
        let path = pankarta_software::asset_manager::asset_path(model);
        let screens = spec
            .screens
            .into_iter()
            .filter_map(|screen| {
                let (part, uv_map) = match &screen.material {
                    Some(material) => {
                        let glass = crate::ext::mesh_data::part_with_material(&path, &screen.node, material)
                            .map_err(|error| eprintln!("MFD \"{}\": {error}", screen.name))
                            .ok()?;
                        let map = uv_map(&facing_the_pilot(&glass)).unwrap_or_else(|| {
                            eprintln!("MFD \"{}\": its glass isn't a flat pane with texture coordinates - shown as its texture lies", screen.name);
                            STRAIGHT
                        });
                        (glass.key, map)
                    }
                    None => (screen.node.clone(), STRAIGHT),
                };
                // The spec was checked: every page kind exists
                let pages = screen.pages.iter().filter_map(|kind| pages::page(kind)).collect();
                Some(Screen { spec: screen, pages, page: 0, part, uv_map })
            })
            .collect();
        Mfds { screens, showing: false, worked: None, hsd_cursor: (0.0, 0.3), mark: None }
    }

    /// The plane's `mfd.ron`, its glass in `model` - none when it has no screens, or the file is wrong (said).
    pub fn load(plane: &str, model: &str) -> Option<Mfds> {
        match MfdSpec::load(plane) {
            Ok(spec) => spec.map(|spec| Mfds::new(spec, model)),
            Err(error) => {
                eprintln!("{error}");
                None
            }
        }
    }

    /// The pilot's buttons: each screen's page action steps it to its next page; the DMS (see the module doc).
    pub fn read_input(&mut self, input: &pankarta_software::input::input::Input) {
        for screen in &mut self.screens {
            if screen.spec.page_action.as_deref().is_some_and(|action| input.is_action_just_pressed(action)) {
                screen.page = (screen.page + 1) % screen.pages.len().max(1);
            }
        }
        let [up, down, left, right] = DMS.map(|action| input.is_action_just_pressed(action));
        self.dms(up, down, left, right);
    }

    /// The DMS pushed: up, down, left, right (see the module doc).
    fn dms(&mut self, up: bool, down: bool, left: bool, right: bool) {
        if self.screens.is_empty() {
            return;
        }
        if up {
            self.worked = None;
        }
        if down {
            // The next screen the DMS can work, round from the one worked (none: from the first)
            let count = self.screens.len();
            let start = self.worked.map_or(0, |worked| worked + 1);
            self.worked = (0..count).map(|step| (start + step) % count).find(|&index| self.screens[index].spec.selectable);
        }
        let Some(screen) = self.worked.and_then(|worked| self.screens.get_mut(worked)) else { return };
        let count = screen.pages.len().max(1);
        if left {
            screen.page = (screen.page + count - 1) % count;
        }
        if right {
            screen.page = (screen.page + 1) % count;
        }
    }

    /// The screen worked shows the HSD: its cursor and the TMS are the HSD's.
    pub fn hsd_worked(&self) -> bool {
        self.worked
            .and_then(|worked| self.screens.get(worked))
            .is_some_and(|screen| screen.pages.get(screen.page).is_some_and(|page| page.label() == "HSD"))
    }

    /// The HSD's cursor pushed by `push` (right, up; -1..1) for `delta_time` (s), inside the picture.
    pub fn move_cursor(&mut self, push: (f32, f32), delta_time: f32) {
        let step = HSD_CURSOR_SPEED * delta_time;
        let limit = pages::EDGE;
        self.hsd_cursor.0 = (self.hsd_cursor.0 + push.0.clamp(-1.0, 1.0) * step).clamp(-limit, limit);
        self.hsd_cursor.1 = (self.hsd_cursor.1 + push.1.clamp(-1.0, 1.0) * step).clamp(-limit, limit);
    }

    /// The HSD's mark on the track nearest its cursor (the radar's contacts and the datalink's), if one's within
    /// reach - else it stays as it was.
    pub fn mark(&mut self, picture: &Picture) {
        let near = |bearing: f32, range: f32| {
            let (x, y) = hsd::VIEW.at(picture, bearing, range);
            (x - self.hsd_cursor.0).hypot(y - self.hsd_cursor.1)
        };
        let nearest = picture
            .contacts
            .iter()
            .map(|contact| (contact.id.as_str(), near(contact.bearing, contact.range)))
            .chain(picture.link.iter().map(|known| (known.id.as_str(), near(known.bearing, known.range))))
            .filter(|(_, distance)| *distance <= hsd::MARK_REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((id, _)) = nearest {
            self.mark = Some(id.to_owned());
        }
    }

    /// The track the HSD's mark is on, by id.
    pub fn marked(&self) -> Option<&str> {
        self.mark.as_deref()
    }

    pub fn unmark(&mut self) {
        self.mark = None;
    }

    /// Every frame: on the player's jet (`player`), each screen's page drawn into its display slot and its glass
    /// showing it; otherwise, if it was, its glass back as the model draws it.
    pub fn show(&mut self, app: &mut App, model: &mut Model, inputs: &PageInputs, player: bool) {
        if !player {
            if std::mem::take(&mut self.showing) {
                for screen in &self.screens {
                    model.clear_part_material(&screen.part);
                }
            }
            return;
        }
        self.showing = true;
        // The mark goes with its track: gone from the radar and the datalink, it's gone
        if let Some(picture) = inputs.radar {
            let mark = self.mark.as_deref();
            let there = picture.contacts.iter().any(|contact| Some(contact.id.as_str()) == mark)
                || picture.link.iter().any(|known| Some(known.id.as_str()) == mark);
            if !there {
                self.mark = None;
            }
        }
        let hsd_cursor = self.hsd_worked().then_some(self.hsd_cursor);
        let inputs = PageInputs { mark: self.mark.as_deref(), hsd_cursor, ..*inputs };
        for (slot, screen) in self.screens.iter().enumerate().take(present::SLOTS) {
            let mut canvas = Canvas::default();
            if let Some(page) = screen.pages.get(screen.page) {
                page.draw(&inputs, &mut canvas);
            }
            // The pages' labels - none on a screen with only the one
            if screen.pages.len() > 1 {
                let labels: Vec<&str> = screen.pages.iter().map(|page| page.label()).collect();
                pages::draw_frame(&labels, screen.page, &mut canvas);
            }
            // The screen worked: framed all round its edge
            if self.worked == Some(slot) {
                let edge = WORKED_FRAME;
                canvas.path(&[(-edge, -edge), (edge, -edge), (edge, edge), (-edge, edge)], true, GREEN, THICK);
            }
            present::present(app, slot, &canvas);
            model.set_part_material(&screen.part, present::material(slot, screen.uv_map, screen.spec.brightness, screen.spec.flip));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dms_works_the_screens_in_turn_and_steps_the_one_worked() {
        let spec = MfdSpec::load("f16").unwrap().unwrap();
        let mut mfds = Mfds::new(spec, "planes/f16/model/f16.glb");
        assert_eq!(mfds.worked, None);
        // Down: the first, then the next, then round
        mfds.dms(false, true, false, false);
        assert_eq!(mfds.worked, Some(0));
        mfds.dms(false, true, false, false);
        assert_eq!(mfds.worked, Some(1));
        mfds.dms(false, true, false, false);
        assert_eq!(mfds.worked, Some(0));
        // Right and left step only the one worked; left from the first page wraps to the last
        mfds.dms(false, false, false, true);
        assert_eq!((mfds.screens[0].page, mfds.screens[1].page), (1, 0));
        mfds.dms(false, false, true, false);
        mfds.dms(false, false, true, false);
        assert_eq!(mfds.screens[0].page, mfds.screens[0].pages.len() - 1);
        // Up: the HUD's - the screens' pages stay put
        mfds.dms(true, false, false, true);
        assert_eq!(mfds.worked, None);
        assert_eq!(mfds.screens[0].page, mfds.screens[0].pages.len() - 1);
    }

    #[test]
    fn the_hsd_worked_takes_its_cursor() {
        let spec = MfdSpec::load("f16").unwrap().unwrap();
        let mut mfds = Mfds::new(spec, "planes/f16/model/f16.glb");
        // The left screen starts on the FCR, the right on the HSD
        mfds.dms(false, true, false, false);
        assert!(!mfds.hsd_worked());
        mfds.dms(false, true, false, false);
        assert!(mfds.hsd_worked());
        let before = mfds.hsd_cursor;
        mfds.move_cursor((1.0, 0.0), 0.5);
        assert!(mfds.hsd_cursor.0 > before.0);
    }

    #[test]
    fn the_f16s_screens_find_their_glass() {
        let spec = MfdSpec::load("f16").unwrap().unwrap();
        let mfds = Mfds::new(spec, "planes/f16/model/f16.glb");
        let parts: Vec<&str> = mfds.screens.iter().map(|screen| screen.part.as_str()).collect();
        assert_eq!(parts, ["mfd-l#prim20", "mfd-r#prim20", "rwr"]);
    }

    #[test]
    fn the_rwrs_box_shows_its_page_on_its_face_toward_the_pilot() {
        let path = pankarta_software::asset_manager::asset_path("planes/f16/model/f16.glb");
        let glass = crate::ext::mesh_data::part_with_material(&path, "rwr", "TestPanel.003").unwrap();
        let front = facing_the_pilot(&glass);
        assert_eq!(front.len(), 4, "a box: only its front face");
        let map = uv_map(&front).unwrap();
        // Its front's corners land on the page's corners
        for (_, [u, v]) in &front {
            let apply = |row: [f32; 3]| row[0] * u + row[1] * v + row[2];
            let (x, y) = (apply(map[0]), apply(map[1]));
            assert!(x.abs() < 0.01 || (x - 1.0).abs() < 0.01, "x {x}");
            assert!(y.abs() < 0.01 || (y - 1.0).abs() < 0.01, "y {y}");
        }
    }

    #[test]
    fn a_turned_glass_in_a_corner_of_its_texture_shows_its_page_upright_and_whole() {
        let path = pankarta_software::asset_manager::asset_path("planes/f16/model/f16.glb");
        let glass = crate::ext::mesh_data::part_with_material(&path, "mfd-l", "Screen").unwrap();
        let map = uv_map(&glass.vertices).unwrap();
        let on_page = |[u, v]: [f32; 2]| {
            let apply = |row: [f32; 3]| row[0] * u + row[1] * v + row[2];
            (apply(map[0]), apply(map[1]))
        };
        for (position, uv) in &glass.vertices {
            let (x, y) = on_page(*uv);
            // The pilot's left (-x) is the page's left, up (+y) its top: corners land on 0 or 1
            let left = position.x < glass.vertices.iter().map(|(p, _)| p.x).sum::<f32>() / 4.0;
            let top = position.y > glass.vertices.iter().map(|(p, _)| p.y).sum::<f32>() / 4.0;
            assert!((x - if left { 0.0 } else { 1.0 }).abs() < 0.01, "{position:?}: x {x}");
            assert!((y - if top { 0.0 } else { 1.0 }).abs() < 0.01, "{position:?}: y {y}");
        }
    }
}
