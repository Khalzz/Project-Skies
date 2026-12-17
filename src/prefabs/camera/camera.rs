use nalgebra::{UnitQuaternion, Vector2, Vector3};
use pankarta_software::prelude::{App, InputSource, Key, SceneAccess};
use pankarta_software::scene_manager::{
    behavior::Behavior,
    node::{
        properties::{CameraLens, Transform3D},
        Node,
    },
    scene::Scene,
};

use crate::ext::input::{mouse_in_ui, InputExt};
use crate::game_settings::GAME_SETTINGS;
use crate::head_tracking;
use crate::prefabs::aircraft::aircraft::Aircraft;
use crate::prefabs::ground_unit::GroundUnit;

// Round a ground unit, from behind and above, looking at its middle (its frame: front -Z... whichever way it faces)
const GROUND_UNIT_VIEW: CameraView = CameraView {
    offset: Vector3::new(0.0, 8.0, 22.0),
    look_at: Vector3::new(0.0, 2.0, 0.0),
    fov: 60.0,
};
use crate::prefabs::aircraft::damage::Fate;
use crate::prefabs::world::atmosphere::Atmosphere;
use crate::prefabs::camera_old::FreeFly;
use crate::prefabs::camera::buffet::Buffet;
use crate::prefabs::camera::camera_view::{CameraKind, CameraView};
use crate::prefabs::camera::g_vision::GVision;
use crate::prefabs::camera::head_motion::{HeadInput, HeadMotion};
use crate::screen_effects::ScreenEffects;

/*
    The free camera ("toggle_free_camera", F4): the view leaves the jet and flies on its own from where it was - the
    mouse turns it, the debug camera keys fly it (WASD, Space up, Left Ctrl down, Left Shift faster), the wheel sets
    how fast. While it's on, the player's jet isn't flown (WASD is the camera's) - see `free_flying`. F4 again, or a
    view key (F1-F3), and it's back on the jet.
*/
static FREE_FLYING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the player's camera is the free camera - the player's jet holds its controls meanwhile.
pub fn free_flying() -> bool {
    FREE_FLYING.load(std::sync::atomic::Ordering::Relaxed)
}

fn set_free_flying(on: bool) {
    FREE_FLYING.store(on, std::sync::atomic::Ordering::Relaxed);
}

// What one count of mouse movement turns the orbit, in radians
const RADIANS_PER_COUNT: f32 = 0.007;
const MAX_PITCH: f32 = 80.0 * std::f32::consts::PI / 180.0;
const ZOOM_STEP: f32 = 0.03; // share of the field of view one wheel notch narrows or widens
const FOV_RANGE: (f32, f32) = (10.0, 100.0); // degrees
const ZOOM_SMOOTHING: f32 = 0.12; // seconds the view takes to settle on a new zoom
const ZOOM_RATE: f32 = 1.0; // the zoom keys held: the field of view changes e times (~2.7x) a second
const ZOOM_LEVER_MOVED: f32 = 0.002; // how far (of 0..1) the zoom lever moves before it counts as moved
const MOUSE_SMOOTHING: f32 = 0.015; // seconds the mouse's uneven counts are smoothed over

// In the cockpit: how far the head turns (degrees), and how it eases back while head tracking takes over
const HEAD_TURN: (f32, f32) = (170.0, 70.0);
const LOOK_CENTER_RATE: f32 = 6.0;
const VIEW_PITCH_RATE: f32 = 4.0;
const MAX_HEAD_ROLL: f32 = 45.0;
// Looking behind, the pilot twists and looks over a shoulder: at fully behind the eye moves this far (meters)
// toward the side looked at, up and forward, building with how far round (curve: 1 evenly, higher late)
const LOOK_BEHIND: (f32, f32, f32, f32) = (0.15, 0.05, 0.08, 2.0);

