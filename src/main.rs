#![allow(
    irrefutable_let_patterns,
    clippy::new_without_default,
    clippy::needless_borrowed_reference
)]
#![warn(
    trivial_casts,
    trivial_numeric_casts,
    unused_extern_crates,
    unused_qualifications,
    clippy::pattern_type_mismatch
)]

#[cfg(all(target_arch = "wasm32", not(gles)))]
compile_error!(
    "wasm32 builds must set --cfg gles (see .cargo/config.toml); otherwise WebGL cannot link the shadow pipeline"
);

mod ai;
mod audio;
#[cfg(not(target_arch = "wasm32"))]
mod audio_out;
#[cfg(any(target_arch = "wasm32", test))]
mod audio_web;
mod boost_pad;
mod callout_stack;
mod championship;
mod config;
mod control;
mod countdown;
mod edge_dust;
mod feel;
mod game;
mod gate_pylons;
mod ghost;
mod glb;
mod landmark;
mod lap_callout;
mod launch;
mod livery;
mod look;
mod mars_sky;
mod menu;
mod planet;
mod race;
mod race_hud;
mod race_stats;
mod racecraft;
mod racer;
mod results;
mod route_map;
mod speed_fx;
mod split;
mod synth;
mod trace;
mod trackside;
mod trackside_life;
mod vehicle;

use game::{Game, QuitEvent};

struct App {
    game: Option<Game>,
}

impl winit::application::ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        self.game = Some(Game::new(event_loop));
    }

    fn about_to_wait(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop) {
        if let Some(game) = self.game.as_ref() {
            game.window.request_redraw();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        _window_id: winit::window::WindowId,
        event: winit::event::WindowEvent,
    ) {
        let game = self.game.as_mut().unwrap();
        match game.on_event(&event) {
            Ok(control_flow) => event_loop.set_control_flow(control_flow),
            Err(QuitEvent) => event_loop.exit(),
        }
    }
}

fn main() {
    #[cfg(target_arch = "wasm32")]
    {
        console_error_panic_hook::set_once();
        let _ = console_log::init_with_level(log::Level::Info);
        mount_embedded_assets();
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        env_logger::init();
    }

    let event_loop = winit::event_loop::EventLoop::new().unwrap();
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
    let mut app = App { game: None };
    event_loop.run_app(&mut app).unwrap();
}

#[cfg(target_arch = "wasm32")]
fn mount_embedded_assets() {
    use include_dir::{Dir, include_dir};
    static ASSETS: Dir = include_dir!("$CARGO_MANIFEST_DIR/assets");
    // Blade WGSL packaged in blade-render (blade#391). Embed at compile time and
    // mount under the same absolute paths `blade_render::shader_dir()` returns,
    // since WASM has no filesystem access to the crate checkout.
    static BLADE_SHADERS: Dir = include_dir!("$REDLINE_BLADE_SHADER_DIR");
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
    fn walk(dir: &Dir, root: &std::path::Path) {
        for file in dir.files() {
            blade_engine::vfs::mount(root.join(file.path()), file.contents().to_vec());
        }
        for child in dir.dirs() {
            walk(child, root);
        }
    }
    walk(&ASSETS, &root);
    walk(&BLADE_SHADERS, &blade_render::shader_dir());
}
