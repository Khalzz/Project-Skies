// The packaged game (see package.ps1) opens without a console window.
#![cfg_attr(feature = "dist", windows_subsystem = "windows")]

use pankarta_software::prelude::*;
use pankarta_software::core::graphics_backend::GraphicsBackend;
use pankarta_software::environment::sky::SkyboxFaces;
use pankarta_software::core::window::WindowMode;

use scenes::{follow_test, main_menu, play, play_old};

pub mod camera;
/// What the game needs that the engine doesn't have - kept game-side (see
/// each module).
pub mod ext;
pub mod frame_plans;
pub mod game_settings;
pub mod head_tracking;
pub mod prefabs;
pub mod scenes;
pub mod screen_effects;
pub mod selected_level;
pub mod ui;

/// `path` (as the game's data files write it: "assets/planes/f16/...",
/// relative to where the game runs) inside the assets folder - which is
/// what the engine loads files relative to.
pub fn asset_relative(path: &str) -> String {
    let path = path.replace('\\', "/");
    let path = path.trim_start_matches("./");
    path.strip_prefix("assets/").unwrap_or(path).to_owned()
}

/// The cubemap sky (assets/skybox) - the sandbox's.
pub fn skybox() -> Sky {
    Sky::Skybox(SkyboxFaces {
        px: "skybox/px.png".to_owned(),
        nx: "skybox/nx.png".to_owned(),
        py: "skybox/py.png".to_owned(),
        ny: "skybox/ny.png".to_owned(),
        pz: "skybox/pz.png".to_owned(),
        nz: "skybox/nz.png".to_owned(),
    })
}

/// A packaged game keeps its assets and settings next to the exe: run from
/// there, however it was started. (Under `cargo run` there are none there,
/// so it stays in the project's folder.)
fn run_from_the_game_folder() {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(folder) = exe.parent().filter(|folder| folder.join("assets").is_dir()) else { return };
    if let Err(error) = std::env::set_current_dir(folder) {
        eprintln!("couldn't run from {}: {error}", folder.display());
    }
}

#[tokio::main]
async fn main() {
    run_from_the_game_folder();
    let mut app = match App::new_with_backend(graphics_backend()).await {
        Ok(app) => app,
        Err(error) => {
            eprintln!("Something went wrong in the definition of the app: {error}");
            return;
        }
    };
    println!("Drawing with {}", app.gpu.backend());
    app.window.set_title("Pankarta Software");
    // The settings the engine holds (vsync, shadows), from the start - not
    // only once the Settings menu changes one, so `cargo run -- play` gets
    // them too.
    game_settings::apply(&mut app);
    if let Err(error) = app.window.set_window_mode(WindowMode::Fullscreen) {
        eprintln!("{error}");
    }
    // The game's UI is laid out in screen points, as its own engine did -
    // not scaled to a 1080p design height (the engine's default).
    app.ui.scaling = pankarta_software::ui::UiScaling::Fixed;

    // The game's default controls, shipped with it - then the player's own
    // rebinds (only what they changed), kept next to them.
    if let Err(error) = app
        .input
        .load_bindings_from_str(include_str!("../settings/input.ron"))
    {
        eprintln!("the default controls couldn't be read: {error}");
    }
    app.input
        .set_user_bindings_path(Some("settings/bindings.ron"));

    // The game's own shaders, by name - assets/shaders/ocean.wgsl is "ocean"
    // (see the engine's shader_library). Saving one while the game runs
    // rebuilds it.
    app.shaders.add_folder("assets/shaders");

    // The image the flight HUD is drawn into, then composited over the world
    // by the G-vision shader (see frame_plans::flight).
    app.frame.add_target("hud");
    // What every scene draws unless it sets up its own frame plan.
    app.frame.default_plan = frame_plans::standard();

    // The sea every scene has: its mesh, and its level and wind as the
    // world's (particles splash on it and drift with it).
    prefabs::ocean::register(&mut app);

    app.scene_manager
        .create_scene("splash", ext::splash_screen::Splash::new);
    app.scene_manager.create_scene("main_menu", |scene, app| {
        main_menu::scene::MainMenu::new(scene, app, Sky::Procedural { sun: true })
    });
    app.scene_manager
        .create_scene("playing", play_old::PlayOld::new);
    app.scene_manager.create_scene("play", |scene, app| {
        play::scene::Play::new(scene, app, Sky::Procedural { sun: true })
    });
    // Follow-point camera testbed - island/water/sky + a static MQ-9 and the
    // free-fly camera. Uses the procedural sea sky like play.
    app.scene_manager.create_scene("follow_test", |scene, app| {
        follow_test::scene::FollowTest::new(scene, app, Sky::Procedural { sun: true })
    });

    app.scene_manager.open_scene(first_scene());
    app.run();
}

/// The graphics API to draw with: the engine's pick (`Auto` - DirectX 12
/// first on Windows, where Vulkan shows old frames; see the engine's
/// docs/graphics_backend.md) - or the SKIES_BACKEND environment variable's
/// ("auto", "vulkan", "dx12", "metal", "opengl"), to compare them. Picked
/// once at startup: changing it takes a restart.
fn graphics_backend() -> GraphicsBackend {
    let Ok(key) = std::env::var("SKIES_BACKEND") else {
        return GraphicsBackend::Auto;
    };
    GraphicsBackend::from_key(&key).unwrap_or_else(|| {
        eprintln!("SKIES_BACKEND: no graphics API named '{key}' - auto, vulkan, dx12, metal or opengl");
        GraphicsBackend::Auto
    })
}

/// The scenes registered above, by name - what `cargo run -- <scene>` can
/// start in.
const SCENES: [&str; 5] = ["splash", "main_menu", "playing", "play", "follow_test"];
/// The scene the game starts in when none is asked for.
const DEFAULT_SCENE: &str = "splash";

/// The scene to start in: the first argument (`cargo run -- play`), or
/// DEFAULT_SCENE without one - or with one that isn't a scene, after saying
/// which there are.
fn first_scene() -> &'static str {
    let Some(asked) = std::env::args().nth(1) else {
        return DEFAULT_SCENE;
    };
    match SCENES.iter().find(|name| **name == asked) {
        Some(name) => name,
        None => {
            eprintln!(
                "No scene named '{asked}' - the scenes are: {}. Starting in {DEFAULT_SCENE}.",
                SCENES.join(", ")
            );
            DEFAULT_SCENE
        }
    }
}