/*
    Crashing seen from the cockpit (see `Crash`): nothing staged in the seat - the head takes the impact's G, far
    harder than in flight (HeadMotion's impact: thrown forward into it), and the vision goes black fast: over
    `CRASH_BLACKOUT` once the whiplash has shown (`CRASH_SEEN`), or sooner if the G kills first (GVision). Once it's black, it stays black a moment and opens
    again outside, on the burning wreck.

    Outside, the camera stays with the wreck as it slides and tumbles on - behind and above it, circling it
    slowly by itself (`FIRE_ORBIT_RATE`) until the mouse moves; from then on it's the mouse's: it takes the camera
    round the wreck, sideways and up and over, always looking at it. It's held to the wreck as it is, never
    trailing it; what's eased (`FIRE_LOOK_SMOOTHING`) is the mouse's turn round it, so that never snaps.

    Or, with `CRASH_CUT_OUTSIDE`, none of that: the moment it blows up (in the air or into the ground) the view
    cuts straight outside, onto the explosion.
*/
const CRASH_CUT_OUTSIDE: bool = false;
const CRASH_SEEN: f32 = 0.04; // s of the hit seen before it starts going black
const CRASH_BLACKOUT: f32 = 0.06; // s it then takes to go black
const MAX_HEAD_FORWARD: f32 = 0.23; // m from the resting eye: further and it's into the HUD's glass (~0.42 m ahead of the eye at the crest, 0.19 left clear)
const CRASH_DARK: f32 = 0.7; // s it stays black once the pilot's vision is gone
const CRASH_FADE_IN: f32 = 1.5; // s the fire takes to come out of the black
const FIRE_VIEW: (f32, f32, f32) = (40.0, 12.0, 5.0); // m out, up, and how high over the wreck it looks
const FIRE_ORBIT_RATE: f32 = 0.08; // rad/s it circles the wreck by itself, until the mouse moves
const FIRE_LOOK_SMOOTHING: f32 = 0.35; // s the turn round the wreck takes to settle on the mouse's
const FIRE_ELEVATION: (f32, f32) = (0.03, 1.45); // rad: how low and how high over the wreck it goes round
const FIRE_FOV: f32 = 50.0;

// The crash as the pilot's eye saw it, and which way round the fire the outside view goes
struct Crash {
    since: f32,             // s since the impact
    black_for: Option<f32>, // s since the pilot's vision went black; None while it hasn't
    orbit: f32,             // radians round the wreck, from where the jet was heading: where the outside view stands
    seen_out: bool,         // a view key pressed after it: the views are the usual ones again
    circling: bool,                    // still going round by itself: the mouse hasn't moved yet
    turned: Vector2<f32>,              // the mouse's turn round the wreck: sideways, up (radians), eased
    look: Option<UnitQuaternion<f32>>, // where the outside view looks this frame
    eye: Option<Vector3<f32>>,         // and where it is
    sunk_at: Option<Vector3<f32>>,     // in the sea: where it went in, on the water - the view stays there
}

impl Crash {
    // In the seat still: the impact, as the G does it
    fn in_seat(&self) -> bool {
        self.black_for.is_none() && !self.seen_out
    }

    // In the seat: how dark the impact has made it, 0..1 (eased in, so it closes fast at the end)
    fn going_black(&self) -> f32 {
        let t = ((self.since - CRASH_SEEN) / CRASH_BLACKOUT).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    // Outside, looking at the fire (black at first)
    fn outside(&self) -> bool {
        self.black_for.is_some() && !self.seen_out
    }

    // Outside: black for a moment, then fading off
    fn screen_effects(&self) -> ScreenEffects {
        let black_for = self.black_for.unwrap_or(0.0);
        let darkening = 1.0 - ((black_for - CRASH_DARK) / CRASH_FADE_IN).clamp(0.0, 1.0);
        ScreenEffects { darkening, ..Default::default() }
    }
}

pub struct Camera {
    node_to_follow: Option<String>, // The node it follows, either a player or other
    kind: CameraKind,
    index: usize,
    yaw: f32,              // third person orbit in the world, radians
    pitch: f32,
    placed: bool,          // the third person orbit starts behind the target, then stays put in the world
    fov: Option<(f32, f32)>, // (now, where the wheel is taking it); None until the view sets it
    mouse: Vector2<f32>,
    head: HeadMotion,
    buffet: Buffet, // the shaking of a hard pull, in the cockpit only
    g_vision: GVision, // the pilot greying, blacking or redding out under G, seen in the cockpit only
    cockpit_look: Vector2<f32>, // the head's turn (yaw left +, pitch up +), degrees
    view_pitch: f32,            // the "cockpit view angle" setting, eased toward
    zoom_lever: Option<f32>,    // where the zoom lever was the last time it set the zoom
    crash: Option<Crash>,       // the jet followed crashed while seen from the cockpit
    free: Option<FreeFly>,      // the free camera, while it's on
}

impl Camera {
    pub fn new(player_id: &str) -> Self {
        Self {
            node_to_follow: Some(player_id.to_string()),
            // The pilot's eye to begin with (F1); F2 third person, F3 cinematic
            kind: CameraKind::FirstPerson,
            index: 0,
            yaw: 0.0,
            pitch: 0.0,
            placed: false,
            fov: None,
            mouse: Vector2::zeros(),
            head: HeadMotion::new(),
            buffet: Buffet::new(),
            g_vision: GVision::new(),
            cockpit_look: Vector2::zeros(),
            // Already at the setting, so the cockpit doesn't start by tilting to it
            view_pitch: GAME_SETTINGS.lock().unwrap().cockpit_view_pitch_deg,
            zoom_lever: None,
            crash: None,
            free: None,
        }
    }

    // Whether it's the pilot's eye
    pub fn in_cockpit(&self) -> bool {
        self.free.is_none()
            && self.kind == CameraKind::FirstPerson && !self.crash.as_ref().is_some_and(Crash::outside)
    }

    // The node it's looking at
    pub fn following(&self) -> Option<&str> {
        self.node_to_follow.as_deref()
    }

    // What the G is doing to the pilot's eyes this frame (for the g_vision shader): nothing outside the cockpit
    pub fn screen_effects(&self) -> ScreenEffects {
        if self.free.is_some() {
            return ScreenEffects::default();
        }
        if let Some(crash) = self.crash.as_ref().filter(|crash| crash.outside()) {
            return crash.screen_effects();
        }
        // A view key after the crash: it's been seen, the cockpit isn't left black with the dead pilot's eyes
        if self.in_cockpit() && !self.crash.as_ref().is_some_and(|crash| crash.seen_out) {
            let mut effects = self.g_vision.screen_effects();
            if let Some(crash) = self.crash.as_ref().filter(|crash| crash.in_seat()) {
                effects.darkening = effects.darkening.max(crash.going_black());
            }
            effects
        } else {
            ScreenEffects::default()
        }
    }

    // Looks at `id` instead, in the same view: the third person orbit starts again behind it, and its pilot's eyes
    // start clear
    pub fn follow(&mut self, id: &str) {
        self.set_free(None);
        self.node_to_follow = Some(id.to_string());
        self.g_vision.reset();
        self.crash = None;
        self.index = 0;
        self.placed = false;
    }

    // The kind of view shown, and which of the unit's views of it
    pub fn view_selection(&self) -> (CameraKind, usize) {
        (self.kind, self.index)
    }

    // Back on the jet, in that view
    pub fn show(&mut self, kind: CameraKind, index: usize) {
        self.set_free(None);
        // Out of the crash's view, into the usual ones
        if let Some(crash) = self.crash.as_mut() {
            crash.seen_out = true;
        }
        self.kind = kind;
        self.index = index;
        self.placed = false;
        self.yaw = 0.0;
        self.pitch = 0.0;
        self.cockpit_look = Vector2::zeros();
        self.fov = None;
    }

    // The zoom back to the view's own field of view
    pub fn reset_zoom(&mut self) {
        self.fov = None;
    }

    // The free camera on (where it starts flying from) or off - and the player's jet told
    fn set_free(&mut self, free: Option<FreeFly>) {
        set_free_flying(free.is_some());
        self.free = free;
    }

    pub fn prefab(self, scene: &Scene) -> Node {
        let (transform, fov) = self
            .node_to_follow
            .as_deref()
            .and_then(|id| scene.get_node(id))
            .and_then(|target| self.pose(target))
            .unwrap_or((Transform3D::default(), 60.0));

        Node::new("Camera")
            .with_property(transform)
            .with_behavior(self)
            .with_property(CameraLens::new(fov))
    }

    fn view<'a>(&self, target: &'a Node) -> Option<(&'a Transform3D, CameraView)> {
        let transform = target.get_property::<Transform3D>()?;
        // A ground unit: only the view from outside, round it
        if target.get_behavior::<GroundUnit>().is_some() {
            return (self.kind == CameraKind::ThirdPerson).then_some((transform, GROUND_UNIT_VIEW));
        }
        let views = target.get_behavior::<Aircraft>()?.cameras.of(self.kind);
        Some((transform, *views.get(self.index).or(views.first())?))
    }

    fn pose(&self, target: &Node) -> Option<(Transform3D, f32)> {
        let (transform, view) = self.view(target)?;
        let view = &view;
        let look_at = transform.position + transform.rotation * view.look_at;

        if let Some(crash) = self.crash.as_ref().filter(|crash| crash.outside()) {
            if let (Some(position), Some(rotation)) = (crash.eye, crash.look) {
                return Some((Transform3D { position, rotation, ..Default::default() }, FIRE_FOV));
            }
        }
        if self.kind == CameraKind::FirstPerson {
            return Some((self.cockpit(transform, view), view.fov));
        }

        let (position, up) = match self.kind {
            // Round the target in the world, by the mouse alone: the target's turns never move it
            CameraKind::ThirdPerson => {
                let orbit = UnitQuaternion::from_axis_angle(&Vector3::y_axis(), self.yaw)
                    * UnitQuaternion::from_axis_angle(&Vector3::x_axis(), self.pitch);
                (look_at + orbit * (view.offset - view.look_at), Vector3::y())
            }
            _ => (
                transform.position + transform.rotation * view.offset,
                transform.rotation * Vector3::y(),
            ),
        };
        let rotation = UnitQuaternion::face_towards(&(position - look_at), &up);

        Some((
            Transform3D {
                position,
                rotation,
                ..Default::default()
            },
            view.fov,
        ))
    }
}

impl Camera {
    /*
        After the crash, outside (see `Crash`): one frame of it - held to the wreck, round it by itself or by the
        mouse's turn (sideways and up), always looking at its fire; only the turn eased.
    */
    fn watch_fire(&mut self, transform: &Transform3D, sea_level: Option<f32>, dt: f32) {
        let mouse = Vector2::new(self.yaw, self.pitch);
        let Some(crash) = self.crash.as_mut().filter(|crash| crash.outside()) else { return };
        // In the sea the wreck sinks: the view stays where it went in, on the water, not following it down
        if let Some(sea_level) = sea_level {
            let at = transform.position;
            crash.sunk_at.get_or_insert(Vector3::new(at.x, sea_level, at.z));
        }
        let wreck = crash.sunk_at.unwrap_or(transform.position);
        if crash.circling {
            crash.orbit += FIRE_ORBIT_RATE * dt;
        }
        let ease = 1.0 - (-dt / FIRE_LOOK_SMOOTHING).exp();
        crash.turned += (mouse - crash.turned) * ease;
        let (out, up, look_up) = FIRE_VIEW;
        let fire = wreck + Vector3::y() * look_up;
        let around = crash.orbit + crash.turned.x;
        let rise = ((up / out).atan() + crash.turned.y).clamp(FIRE_ELEVATION.0, FIRE_ELEVATION.1);
        let eye = fire + Vector3::new(around.sin() * rise.cos(), rise.sin(), around.cos() * rise.cos()) * out.hypot(up);
        crash.look = Some(UnitQuaternion::face_towards(&(eye - fire), &Vector3::y()));
        crash.eye = Some(eye);
    }

    /*
        The pilot's eye: the seat's resting eye, moved by the G the head feels, the buffet, the pilot's look (mouse or head
        tracker) and the twist of looking over a shoulder
    */
    fn cockpit(&self, transform: &Transform3D, view: &CameraView) -> Transform3D {
        let (g_reaction, buffet_shake) = {
            let settings = GAME_SETTINGS.lock().unwrap();
            (settings.head_g_reaction, settings.buffet_shake)
        };
        let head = self.head.pose(g_reaction);
        let (shake, shake_turn) = self.buffet.pose(buffet_shake);

        // The tracker's own axes are the pilot's: right, up, toward the screen
        let tracked = head_tracking::tracked_pose();
        let tracked_offset = Vector3::new(tracked.x, tracked.y, -tracked.z.max(0.0)) * 0.01;
        let tracked_roll = tracked
            .roll
            .clamp(-MAX_HEAD_ROLL - head.roll_deg, MAX_HEAD_ROLL - head.roll_deg);
        let tracked_turn = UnitQuaternion::from_axis_angle(&Vector3::y_axis(), (-tracked.yaw).to_radians())
            * UnitQuaternion::from_axis_angle(&Vector3::z_axis(), (-tracked_roll).to_radians())
            * UnitQuaternion::from_axis_angle(&Vector3::x_axis(), tracked.pitch.to_radians());

        let ahead = UnitQuaternion::face_towards(&(view.offset - view.look_at), &Vector3::y());
        let look = UnitQuaternion::from_axis_angle(&Vector3::y_axis(), self.cockpit_look.x.to_radians())
            * UnitQuaternion::from_axis_angle(
                &Vector3::x_axis(),
                (self.cockpit_look.y + self.view_pitch).to_radians(),
            );

        // Over the shoulder, from where the view points now: 0 facing forward, 1 facing behind
        let facing = look * -Vector3::z();
        let turned = (-facing.x).atan2(-facing.z);
        let (side, up, forward, curve) = LOOK_BEHIND;
        let behind = (turned.abs() / std::f32::consts::PI).powf(curve);
        let shoulder = Vector3::new(-side * turned.signum(), up, -forward) * behind;

        // The head moved by the tracker, the G and the shaking - never so far forward it's through the glass
        let mut moved = head.offset + shake + tracked_offset;
        moved.z = moved.z.max(-MAX_HEAD_FORWARD);
        let eye = view.offset + shoulder + moved;
        Transform3D {
            position: transform.position + transform.rotation * eye,
            rotation: transform.rotation * head.tilt * shake_turn * tracked_turn * ahead * look,
            ..Default::default()
        }
    }
}

// Gone with its scene: nobody's free camera is holding the next jet's controls
impl Drop for Camera {
    fn drop(&mut self) {
        if self.free.is_some() {
            set_free_flying(false);
        }
    }
}

impl Behavior for Camera {
    fn on_spawn(&mut self, _node: &mut Node, _scene: &mut SceneAccess, app: &mut App) {
        app.window.set_cursor_locked(true);
        // A scene opened again starts on the jet
        set_free_flying(false);
    }


    // Where the view of a wreck is held in the world moves with the floating origin
    fn on_origin_shift(&mut self, _node: &mut Node, _scene: &mut SceneAccess, _app: &mut App, shift: Vector3<f32>) {
        if let Some(crash) = self.crash.as_mut() {
            for point in [&mut crash.eye, &mut crash.sunk_at].into_iter().flatten() {
                *point += shift;
            }
        }
        if let Some(free) = self.free.as_mut() {
            free.position += shift;
        }
    }

    fn update(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App) {
        let _timed = pankarta_software::core::tooling::profile::scope("camera update");
        // The head tracker's newest frame (and its startup scan or a Retry from the pause menu's settings): its
        // frames are only taken in here, so without this the cockpit would sit on whatever pose was last read
        head_tracking::poll(app);

        // The pause menu has the cursor (and Escape): the view stays where it was. A frozen simulation (F11)
        // doesn't hold the camera - it flies on in real time
        if crate::scenes::play::pause_menu::is_open(app) {
            return;
        }

        let pressed = [
            (Key::F1, CameraKind::FirstPerson),
            (Key::F2, CameraKind::ThirdPerson),
            (Key::F3, CameraKind::Cinematic),
        ]
        .into_iter()
        .find(|(key, _)| app.input.is_just_pressed(InputSource::key(*key)))
        .map(|(_, kind)| kind);

        // F4: the free camera, from where the view is now - or back on the jet
        if app.input.is_action_just_pressed("toggle_free_camera") {
            let free = match self.free {
                Some(_) => None,
                None => node
                    .get_property::<Transform3D>()
                    .map(|transform| FreeFly::new(transform.position, transform.rotation * -Vector3::z())),
            };
            self.set_free(free);
            self.mouse = Vector2::zeros();
        }

        if let Some(kind) = pressed {
            // A view key: that view, or its next one if it's the one shown
            let index = if kind == self.kind { self.index + 1 } else { 0 };
            self.show(kind, index);
        }

        // Escape is the pause menu's (it frees the mouse and locks it again on resume); a click takes a mouse let
        // go some other way (the window losing focus) back
        if app.input.mouse_left_button_just_pressed() && !mouse_in_ui() {
            app.window.set_cursor_locked(true);
        }

        // The free camera: flown, and nothing else - the jet's views wait where they were
        if let Some(free) = self.free.as_mut() {
            if app.window.is_cursor_locked() {
                free.steer(&app.input, app.time.unscaled_delta_time);
            } else {
                free.rest();
            }
            free.move_node(node);
            return;
        }

        // Mouse right swings the view right, mouse down looks down
        if app.window.is_cursor_locked() {
            let ease = 1.0 - (-app.time.delta_time / MOUSE_SMOOTHING).exp();
            self.mouse += (app.input.mouse_look() - self.mouse) * ease;
            let turn = self.mouse * RADIANS_PER_COUNT;
            let outside = self.crash.as_ref().is_some_and(Crash::outside);
            if outside {
                // The mouse moved: it's the mouse's from now on, no more circling by itself
                if app.input.mouse_look().norm() > 0.5 {
                    if let Some(crash) = self.crash.as_mut() {
                        crash.circling = false;
                    }
                }
                self.yaw -= turn.x;
                // Up and down round the wreck as the third person orbit goes (mouse down takes it up over), within FIRE_ELEVATION
                let start = (FIRE_VIEW.1 / FIRE_VIEW.0).atan();
                self.pitch = (self.pitch + turn.y).clamp(FIRE_ELEVATION.0 - start, FIRE_ELEVATION.1 - start);
            } else if self.kind == CameraKind::FirstPerson && !head_tracking::trackir_receiving() {
                let degrees = turn.map(f32::to_degrees);
                self.cockpit_look.x = (self.cockpit_look.x - degrees.x).clamp(-HEAD_TURN.0, HEAD_TURN.0);
                self.cockpit_look.y = (self.cockpit_look.y - degrees.y).clamp(-HEAD_TURN.1, HEAD_TURN.1);
            } else {
                self.yaw -= turn.x;
                self.pitch = (self.pitch - turn.y).clamp(-MAX_PITCH, MAX_PITCH);
            }
        }

        // Recenter: the pilot's look straight ahead again (the mouse's smoothing too, or what's left of a flick
        // would turn it straight back off); in third person, back behind the jet. A head tracker's own pose stays:
        // that's the pilot's real head
        if app.input.is_action_just_pressed("recenter_view") {
            self.cockpit_look = Vector2::zeros();
            self.mouse = Vector2::zeros();
            self.placed = false;
        }

        // While a head tracker is looking, a leftover mouse look eases back to center
        let dt = app.time.delta_time;
        if head_tracking::trackir_receiving() {
            self.cockpit_look *= (-LOOK_CENTER_RATE * dt).exp();
        }
        let view_pitch = GAME_SETTINGS.lock().unwrap().cockpit_view_pitch_deg;
        self.view_pitch += (view_pitch - self.view_pitch) * (1.0 - (-VIEW_PITCH_RATE * dt).exp());

        let Some(target) = self.node_to_follow.as_deref().and_then(|id| scene.get_node(id)) else {
            return;
        };
        // A ground unit has no seat or cinematic views: always the one from outside (F2's)
        if target.get_behavior::<GroundUnit>().is_some() && self.kind != CameraKind::ThirdPerson {
            self.show(CameraKind::ThirdPerson, 0);
        }

        let count = target
            .get_behavior::<Aircraft>()
            .map_or(0, |aircraft| aircraft.cameras.of(self.kind).len());

        // The jet followed just crashed (or blew up, cutting outside), seen from its seat: the crash's own view takes
        // over (see `Crash`)
        let crashed = target.get_behavior::<Aircraft>().is_some_and(|aircraft| match aircraft.damage.fate {
            Fate::Crashed { .. } => true,
            // Blown up in the air: the same as hitting the ground, black at once (or straight out with the cut)
            Fate::Destroyed => true,
            // Killed by the G of a hit that didn't wreck the jet: the same, or the screen would stay black
            Fate::Flying => self.g_vision.is_dead() && self.g_vision.blackout >= 1.0,
        });
        if let Some(crash) = self.crash.as_mut() {
            crash.since += dt;
        }
        match self.crash.as_mut() {
            Some(crash) => match crash.black_for {
                Some(black_for) => crash.black_for = Some(black_for + dt),
                // The pilot's vision just went (the impact's blackout or the G's): outside, with the outside view's
                // own field of view
                None if crash.in_seat()
                    && (crash.since >= CRASH_SEEN + CRASH_BLACKOUT || (self.g_vision.is_dead() && self.g_vision.blackout >= 1.0)) =>
                {
                    crash.black_for = Some(0.0);
                    self.fov = None;
                }
                None => {}
            },
            None if crashed && self.kind == CameraKind::FirstPerson => {
                let heading = target
                    .get_property::<Transform3D>()
                    .map_or(0.0, |transform| {
                        let forward = transform.rotation * -Vector3::z();
                        forward.x.atan2(forward.z)
                    });
                // From behind where it was going, so the fire's seen past where it slid to
                // Cutting outside: as if the black were over already, the outside view clear at once
                let black_for = CRASH_CUT_OUTSIDE.then_some(CRASH_DARK + CRASH_FADE_IN);
                self.crash = Some(Crash {
                    since: 0.0,
                    black_for,
                    orbit: heading + std::f32::consts::PI,
                    seen_out: false,
                    circling: true,
                    turned: Vector2::zeros(),
                    look: None,
                    eye: None,
                    sunk_at: None,
                });
                self.fov = None;
                self.yaw = 0.0;
                self.pitch = 0.0;
            }
            // Crashed while watched from outside: nothing to show from the seat, the views stay as they are
            None if crashed => {
                self.crash =
                    Some(Crash { since: 0.0, black_for: None, orbit: 0.0, seen_out: true, circling: false, turned: Vector2::zeros(), look: None, eye: None, sunk_at: None })
            }
            None => {}
        }

        // The head feels what the aircraft does, whichever view is on, so the cockpit picks it up mid-throw
        if let Some(sensors) = target.get_behavior::<Aircraft>().map(|aircraft| aircraft.sensors) {
            // What the seat feels, raw: an impact's spike reaches the head whole, not smoothed away
            let input = HeadInput {
                lateral: sensors.seat_g.x,
                forward: sensors.seat_g.z,
                vertical_g: sensors.seat_g.y,
            };
            // In the crash, still in the seat: the impact throws the head far harder
            self.head.impact = self.crash.as_ref().is_some_and(Crash::in_seat);
            self.head.update(input, dt);
            // Felt whichever view is on, so coming back into the cockpit mid-pull shows it already greying
            let felt = Vector3::new(sensors.lateral_g, sensors.load_factor, sensors.longitudinal_g).norm();
            self.g_vision.update(sensors.load_factor, felt, dt);
            self.buffet.update(sensors.alpha, sensors.dynamic_pressure, sensors.weight_on_wheels, dt);
        }
        if self.index >= count {
            self.index = 0;
        }

        // Entering third person, the orbit starts behind where the target is heading
        if self.kind == CameraKind::ThirdPerson && !self.placed {
            if let Some(forward) = target
                .get_property::<Transform3D>()
                .map(|transform| transform.rotation * -Vector3::z())
            {
                self.yaw = (-forward.x).atan2(-forward.z);
                self.pitch = 0.0;
                self.placed = true;
            }
        }

        if let Some(transform) = target.get_property::<Transform3D>().copied() {
            // Gone into the sea: the sea's level, so the view stays on the water where it went in
            let in_sea = target
                .get_behavior::<Aircraft>()
                .is_some_and(|aircraft| matches!(aircraft.damage.fate, Fate::Crashed { water: true }));
            let sea_level = in_sea.then(|| Atmosphere::of(scene, &app.origin).sea_level);
            self.watch_fire(&transform, sea_level, dt);
        }
        let Some((pose, view_fov)) = self.pose(target) else {
            return;
        };

        let (now, wanted) = self.fov.get_or_insert((view_fov, view_fov));
        let scroll = if mouse_in_ui() { 0.0 } else { app.input.mouse_scroll_y() };
        *wanted *= 1.0 - scroll * ZOOM_STEP;
        // "zoom_in"/"zoom_out" held: narrows or widens it at a steady share per second, so it feels the same at
        // either end of the range
        let held = app.input.action_axis("zoom_in", "zoom_out");
        *wanted *= (held * ZOOM_RATE * app.time.delta_time).exp();
        // A zoom lever ("zoom_axis"): its position is the zoom, end to end widest to narrowest. Only when it
        // moves, so the wheel and keys still work while it sits still
        if let Some(lever) = app.input.absolute_value("zoom_axis") {
            if self.zoom_lever.is_none_or(|last| (last - lever).abs() > ZOOM_LEVER_MOVED) {
                *wanted = FOV_RANGE.1 + (FOV_RANGE.0 - FOV_RANGE.1) * lever.clamp(0.0, 1.0);
                self.zoom_lever = Some(lever);
            }
        } else {
            self.zoom_lever = None;
        }
        *wanted = wanted.clamp(FOV_RANGE.0, FOV_RANGE.1);
        *now += (*wanted - *now) * (1.0 - (-app.time.delta_time / ZOOM_SMOOTHING).exp());
        let fov = *now;

        // A view at no real place (not a number, or past any world): say what it was made from, once, and keep
        // the last good one - placed there, the whole world would be moved after it (the floating origin follows
        // the camera)
        let sane = |v: &Vector3<f32>| v.iter().all(|value| value.is_finite() && value.abs() < 1.0e8);
        if !sane(&pose.position) || !pose.rotation.coords.iter().all(|value| value.is_finite()) {
            static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
                let at = target.get_property::<Transform3D>().map(|transform| transform.position);
                let seat_g = target.get_behavior::<Aircraft>().map(|aircraft| aircraft.sensors.seat_g);
                let tracked = head_tracking::tracked_pose();
                eprintln!(
                    "camera: its view came out at {:?} - following '{}' at {at:?}, seat G {seat_g:?}, head offset {:?}, tracker ({}, {}, {}) - kept where it was (said once)",
                    pose.position,
                    target.id,
                    self.head.pose(1.0).offset,
                    tracked.x,
                    tracked.y,
                    tracked.z,
                );
            }
            return;
        }

        if let Some(transform) = node.get_property_mut::<Transform3D>() {
            transform.position = pose.position;
            transform.rotation = pose.rotation;
        }
        if let Some(lens) = node.get_property_mut::<CameraLens>() {
            lens.fovy = fov;
        }
    }
}
