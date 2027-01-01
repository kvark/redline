use std::{
    collections::{HashMap, HashSet},
    env,
    f32::consts,
    fs,
    path::PathBuf,
};

#[cfg(not(target_arch = "wasm32"))]
use std::time;
#[cfg(target_arch = "wasm32")]
use web_time as time;

use crate::ai;
use crate::audio;
use crate::boost_pad;
use crate::championship;
use crate::config;
use crate::control;
use crate::countdown;
use crate::edge_dust;
use crate::feel;
use crate::gate_pylons;
use crate::ghost;
use crate::lap_callout;
use crate::launch;
use crate::livery;
use crate::mars_sky;
use crate::menu;
use crate::planet;
use crate::race;
use crate::race_stats;
use crate::racecraft;
use crate::results;
use crate::speed_fx;
use crate::split;
use crate::trace;
use crate::trackside;
use crate::trackside_life;
use crate::vehicle;
use crate::vehicle::Isometry;

/// Fixed step keeps Rapier/controls identical on lavapipe, a real GPU, and
/// WebGL2 — frame time only changes how many steps we catch up.
const PHYSICS_DT: f32 = 0.01;

pub struct Game {
    engine: blade_engine::Engine,
    last_physics_update: time::Instant,
    /// Render-side interpolation + body tilt for the player and AI (index 0 = player).
    feel_racers: Vec<feel::Racer>,
    /// Spring chase camera stepped on the fixed tick.
    chase: feel::ChaseCam,
    /// `--frame-dt`: pretend each redraw took this long (capture pacing).
    frame_dt: Option<f32>,
    is_paused: bool,
    /// Controls and camera overlay; Some(previously paused) while open.
    race_overlay: Option<bool>,
    pub(crate) window: winit::window::Window,
    egui_state: egui_winit::State,
    egui_viewport_id: egui::ViewportId,
    vehicle: vehicle::Vehicle,
    veh_config: config::Vehicle,
    ai_drivers: Vec<ai::Driver>,
    cam_config: config::Camera,
    planet: planet::GeneratedPlanet,
    planet_cfg: config::Planet,
    race: race::Race,
    /// Pack stats (passes, pad hits, contacts, recoveries) for the end-of-race log.
    race_stats: race_stats::RaceStats,
    /// Mean spacing (m) between track samples on the active circuit.
    track_spacing: f32,
    /// Ribbon boost pads for the active circuit (one strip per timed sector).
    boost_pads: Vec<boost_pad::Pad>,
    spawn: Isometry,
    world_handles: Vec<blade_engine::ObjectHandle>,
    trackside_life: trackside_life::TracksideLife,
    in_menu: bool,
    menu_vehicle: menu::VehicleId,
    menu_map: menu::MapId,
    active_map: menu::MapId,
    controller: control::PlayerController,
    throttle_forward: bool,
    throttle_reverse: bool,
    steer_left: bool,
    steer_right: bool,
    dust: usize,
    /// Fixed-pool rust plumes from ribbon-edge running and scrubs.
    edge_dust: usize,
    wind_dust: usize,
    dust_ledger: edge_dust::Ledger,
    trail_ledger: edge_dust::Ledger,
    wind_ledger: edge_dust::Ledger,
    /// Fixed physics steps taken; gates edge-dust emission deterministically.
    step_index: u32,
    speed_surge: speed_fx::Surge,
    dust_bursts: Vec<(u32, glam::Vec3)>,
    edge_bursts: Vec<(u32, glam::Vec3)>,
    decoration_lights: Vec<blade_engine::LightHandle>,
    smoke_frames_left: Option<u32>,
    /// Frame counter for the camera / vehicle state-trace journal.
    frame_index: u32,
    script: Option<trace::Script>,
    recorder: Option<trace::Recorder>,
    record_seconds: Option<f32>,
    sim_time: f32,
    physics_accum: f32,
    recovered_this_step: u8,
    /// Championship 3-2-1-GO; None means racing (or scripts/smoke).
    start_countdown: Option<countdown::StartCountdown>,
    /// Brief lap / FINAL LAP / FINISH / best-sector banner (visual only; never blocks drive).
    lap_callout: Option<lap_callout::LapCallout>,
    /// Render-only queue; rebuilt from active HUD callouts.
    callout_stack: crate::callout_stack::CalloutStack,
    /// Post-FINISH placement board; skipped for scripts/smoke.
    race_results: Option<results::RaceResults>,
    /// Board captured at the line, shown once the FINISH banner clears.
    pending_results: Option<results::RaceResults>,
    /// Grid launch ratings and pushes; None when the race had no lights.
    launch: Option<launch::Start>,
    /// Live time gaps for the leader split and the results classification.
    gap_timer: split::GapTimer,
    /// In-memory laps for the HUD when no ghost session records them.
    hud_lapper: ghost::Lapper,
    /// Races started this session; varies AI launches between rematches.
    race_seed: u32,
    /// `--freeze-at`: hold the sim at this time so captures share one pose.
    freeze_at: Option<f32>,
    /// CPU frame times (ms) for the end-of-script perf line.
    frame_ms: Vec<(f32, f32)>,
    /// Engine / whoosh / start-light sounds; silent without a device.
    audio: audio::Output,
    /// Edge detector feeding `audio`; reads race state, never writes it.
    audio_cues: audio::CueTracker,
    /// Best-lap ghost; None for smoke and (unless `REDLINE_GHOST_DIR`) scripts.
    ghost: Option<ghost::Session>,
    /// Hologram lattice + glow particles, spawned the first time a ghost plays.
    ghost_object: Option<(blade_engine::ObjectHandle, usize)>,
    /// Three-race Mars championship; persists only for play or `--championship`.
    championship: championship::Session,
    /// The race in progress counts toward the championship.
    champ_mode: bool,
}

pub struct QuitEvent;

impl Drop for Game {
    fn drop(&mut self) {
        if let Some(recorder) = self.recorder.take() {
            recorder.finish();
        }
        self.engine.destroy();
    }
}

impl Game {
    pub fn new(event_loop: &winit::event_loop::ActiveEventLoop) -> Self {
        log::info!("Initializing Redline");

        let window = event_loop
            .create_window(
                winit::window::Window::default_attributes()
                    .with_title("Redline")
                    .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0)),
            )
            .unwrap();

        #[cfg(target_arch = "wasm32")]
        {
            use winit::platform::web::WindowExtWebSys as _;
            let canvas = window.canvas().expect("winit canvas");
            canvas.set_id(blade_graphics::CANVAS_ID);
            // CSS size fills the page; the drawing buffer is a separate
            // canvas.width/height and defaults to 300x150.
            let _ = canvas.style().set_property("width", "100%");
            let _ = canvas.style().set_property("height", "100%");
            web_sys::window()
                .and_then(|win| win.document())
                .and_then(|doc| doc.body())
                .and_then(|body| body.append_child(&web_sys::Element::from(canvas)).ok())
                .expect("couldn't append canvas to document body");
            sync_web_canvas(&window);
        }

        let assets = assets_dir();
        let cli = parse_cli();
        let in_menu = cli.script.is_none() && cli.smoke_frames.is_none();

        let ray_trace = env::var_os("REDLINE_RT").is_some();
        let mut engine = blade_engine::Engine::new(
            blade_engine::Presentation::Window(&window),
            &blade_engine::config::Engine {
                // WGSL sources ship inside blade-render (blade#391); no vendored assets/shaders.
                shader_path: blade_render::shader_dir().to_string_lossy().into_owned(),
                data_path: assets.to_string_lossy().into_owned(),
                cache_path: "asset-cache".to_string(),
                // Rapier 0.36 caps body spin at π/4 per step. At 100 Hz that held the
                // 0.3 m wheels near 23.5 m/s; 125 Hz lifts the cap to about 29 m/s.
                time_step: 0.008,
                render_backend: if ray_trace {
                    blade_engine::config::RenderBackend::RayTracer
                } else {
                    blade_engine::config::RenderBackend::Rasterizer
                },
                gui_enabled: true,
            },
        );
        engine.set_gravity(0.0);
        engine.set_average_luminosity(0.45);
        engine.set_raster_config(blade_render::RasterConfig {
            clear_color: blade_graphics::TextureColor::OpaqueBlack,
            light_dir: planet::SUN_DIRECTION.into(),
            // Lambert is /π, so these are illuminance. The previous 4.2/0.07
            // pair left equatorial terrain at ~0.15 linear after Reinhard.
            // Dusk: a warmer, lower sun and a dim violet fill so emissive
            // nozzles, halos and lamp heads read against the ground.
            light_color: mint::Vector3 {
                x: 11.0,
                y: 7.0,
                z: 4.2,
            },
            ambient_color: mint::Vector3 {
                x: 0.42,
                y: 0.31,
                z: 0.40,
            },
            space_sky: true,
            // Blade #381 attaches `raster_shadow_fs` on wasm32/GLES so WebGL
            // can link the depth pass. Same map as native.
            directional_shadows: if env::var_os("REDLINE_NO_SHADOWS").is_some() {
                None
            } else {
                Some(blade_render::DirectionalShadowConfig {
                    resolution: 512,
                    distance: 52.0,
                    depth: 220.0,
                    strength: 0.72,
                    normal_bias: 0.07,
                    depth_bias: 0.08,
                })
            },
        });
        let active_map = cli.map.unwrap_or(menu::MapId::MarsClassic);
        set_circuit_sky(&mut engine, active_map);
        let (planet, planet_cfg, world_handles, trackside_life, spawn, race, boost_pads) =
            populate_world(&mut engine, &assets, active_map);

        let veh_config: config::Vehicle =
            ron::de::from_bytes(&read_asset_bytes(&assets.join("vehicle.ron")))
                .expect("unable to parse vehicle config");
        let menu_vehicle = menu::VehicleId::default();
        let kit = menu_vehicle.kit();
        let livery = livery_model(&veh_config, kit, 0);
        let vehicle = vehicle::spawn(&mut engine, &veh_config, spawn.clone(), kit, livery);
        let clear_ai = cli.script.is_some_and(|script| script.clears_ai());
        let ai_drivers = if clear_ai {
            Vec::new()
        } else {
            spawn_ai_drivers(&mut engine, &veh_config, &planet.track)
        };

        let dust = engine.create_particle_system("wheel-trail", &edge_dust::trail_effect());
        let edge_dust = engine.create_particle_system("edge-dust", &edge_dust::effect());
        let wind_dust = engine.create_particle_system("wind-dust", &edge_dust::wind_effect());
        if crate::look::look(active_map).cold_grey {
            for (system, effect) in [
                (dust, edge_dust::trail_effect()),
                (edge_dust, edge_dust::effect()),
                (wind_dust, edge_dust::wind_effect()),
            ] {
                if let Some(system) = engine.particle_system_mut(system) {
                    system.effect.particle.color =
                        edge_dust::color_for(effect.particle.color, true);
                }
            }
        }

        log::info!(
            "drivers ready: player + {} AI (script={:?}, menu={})",
            ai_drivers.len(),
            cli.script.map(|s| s.as_str()),
            in_menu
        );

        let spacing = track_spacing(&planet.track);
        let hud_lapper = ghost::Lapper::new(active_map.key(), spacing * planet.track.len() as f32);
        let mut ghost = ghost_session(cli.script.is_some(), cli.smoke_frames.is_some());
        if let Some(session) = ghost.as_mut() {
            session.begin(active_map.key(), spacing * planet.track.len() as f32);
        }
        let champ_store = championship::persists(
            cli.script.is_some(),
            cli.smoke_frames.is_some(),
            cli.championship,
        )
        .then(open_store)
        .flatten();
        let mut championship =
            championship::Session::new(champ_store, menu::MapId::MarsClassic.key());
        let champ_mode = cli.championship && cli.script.is_some() && cli.smoke_frames.is_none();
        if champ_mode {
            championship.start();
        }
        let ai_count = ai_drivers.len();
        let egui_context = egui::Context::default();
        let egui_viewport_id = egui_context.viewport_id();
        let egui_state =
            egui_winit::State::new(egui_context, egui_viewport_id, &window, None, None, None);

        Self {
            engine,
            last_physics_update: time::Instant::now(),
            feel_racers: Vec::new(),
            chase: feel::ChaseCam::default(),
            frame_dt: cli.frame_dt,
            is_paused: in_menu,
            race_overlay: None,
            window,
            egui_state,
            egui_viewport_id,
            vehicle,
            veh_config,
            ai_drivers,
            cam_config: cli.camera.map_or_else(
                config::Camera::default,
                |[azimuth, altitude, distance, height]| config::Camera {
                    azimuth,
                    altitude,
                    distance,
                    height,
                    ..config::Camera::default()
                },
            ),
            planet,
            planet_cfg,
            race,
            race_stats: race_stats::RaceStats::default(),
            track_spacing: spacing,
            boost_pads,
            spawn,
            world_handles,
            trackside_life,
            in_menu,
            menu_vehicle,
            menu_map: active_map,
            active_map,
            controller: control::PlayerController::default(),
            throttle_forward: false,
            throttle_reverse: false,
            steer_left: false,
            steer_right: false,
            dust,
            edge_dust,
            wind_dust,
            dust_ledger: edge_dust::Ledger::default(),
            trail_ledger: edge_dust::Ledger::new(edge_dust::TRAIL_POOL, edge_dust::TRAIL_LIFE_MAX),
            wind_ledger: edge_dust::Ledger::new(edge_dust::WIND_POOL, edge_dust::WIND_LIFE_MAX),
            step_index: 0,
            speed_surge: speed_fx::Surge::default(),
            dust_bursts: Vec::new(),
            edge_bursts: Vec::new(),
            decoration_lights: Vec::new(),
            smoke_frames_left: cli.smoke_frames,
            frame_index: 0,
            script: cli.script,
            recorder: cli
                .record_path
                .map(|path| trace::Recorder::new(path, cli.script.unwrap_or(trace::Script::Lap))),
            record_seconds: cli.seconds,
            sim_time: 0.0,
            physics_accum: 0.0,
            recovered_this_step: 0,
            start_countdown: wants_lights(cli.script, cli.smoke_frames)
                .then(countdown::StartCountdown::new),
            lap_callout: None,
            callout_stack: crate::callout_stack::CalloutStack::default(),
            race_results: None,
            pending_results: None,
            launch: wants_lights(cli.script, cli.smoke_frames)
                .then(|| launch::Start::new(ai_count, 0)),
            gap_timer: split::GapTimer::default(),
            hud_lapper,
            race_seed: 0,
            freeze_at: cli.freeze_at,
            frame_ms: Vec::new(),
            audio: audio::Output::start(),
            audio_cues: audio::CueTracker::new(),
            ghost,
            ghost_object: None,
            championship,
            champ_mode,
        }
    }

    fn build_world(&mut self, map: menu::MapId) {
        for handle in self.world_handles.drain(..) {
            self.engine.remove_object(handle);
        }
        let assets = assets_dir();
        let (planet, planet_cfg, world_handles, trackside_life, spawn, race, boost_pads) =
            populate_world(&mut self.engine, &assets, map);
        self.boost_pads = boost_pads;
        self.planet = planet;
        self.planet_cfg = planet_cfg;
        self.world_handles = world_handles;
        self.trackside_life = trackside_life;
        self.spawn = spawn;
        self.race = race;
        self.track_spacing = track_spacing(&self.planet.track);
        let previous = self.active_map;
        self.active_map = map;
        // TODO: The old sky texture leaks (about one per menu switch) until Blade
        // gets an API to re-bind or update an existing environment texture.
        set_circuit_sky(&mut self.engine, map);
        let cold = crate::look::look(map).cold_grey;
        if cold != crate::look::look(previous).cold_grey {
            for (system, effect) in [
                (self.dust, edge_dust::trail_effect()),
                (self.edge_dust, edge_dust::effect()),
                (self.wind_dust, edge_dust::wind_effect()),
            ] {
                if let Some(system) = self.engine.particle_system_mut(system) {
                    system.effect.particle.color =
                        edge_dust::color_for(effect.particle.color, cold);
                }
            }
        }
        self.chase.cut();
    }

    fn open_menu(&mut self) {
        self.in_menu = true;
        self.race_overlay = None;
        self.is_paused = true;
        self.start_countdown = None;
        self.lap_callout = None;
        self.callout_stack = Default::default();
        self.race_results = None;
        self.throttle_forward = false;
        self.throttle_reverse = false;
        self.steer_left = false;
        self.steer_right = false;
    }

    fn start_race(&mut self) {
        self.vehicle.despawn(&mut self.engine);
        for driver in self.ai_drivers.drain(..) {
            driver.vehicle.despawn(&mut self.engine);
        }
        if self.menu_map != self.active_map {
            self.build_world(self.menu_map);
        }
        self.spawn = vehicle::Vehicle::spawn_pose(&self.planet.track, vehicle::SPAWN_HOVER);
        self.vehicle = vehicle::spawn(
            &mut self.engine,
            &self.veh_config,
            self.spawn.clone(),
            self.menu_vehicle.kit(),
            livery_model(&self.veh_config, self.menu_vehicle.kit(), 0),
        );
        let clear_ai = self.script.is_some_and(|script| script.clears_ai());
        if !clear_ai {
            self.ai_drivers =
                spawn_ai_drivers(&mut self.engine, &self.veh_config, &self.planet.track);
        }
        self.race.reset();
        self.race_stats.reset();
        self.chase.cut();
        self.in_menu = false;
        self.is_paused = false;
        self.race_overlay = None;
        self.throttle_forward = false;
        self.throttle_reverse = false;
        self.steer_left = false;
        self.steer_right = false;
        self.controller = control::PlayerController::default();
        self.lap_callout = None;
        self.callout_stack = Default::default();
        self.race_results = None;
        self.pending_results = None;
        self.gap_timer.reset();
        self.race_seed = self.race_seed.wrapping_add(1);
        let lights = wants_lights(self.script, self.smoke_frames_left);
        self.start_countdown = lights.then(countdown::StartCountdown::new);
        self.launch = lights.then(|| launch::Start::new(self.ai_drivers.len(), self.race_seed));
        self.audio_cues.reset();
        let lap_len = self.track_spacing * self.planet.track.len() as f32;
        if let Some(session) = self.ghost.as_mut() {
            session.begin(self.active_map.key(), lap_len);
        } else {
            self.hud_lapper = ghost::Lapper::new(self.active_map.key(), lap_len);
        }
        self.window.set_title(&format!(
            "Redline — {} / {}",
            self.menu_vehicle.label(),
            self.active_map.label()
        ));
    }

    fn update_time(&mut self) {
        let wall = self
            .frame_dt
            .unwrap_or_else(|| self.last_physics_update.elapsed().as_secs_f32());
        self.last_physics_update = time::Instant::now();
        if self.is_paused || self.frozen() {
            return;
        }
        self.physics_accum = (self.physics_accum + wall).min(0.35);
        // Scripts may run dozens of steps per redraw so a 30s lap finishes in
        // seconds of wall time under software raster. Playable caps catch-up
        // to avoid a death spiral when a frame is slow.
        let max_steps = if self.script.is_some() { 80 } else { 5 };
        let mut steps = 0u32;
        let physics_started = time::Instant::now();
        while self.physics_accum >= PHYSICS_DT && steps < max_steps {
            if self.script_finished() || self.frozen() {
                break;
            }
            self.physics_accum -= PHYSICS_DT;
            self.step_physics(PHYSICS_DT);
            self.observe_feel(PHYSICS_DT);
            steps += 1;
        }
        if self.script.is_none() && steps >= max_steps {
            self.physics_accum = 0.0;
        }
        let physics_ms = physics_started.elapsed().as_secs_f32() * 1e3;
        if cfg!(debug_assertions) && self.frame_index.is_multiple_of(20) {
            log::debug!(
                "physics {:.1}ms ({} x {:.0}ms steps, accum leftover {:.1}ms)",
                physics_ms,
                steps,
                PHYSICS_DT * 1e3,
                self.physics_accum * 1e3
            );
        }
    }

    /// Blend factor between the last two fixed steps for this frame.
    fn render_alpha(&self) -> f32 {
        if self.frozen() {
            1.0
        } else {
            (self.physics_accum / PHYSICS_DT).clamp(0.0, 1.0)
        }
    }

    /// Read-only: record this step's poses for interpolation, tilt and camera.
    fn observe_feel(&mut self, dt: f32) {
        let vehicles: Vec<&vehicle::Vehicle> = std::iter::once(&self.vehicle)
            .chain(self.ai_drivers.iter().map(|d| &d.vehicle))
            .collect();
        let stale = self.feel_racers.len() != vehicles.len()
            || !self
                .feel_racers
                .iter()
                .zip(&vehicles)
                .all(|(r, v)| r.matches(v));
        if stale {
            self.feel_racers = vehicles
                .iter()
                .map(|v| feel::Racer::new(&self.engine, v))
                .collect();
            self.chase.cut();
        }
        for (racer, vehicle) in self.feel_racers.iter_mut().zip(&vehicles) {
            racer.observe(&self.engine, vehicle, dt);
        }
        let boost = self.vehicle.boost_intensity().max(self.launch_thrust());
        self.speed_surge.step(boost, dt);
        let player = &self.feel_racers[0];
        if player.snapped {
            self.chase.cut();
        }
        let (velocity, _) = self.engine.get_velocity(self.vehicle.body_handle);
        let input = feel::CamInput {
            chassis: player.chassis(),
            velocity: velocity.into(),
            boost,
            accel: player.tilt.sample(1.0),
            config: &self.cam_config,
        };
        self.chase.step(&input, dt);
    }

    /// Pose every visual proxy at the render instant (never touches the sim).
    fn apply_feel(&mut self) {
        if self.chase.sample(1.0).is_none() || self.feel_racers.is_empty() {
            self.observe_feel(0.0);
        }
        let alpha = self.render_alpha();
        let vehicles =
            std::iter::once(&self.vehicle).chain(self.ai_drivers.iter().map(|d| &d.vehicle));
        for (racer, vehicle) in self.feel_racers.iter().zip(vehicles) {
            if racer.matches(vehicle) {
                racer.apply(&mut self.engine, vehicle, alpha);
            }
        }
        self.trackside_life
            .animate(&mut self.engine, self.sim_time + alpha * PHYSICS_DT);
    }

    fn step_physics(&mut self, dt: f32) {
        self.sim_time += dt;
        let countdown_done = self
            .start_countdown
            .as_mut()
            .is_some_and(|lights| lights.tick(dt));
        if countdown_done {
            self.start_countdown = None;
        }
        if let (Some(lights), Some(start)) = (self.start_countdown.as_ref(), self.launch.as_mut()) {
            let t = lights.since_go();
            // The scripted driver squeezes the throttle just before GO.
            let held = match self.script {
                Some(_) => t >= -launch::SCRIPT_LEAD,
                None => self.throttle_forward,
            };
            start.observe(t, held);
        }
        let drive_locked = self
            .start_countdown
            .as_ref()
            .is_some_and(|c| c.controls_locked());
        if drive_locked {
            // Hold on the grid: gravity/stability still settle the craft, but
            // player + AI drive stay frozen until GO.
            // Grid is on-ribbon; pass 0 so grip bonus applies without arming boost.
            self.vehicle.drive(&mut self.engine, 0.0, 0.0, 0.0, &[], dt);
            self.vehicle
                .apply_gravity(&mut self.engine, self.planet_cfg.gravity, dt);
            self.vehicle.apply_stability(&mut self.engine, dt);
            for driver in self.ai_drivers.iter_mut() {
                driver
                    .vehicle
                    .drive(&mut self.engine, 0.0, 0.0, 0.0, &[], dt);
                driver
                    .vehicle
                    .apply_gravity(&mut self.engine, self.planet_cfg.gravity, dt);
                driver.vehicle.apply_stability(&mut self.engine, dt);
            }
        } else {
            self.update_vehicle_controls(dt);
            self.vehicle
                .apply_gravity(&mut self.engine, self.planet_cfg.gravity, dt);
            self.vehicle.apply_stability(&mut self.engine, dt);
            let track = &self.planet.track;
            let field: Vec<ai::Racer> = std::iter::once(&self.vehicle)
                .chain(self.ai_drivers.iter().map(|d| &d.vehicle))
                .map(|vehicle| ai::Racer::observe(vehicle, &self.engine, track))
                .collect();
            let course = ai::Course {
                track,
                track_width: self.planet.track_width,
                spacing: self.track_spacing,
                pads: &self.boost_pads,
                gravity: self.planet_cfg.gravity,
                pack_mean: (self.ai_drivers.len() > 1).then(|| {
                    self.ai_drivers.iter().map(|d| d.distance()).sum::<f32>()
                        / self.ai_drivers.len() as f32
                }),
            };
            for driver in self.ai_drivers.iter_mut() {
                let recovered = driver.update(&mut self.engine, &course, &field, dt);
                if recovered {
                    self.race_stats.record_recovery(true);
                }
            }
            self.apply_launch(dt);
        }
        self.engine.update(dt);
        self.apply_vehicle_bumps();
        self.recovered_this_step = u8::from(self.vehicle.recover_if_needed(
            &mut self.engine,
            &self.planet.track,
            self.planet.track_width,
            vehicle::SPAWN_HOVER,
            self.controller.throttle().abs() > 0.15,
            dt,
        ));
        if self.recovered_this_step != 0 {
            // Stuck/flip recovery teleports like respawn: cut the camera too.
            self.chase.cut();
        }
        let (pose, linear, angular, forward_speed, lateral_speed) =
            self.vehicle.motion(&self.engine);
        if !drive_locked {
            if let Some(event) = self.race.update(pose.position, dt) {
                self.on_race_event(event);
            }
            for driver in self.ai_drivers.iter_mut() {
                let ai_pose = driver.vehicle.pose(&self.engine);
                let _ = driver.race.update(ai_pose.position, dt);
            }
            if self.recovered_this_step != 0 {
                self.race_stats.record_recovery(false);
            }
            self.observe_race_stats(dt);
            self.tick_ghost(dt);
        }
        if self
            .lap_callout
            .as_mut()
            .is_some_and(|banner| banner.tick(dt))
        {
            let was_finish = matches!(
                self.lap_callout.as_ref().map(|b| b.kind()),
                Some(lap_callout::CalloutKind::Finish)
            );
            self.lap_callout = None;
            // Scripts/smoke must not block on the results board.
            if was_finish
                && (self.script.is_none() || self.champ_mode)
                && self.smoke_frames_left.is_none()
            {
                self.race_results = self
                    .pending_results
                    .take()
                    .or_else(|| Some(self.capture_results()));
            }
        }
        if self
            .race_results
            .as_mut()
            .is_some_and(|board| board.tick(dt))
        {
            self.race_results = None;
            self.open_menu();
        }
        self.emit_edge_dust();
        self.emit_dust();
        self.emit_wind_dust();
        self.listen(drive_locked);
        self.sync_callout_stack();
        if !drive_locked {
            self.record_sample(&pose, linear, angular, forward_speed, lateral_speed);
        }
    }

    /// Turn this step's race state into audio cues (read-only for the sim).
    fn listen(&mut self, drive_locked: bool) {
        let heard = audio::Heard {
            countdown: self.start_countdown.as_ref().and_then(|c| c.label()),
            pad_hits: self.vehicle.pad_hits(),
            launch: self.launch.as_ref().and_then(|s| s.banner()),
            rejoin_boost: if drive_locked {
                0.0
            } else {
                self.vehicle.ribbon_boost_intensity()
            },
        };
        let (audio, sim_time) = (&self.audio, self.sim_time);
        self.audio_cues.observe(&heard, |cue| {
            log::debug!("audio cue {cue:?} at sim={sim_time:.2}s");
            audio.send(audio::Command::Play(cue));
        });
    }

    /// Engine note for this frame; muted in the menu and while paused.
    fn update_engine_audio(&self) {
        let (hz, gain) = if self.in_menu || self.is_paused {
            (audio::ENGINE_IDLE_HZ, 0.0)
        } else {
            let (lin, _) = self.engine.get_velocity(self.vehicle.body_handle);
            let speed = glam::Vec3::from(lin).length();
            let boost = self.vehicle.boost_intensity().max(self.launch_thrust());
            (
                audio::engine_pitch(speed, boost),
                audio::engine_gain(speed, self.controller.throttle()),
            )
        };
        self.audio.send(audio::Command::Engine { hz, gain });
    }

    /// Launch thrust (or jump-start wheelspin drag) along each craft's heading.
    fn apply_launch(&mut self, dt: f32) {
        let Some(start) = self.launch.as_mut() else {
            return;
        };
        let (lin, _) = self.engine.get_velocity(self.vehicle.body_handle);
        let accels = start.tick(dt, glam::Vec3::from(lin).length());
        for (id, accel) in accels.into_iter().enumerate() {
            if accel == 0.0 || id > self.ai_drivers.len() {
                continue;
            }
            let vehicle = if id == 0 {
                &self.vehicle
            } else {
                &self.ai_drivers[id - 1].vehicle
            };
            let pose = vehicle.pose(&self.engine);
            let up = pose.position.normalize_or_zero();
            let forward = (pose.orientation * glam::Vec3::Z)
                .reject_from(up)
                .normalize_or_zero();
            let (lin, _) = self.engine.get_velocity(vehicle.body_handle);
            // Wheelspin only robs speed the craft has; it never pushes backwards.
            if accel < 0.0 && glam::Vec3::from(lin).dot(forward) < 0.5 {
                continue;
            }
            let (handle, mass) = (vehicle.body_handle, vehicle.body_mass);
            self.engine
                .apply_linear_impulse(handle, (forward * mass * accel * dt.min(0.05)).into());
        }
    }

    /// Launch thrust left on the player's craft, 0..1 (camera / HUD FX).
    fn launch_thrust(&self) -> f32 {
        self.launch.as_ref().map_or(0.0, |s| s.player_thrust())
    }

    /// One-line launch summary for the end-of-race log.
    pub(crate) fn launch_summary(&self) -> String {
        let Some(start) = self.launch.as_ref() else {
            return "Launch: no start lights".to_string();
        };
        let secs = |v: Option<f32>| v.map_or("-".to_string(), |t| format!("{t:+.2}s"));
        let name = |r: &Option<launch::Rating>| r.map_or("-", |r| r.label());
        let ai: Vec<_> = start.ratings[1..].iter().map(name).collect();
        let margin = self.pending_results.as_ref().and_then(|b| b.margin());
        format!(
            "Launch: player={} hold={} est_gain={} ai=[{}] split_at_finish={}",
            name(&start.ratings[0]),
            secs(start.player_start),
            secs(start.player_gain),
            ai.join(", "),
            margin.map_or("-".to_string(), |m| format!(
                "{} {}",
                m.text(),
                m.reference()
            )),
        )
    }

    fn on_race_event(&mut self, event: race::RaceEvent) {
        // Visual only — never gates controls or scripts.
        match event {
            race::RaceEvent::Finished { .. } => {
                self.lap_callout = Some(lap_callout::LapCallout::finish());
                // Classify at the line, before the field drives on.
                self.pending_results = Some(self.capture_results());
                if let Some(session) = self.ghost.as_mut() {
                    session.commit();
                }
                if self.champ_mode {
                    self.score_championship();
                }
            }
            race::RaceEvent::LapComplete {
                lap_time,
                entering_final,
            } => {
                self.lap_callout = Some(if entering_final {
                    lap_callout::LapCallout::final_lap(lap_time)
                } else {
                    lap_callout::LapCallout::lap_complete(lap_time)
                });
            }
            race::RaceEvent::SectorComplete {
                sector_time,
                is_best,
            } => {
                // Light gate flash only on a new best; never stomps lap banners.
                if is_best && self.lap_callout.is_none() {
                    self.lap_callout = Some(lap_callout::LapCallout::sector_best(sector_time));
                }
            }
        }
    }

    /// Regolith wakes behind every craft's rear wheels, capped by a ledger
    /// and gated on the fixed-step counter (no RNG, sim state untouched).
    fn emit_dust(&mut self) {
        let craft =
            std::iter::once(&self.vehicle).chain(self.ai_drivers.iter().map(|d| &d.vehicle));
        self.dust_bursts.clear();
        for (id, vehicle) in craft.enumerate() {
            if !edge_dust::trail_gate(self.step_index, id) {
                continue;
            }
            let (pose, linear, _, _, lateral_speed) = vehicle.motion(&self.engine);
            let want = edge_dust::trail(linear.length(), lateral_speed);
            if want == 0 {
                continue;
            }
            let up = pose.position.normalize_or_zero();
            let inverse = pose.orientation.inverse();
            for wheel in vehicle.wheels.iter() {
                let at = glam::Vec3::from(self.engine.get_object_position(wheel.object));
                // Body +Z is forward; only the rear axle digs up a wake.
                if (inverse * (at - pose.position)).z < 0.0 {
                    self.dust_bursts
                        .push((want, at - up * (vehicle.wheel_radius() * 0.7)));
                }
            }
        }
        for &(want, at) in &self.dust_bursts {
            let granted = self.trail_ledger.reserve(self.sim_time, want);
            if granted > 0 {
                self.engine.particle_burst(self.dust, granted, at.into());
            }
        }
        let up = self.vehicle.pose(&self.engine).position.normalize_or_zero();
        if let Some(system) = self.engine.particle_system_mut(self.dust) {
            system.axis = up.into();
        }
    }

    /// Rust plumes for every craft running the ribbon edge or scrubbing.
    fn emit_edge_dust(&mut self) {
        self.step_index = self.step_index.wrapping_add(1);
        let player_up = self.vehicle.pose(&self.engine).position.normalize_or_zero();
        let craft =
            std::iter::once(&self.vehicle).chain(self.ai_drivers.iter().map(|d| &d.vehicle));
        self.edge_bursts.clear();
        for (id, vehicle) in craft.enumerate() {
            if !edge_dust::gate(self.step_index, id) {
                continue;
            }
            let (pose, linear, _, forward_speed, lateral_speed) = vehicle.motion(&self.engine);
            let query = planet::query_track(pose.position, &self.planet.track);
            let off = planet::off_track_distance(&query, self.planet.track_width);
            let want = edge_dust::plume(off, lateral_speed, linear.length());
            if want == 0 {
                continue;
            }
            let up = pose.position.normalize_or_zero();
            let back = pose.orientation * glam::Vec3::Z * forward_speed.signum();
            // Behind the craft, on the outside of the ribbon.
            let outward = query.side * query.lateral.signum() * 0.6;
            self.edge_bursts
                .push((want, pose.position - up * 0.35 - back * 1.1 + outward));
        }
        for &(want, at) in &self.edge_bursts {
            let granted = self.dust_ledger.reserve(self.sim_time, want);
            if granted > 0 {
                self.engine
                    .particle_burst(self.edge_dust, granted, at.into());
            }
        }
        if let Some(system) = self.engine.particle_system_mut(self.edge_dust) {
            system.axis = player_up.into();
        }
    }

    fn emit_wind_dust(&mut self) {
        if !edge_dust::wind_gate(self.step_index) {
            return;
        }
        let granted = self.wind_ledger.reserve(self.sim_time, 3);
        if granted == 0 {
            return;
        }
        let pose = self.vehicle.pose(&self.engine);
        let track = &self.planet.track;
        let (index, _) = planet::track_progress(pose.position, track);
        let k = self.step_index as usize / 6;
        // One spread burst per gate; successive bursts cover the ribbon width.
        let sample = track[(index + (k * 5) % 11) % track.len()];
        let up = sample.normal;
        let side = up.cross(sample.tangent).normalize_or_zero();
        let lateral = (((k * 3) % 7) as f32 / 6.0 - 0.5) * self.planet.track_width;
        let dir = (sample.position + side * lateral).normalize_or_zero();
        let height = 0.75 + 0.12 * (k % 3) as f32;
        let at = dir * (sample.position.length() + height);
        let lean = ((k % 5) as f32 - 2.0) * 0.25;
        let wind = (side + sample.tangent * lean)
            .reject_from(up)
            .normalize_or_zero();
        if let Some(system) = self.engine.particle_system_mut(self.wind_dust) {
            system.axis = wind.into();
            system.effect.particle.color = edge_dust::color_for(
                edge_dust::wind_color(up),
                crate::look::look(self.active_map).cold_grey,
            );
        }
        self.engine
            .particle_burst(self.wind_dust, granted, at.into());
    }

    fn update_vehicle_controls(&mut self, dt: f32) {
        let pose = self.vehicle.pose(&self.engine);
        let (linear, _) = self.engine.get_velocity(self.vehicle.body_handle);
        let speed = glam::Vec3::from(linear).length();
        let query = planet::query_track(pose.position, &self.planet.track);
        let off_track = planet::off_track_distance(&query, self.planet.track_width);
        let heading = trace::look_ahead_heading(&pose, &self.planet.track, speed, true);
        let command = if let Some(script) = self.script {
            let (throttle, steer) = script.analog(self.sim_time, heading, off_track);
            self.controller.analog_command(throttle, steer, speed, dt)
        } else {
            self.controller.update(
                control::Input {
                    throttle_forward: self.throttle_forward,
                    throttle_reverse: self.throttle_reverse,
                    steer_left: self.steer_left,
                    steer_right: self.steer_right,
                },
                speed,
                dt,
            )
        };
        self.vehicle.drive(
            &mut self.engine,
            command.target_speed,
            command.steering_angle,
            off_track,
            &self.boost_pads,
            dt,
        );
    }

    fn record_sample(
        &mut self,
        pose: &Isometry,
        linear: glam::Vec3,
        angular: glam::Vec3,
        forward_speed: f32,
        lateral_speed: f32,
    ) {
        let ribbon_boost = self.vehicle.ribbon_boost_intensity();
        let pad_boost = self.vehicle.pad_boost_intensity();
        let Some(recorder) = self.recorder.as_mut() else {
            return;
        };
        let up = pose.position.normalize_or_zero();
        let query = planet::query_track(pose.position, &self.planet.track);
        let (_idx, progress) = planet::track_progress(pose.position, &self.planet.track);
        recorder.push(trace::Sample {
            t: self.sim_time,
            throttle: self.controller.throttle(),
            steer: self.controller.steering(),
            position: pose.position,
            speed: linear.length(),
            forward_speed,
            lateral_speed,
            yaw_rate: angular.dot(up),
            upright: (pose.orientation * glam::Vec3::Y).dot(up),
            off_track: planet::off_track_distance(&query, self.planet.track_width),
            heading_error: trace::look_ahead_heading(
                pose,
                &self.planet.track,
                linear.length(),
                true,
            ),
            track_progress: progress,
            checkpoint: self.race.next_checkpoint as u32,
            lap: self.race.lap,
            recovered: self.recovered_this_step,
            ribbon_boost,
            pad_boost,
        });
    }

    fn update_local_lights(&mut self, eye: glam::Vec3) {
        if self.decoration_lights.is_empty() {
            let off = blade_render::LocalLight {
                intensity: 0.0,
                range: 1.0,
                ..Default::default()
            };
            for _ in 0..blade_render::MAX_LOCAL_LIGHTS {
                self.decoration_lights.push(self.engine.add_light(off));
            }
        }
        let mut ranked = self
            .planet
            .decorations
            .iter()
            .filter_map(|deco| {
                let color = deco.glow?;
                let delta = deco.position - eye;
                let dist2 = delta.length_squared().max(4.0);
                let intensity = color[0].max(color[1]).max(color[2]);
                Some((
                    intensity / dist2,
                    blade_render::LocalLight {
                        position: deco.position.into(),
                        color: mint::Vector3 {
                            x: color[0],
                            y: color[1],
                            z: color[2],
                        },
                        intensity: intensity.max(0.05),
                        range: 11.0 + deco.scale * 0.65,
                        angular: blade_render::LightAngularProfile::Omnidirectional,
                    },
                ))
            })
            .collect::<Vec<_>>();
        ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut lights: Vec<_> = ranked
            .into_iter()
            .take(blade_render::MAX_LOCAL_LIGHTS)
            .map(|(_, light)| light)
            .collect();
        while lights.len() < self.decoration_lights.len() {
            lights.push(blade_render::LocalLight {
                intensity: 0.0,
                range: 1.0,
                ..Default::default()
            });
        }
        for (handle, light) in self.decoration_lights.iter().copied().zip(lights) {
            self.engine.set_light(handle, light);
        }
    }

    fn apply_vehicle_bumps(&mut self) {
        let mut owner = HashMap::new();
        for handle in self.vehicle.bump_handles() {
            owner.insert(handle, 0usize);
        }
        for (index, driver) in self.ai_drivers.iter().enumerate() {
            for handle in driver.vehicle.bump_handles() {
                owner.insert(handle, index + 1);
            }
        }
        let mut pairs = HashSet::new();
        for contact in self.engine.drain_contacts() {
            let Some(&a) = owner.get(&contact.object_a) else {
                continue;
            };
            let Some(&b) = owner.get(&contact.object_b) else {
                continue;
            };
            if a != b {
                pairs.insert(if a < b { (a, b) } else { (b, a) });
            }
        }
        self.race_stats.observe_contacts(&pairs);
        for (a, b) in pairs {
            let (handle_a, pos_a, mass_a, recoil_a) = self.bump_state(a);
            let (handle_b, pos_b, mass_b, recoil_b) = self.bump_state(b);
            let up = ((pos_a + pos_b) * 0.5).normalize_or_zero();
            let lateral = (pos_b - pos_a).reject_from(up);
            if lateral.length_squared() > 1e-5 {
                let dir = lateral.normalize();
                if recoil_a <= 0.08 {
                    self.engine
                        .apply_linear_impulse(handle_a, (-dir * mass_a * 8.0).into());
                    self.engine.wake_up(handle_a);
                }
                if recoil_b <= 0.08 {
                    self.engine
                        .apply_linear_impulse(handle_b, (dir * mass_b * 8.0).into());
                    self.engine.wake_up(handle_b);
                }
            }
            self.vehicle_mut(a).register_bump();
            self.vehicle_mut(b).register_bump();
        }
    }

    fn observe_race_stats(&mut self, dt: f32) {
        let track = &self.planet.track;
        let width = self.planet.track_width;
        let entry = |vehicle: &vehicle::Vehicle, is_ai: bool| {
            let query = planet::query_track(vehicle.pose(&self.engine).position, track);
            race_stats::Entry {
                sample: query.index,
                is_ai,
                off_track: planet::off_track_distance(&query, width),
            }
        };
        let entries: Vec<_> = std::iter::once(entry(&self.vehicle, false))
            .chain(self.ai_drivers.iter().map(|d| entry(&d.vehicle, true)))
            .collect();
        self.race_stats
            .observe(&entries, track.len(), self.track_spacing);
        self.gap_timer.observe(self.race_stats.distances(), dt);
    }

    /// Record the player's lap on the ribbon odometer (read-only for the sim).
    fn tick_ghost(&mut self, dt: f32) {
        let Some(session) = self.ghost.as_mut() else {
            // Reuse the distance already measured for the race stats.
            // Only timing and distance are read back; the pose is not replayed.
            let d = self.race_stats.distances().first().copied().unwrap_or(0.0);
            self.hud_lapper.tick(
                d,
                (glam::Vec3::ZERO, glam::Quat::IDENTITY, false),
                !self.race.finished,
                dt,
            );
            return;
        };
        let pose = self.vehicle.pose(&self.engine);
        let query = planet::query_track(pose.position, &self.planet.track);
        let along = (pose.position - query.sample.position).dot(query.tangent);
        let odometer = self.race_stats.distances().first().copied().unwrap_or(0.0) + along;
        let boost = self.vehicle.boost_intensity() > 0.05;
        let racing = !self.race.finished;
        let lap = (pose.position, pose.orientation, boost);
        // Laps finish at the line, just after the FINISH gate: commit the last one too.
        if session.lapper.tick(odometer, lap, racing, dt).is_some() && !racing {
            session.commit();
        }
    }

    /// Seconds behind (+) / ahead of (−) this race's best lap at the player's spot.
    fn ghost_split(&self) -> Option<f32> {
        let lapper = match self.ghost.as_ref() {
            Some(session) => &session.lapper,
            None => &self.hud_lapper,
        };
        if self.in_menu || !lapper.running() {
            return None;
        }
        lapper.best.as_ref()?.split(lapper.clock(), lapper.s())
    }

    /// Move the hologram to the ghost's pose this lap; parked inside the planet otherwise.
    fn place_ghost(&mut self) {
        let Some(session) = self.ghost.as_ref() else {
            return;
        };
        let pose = session
            .playing
            .as_ref()
            .filter(|_| !self.in_menu && session.lapper.running())
            .and_then(|g| {
                g.pose(session.lapper.clock() - (1.0 - self.render_alpha()) * PHYSICS_DT)
            });
        if pose.is_some() && self.ghost_object.is_none() {
            let assets = assets_dir();
            let Some(model) = ghost::write_model(&assets.join("generated")) else {
                if let Some(session) = self.ghost.take() {
                    self.hud_lapper = session.lapper;
                }
                return;
            };
            let object = blade_engine::config::Object {
                name: "ghost".to_string(),
                visuals: vec![blade_engine::config::Visual {
                    model: relative_model(&assets, &model),
                    ..Default::default()
                }],
                // Visual only: no collider, so nothing can touch it.
                colliders: Vec::new(),
                additional_mass: None,
            };
            let handle = self.engine.add_object(
                &object,
                blade_engine::Transform::default(),
                blade_engine::DynamicInput::Empty,
            );
            let glow = self
                .engine
                .create_particle_system("ghost-glow", &ghost::glow_effect());
            self.ghost_object = Some((handle, glow));
        }
        let Some((handle, glow_system)) = self.ghost_object else {
            return;
        };
        if let Some((at, rot, _)) = pose.filter(|_| !self.is_paused) {
            self.engine
                .particle_burst(glow_system, 3, (at + rot * glam::Vec3::Z * 0.2).into());
        }
        let (position, orientation, boost) =
            pose.unwrap_or((glam::Vec3::ZERO, glam::Quat::IDENTITY, false));
        let glow = if boost { 1.6 } else { 1.0 };
        self.engine.set_color_tint(handle, [glow, glow, glow, 1.0]);
        self.engine.teleport_object(
            handle,
            blade_engine::Transform {
                position: position.into(),
                orientation: orientation.into(),
            },
        );
    }

    /// One-line pack summary for the end-of-race log.
    pub(crate) fn race_stats_summary(&self) -> String {
        let stats = &self.race_stats;
        let ai_pad_hits: u32 = self.ai_drivers.iter().map(|d| d.vehicle.pad_hits()).sum();
        let ai_pads_passed: u32 = self.ai_drivers.iter().map(|d| d.pads_passed()).sum();
        let ai_distance: f32 = self.ai_drivers.iter().map(|d| d.distance()).sum();
        let order = stats
            .order()
            .iter()
            .map(|&id| {
                if id == 0 {
                    "P".to_string()
                } else {
                    format!("AI{id}")
                }
            })
            .collect::<Vec<_>>()
            .join(">");
        let tally = self
            .ai_drivers
            .iter()
            .fold(racecraft::Tally::default(), |mut sum, d| {
                let t = d.tally();
                sum.passes_committed += t.passes_committed;
                sum.passes_completed += t.passes_completed;
                sum.passes_aborted += t.passes_aborted;
                sum.defends += t.defends;
                sum
            });
        format!(
            "Race stats: ai_overtakes={} position_changes={} ai_pad_hits={} ai_pads_passed={} ai_distance={:.0}m contacts={} \
             ai_off_ribbon={} ai_recoveries={} player_off_ribbon={} player_recoveries={} \
             spread={:.1}m order={} ai_passes(committed/completed/aborted)={}/{}/{} ai_defends={}",
            stats.ai_overtakes,
            stats.position_changes,
            ai_pad_hits,
            ai_pads_passed,
            ai_distance,
            stats.contacts,
            stats.ai_off_ribbon,
            stats.ai_recoveries,
            stats.player_off_ribbon,
            stats.player_recoveries,
            stats.spread(),
            order,
            tally.passes_committed,
            tally.passes_completed,
            tally.passes_aborted,
            tally.defends,
        )
    }

    fn bump_state(&self, id: usize) -> (blade_engine::ObjectHandle, glam::Vec3, f32, f32) {
        let vehicle = if id == 0 {
            &self.vehicle
        } else {
            &self.ai_drivers[id - 1].vehicle
        };
        (
            vehicle.body_handle,
            vehicle.pose(&self.engine).position,
            vehicle.body_mass,
            vehicle.recoil_time(),
        )
    }

    fn vehicle_mut(&mut self, id: usize) -> &mut vehicle::Vehicle {
        if id == 0 {
            &mut self.vehicle
        } else {
            &mut self.ai_drivers[id - 1].vehicle
        }
    }

    fn field_size(&self) -> usize {
        1 + self.ai_drivers.len()
    }

    fn live_place(&self) -> usize {
        let player_pose = self.vehicle.pose(&self.engine);
        let (_, player_frac) = planet::track_progress(player_pose.position, &self.planet.track);
        let player_score = self.race.progress_score(player_frac);
        let opponent_scores = self.ai_drivers.iter().map(|driver| {
            let pose = driver.vehicle.pose(&self.engine);
            let (_, frac) = planet::track_progress(pose.position, &self.planet.track);
            driver.race.progress_score(frac)
        });
        race::player_place(player_score, opponent_scores)
    }

    fn capture_results(&self) -> results::RaceResults {
        results::RaceResults::new(
            self.live_place(),
            self.field_size(),
            self.race.time,
            self.race.best_lap,
            self.race.last_lap_time,
        )
        .with_field(
            self.launch.as_ref().and_then(|s| s.ratings[0]),
            self.gap_timer
                .standings()
                .into_iter()
                .map(|(racer, gap)| results::Standing { racer, gap })
                .collect(),
        )
    }

    /// Award championship points from the classification taken at the line.
    fn score_championship(&mut self) {
        let best_lap = |racer: usize| match racer {
            0 => self.race.best_lap,
            id => self.ai_drivers.get(id - 1).and_then(|d| d.race.best_lap),
        };
        let mut order: Vec<(usize, Option<f32>)> = self
            .pending_results
            .iter()
            .flat_map(|board| board.standings.iter())
            .map(|row| (row.racer, best_lap(row.racer)))
            .collect();
        if order.is_empty() {
            order.push((0, best_lap(0)));
        }
        self.championship.record(&order);
        log::info!("{}", self.championship.summary());
    }

    /// Results-board Rematch: in a championship, the next race (or a new
    /// championship once all three are run).
    fn rematch(&mut self) {
        if self.champ_mode {
            self.championship.start();
        }
        self.start_race();
    }

    /// Menu Championship: start or resume on Mars, the flagship circuit.
    fn start_championship(&mut self) {
        self.championship.start();
        self.champ_mode = true;
        self.menu_map = menu::MapId::MarsClassic;
        self.start_race();
    }

    fn frozen(&self) -> bool {
        self.freeze_at.is_some_and(|t| self.sim_time >= t)
    }

    /// One-line CPU frame-time summary for the end-of-script log.
    pub(crate) fn frame_summary(&self) -> String {
        let stats = |pick: fn(&(f32, f32)) -> f32| {
            let mut sorted: Vec<f32> = self.frame_ms.iter().map(pick).collect();
            sorted.sort_by(f32::total_cmp);
            let n = sorted.len().max(1);
            let mean = sorted.iter().sum::<f32>() / n as f32;
            (mean, sorted.get(n * 95 / 100).copied().unwrap_or(0.0))
        };
        let (mean, p95) = stats(|f| f.0);
        let (render_mean, render_p95) = stats(|f| f.1);
        format!(
            "Frame stats: frames={} cpu_mean={mean:.2}ms cpu_p95={p95:.2}ms render_mean={render_mean:.2}ms render_p95={render_p95:.2}ms",
            self.frame_ms.len()
        )
    }

    pub(crate) fn script_finished(&self) -> bool {
        let timed_out = self
            .record_seconds
            .is_some_and(|limit| self.sim_time >= limit);
        let lap_done = matches!(self.script, Some(trace::Script::Lap))
            && (self.race.lap > 1 || self.race.finished || self.race.last_lap_time.is_some());
        // A `--championship` script holds for the results board (standings).
        let board = self.champ_mode && (self.lap_callout.is_some() || self.race_results.is_some());
        let race_done =
            matches!(self.script, Some(trace::Script::Race)) && self.race.finished && !board;
        timed_out || lap_done || race_done
    }
}

/// Ghosts for play; scripts only with an explicit `REDLINE_GHOST_DIR` (web:
/// `?ghost=1`) so CI and repeated scripted runs never pick up a player's saved
/// lap. Never in smoke.
fn ghost_session(scripted: bool, smoke: bool) -> Option<ghost::Session> {
    #[cfg(not(target_arch = "wasm32"))]
    let explicit = env::var_os("REDLINE_GHOST_DIR").is_some();
    #[cfg(target_arch = "wasm32")]
    let explicit = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .is_some_and(|search| ghost::web_opt_in(&search));
    if smoke || (scripted && !explicit) {
        return None;
    }
    Some(ghost::Session::new(open_store()))
}

/// Ghost / championship storage: the data dir on native, localStorage on the
/// web; None (session only) when neither is available.
fn open_store() -> Option<Box<dyn ghost::Store>> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        ghost::default_dir().map(|dir| ghost::boxed(ghost::DirStore(dir)))
    }
    #[cfg(target_arch = "wasm32")]
    {
        ghost::WebStore::open().map(ghost::boxed)
    }
}

/// Start lights run for play and for the scripted race (which practises its
/// launch); smoke and single-lap scripts skip them to stay fast.
fn wants_lights(script: Option<trace::Script>, smoke: Option<u32>) -> bool {
    smoke.is_none() && script.is_none_or(|s| s == trace::Script::Race)
}

struct Cli {
    /// '--camera az,alt,dist,height': fixed orbit (radians, m) for review
    /// shots from behind scenery.
    camera: Option<[f32; 4]>,
    freeze_at: Option<f32>,
    frame_dt: Option<f32>,
    smoke_frames: Option<u32>,
    record_path: Option<PathBuf>,
    script: Option<trace::Script>,
    seconds: Option<f32>,
    /// `--championship` / `?championship=1`: a scripted race scores and saves.
    championship: bool,
    map: Option<menu::MapId>,
}

#[derive(Clone, Copy)]
struct OpponentSpec {
    index: usize,
    lane: f32,
    speed: f32,
    kit: vehicle::Kit,
}

fn opponent_specs() -> &'static [OpponentSpec] {
    // Extra vehicles are a full Rapier joint graph each. Debug keeps a lighter
    // set so the scene still boots at an interactive rate.
    #[cfg(target_arch = "wasm32")]
    {
        static SPECS: [OpponentSpec; 2] = [
            OpponentSpec {
                index: 8,
                lane: -2.1,
                speed: 15.5,
                kit: menu::KIT_HATCH,
            },
            OpponentSpec {
                index: 13,
                lane: 2.0,
                speed: 14.5,
                kit: menu::KIT_TAXI,
            },
        ];
        &SPECS
    }
    #[cfg(all(not(target_arch = "wasm32"), debug_assertions))]
    {
        static SPECS: [OpponentSpec; 1] = [OpponentSpec {
            index: 8,
            lane: -2.1,
            speed: 15.5,
            kit: menu::KIT_HATCH,
        }];
        &SPECS
    }
    #[cfg(all(not(target_arch = "wasm32"), not(debug_assertions)))]
    {
        // Quicker cars start further back so the pack closes up and has to
        // race through traffic instead of spreading out from the grid.
        static SPECS: [OpponentSpec; 3] = [
            OpponentSpec {
                index: 8,
                lane: -2.1,
                speed: 16.0,
                kit: menu::KIT_HATCH,
            },
            OpponentSpec {
                index: 12,
                lane: 2.0,
                speed: 15.6,
                kit: menu::KIT_SEDAN,
            },
            OpponentSpec {
                index: 16,
                lane: -0.6,
                speed: 15.2,
                kit: menu::KIT_TAXI,
            },
        ];
        &SPECS
    }
}

#[cfg(target_arch = "wasm32")]
fn parse_cli() -> Cli {
    // `?script=lap&seconds=40` or `?script=race&seconds=120` lets the WASM build
    // exercise the same fixed-step drives as native (race keeps AI on).
    // Recording still needs a filesystem, so it stays off.
    let mut cli = Cli {
        freeze_at: None,
        frame_dt: None,
        camera: None,
        smoke_frames: None,
        record_path: None,
        script: None,
        seconds: None,
        championship: false,
        map: None,
    };
    let search = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default();
    let query = search.trim_start_matches('?');
    for pair in query.split('&').filter(|part| !part.is_empty()) {
        let mut parts = pair.splitn(2, '=');
        let key = parts.next().unwrap_or("");
        let value = parts.next().unwrap_or("");
        match key {
            "script" => {
                cli.script = match value {
                    "accel" => Some(trace::Script::Accel),
                    "steer" => Some(trace::Script::Steer),
                    "offroad" => Some(trace::Script::Offroad),
                    "lap" => Some(trace::Script::Lap),
                    "race" => Some(trace::Script::Race),
                    _ => None,
                };
            }
            "seconds" => {
                cli.seconds = value.parse().ok();
            }
            "smoke" => {
                cli.smoke_frames = value.parse().ok();
            }
            "championship" => {
                cli.championship = championship::web_opt_in(pair);
            }
            "map" => {
                cli.map = menu::MapId::from_key(value);
            }
            _ => {}
        }
    }
    if cli.seconds.is_none() {
        cli.seconds = match cli.script {
            Some(trace::Script::Race) => Some(120.0),
            Some(_) => Some(30.0),
            None => None,
        };
    }
    cli
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_cli() -> Cli {
    let mut cli = Cli {
        freeze_at: None,
        frame_dt: None,
        camera: None,
        smoke_frames: None,
        record_path: None,
        script: None,
        seconds: None,
        championship: false,
        map: None,
    };
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--smoke" => {
                cli.smoke_frames = Some(
                    args.next()
                        .and_then(|value| value.parse().ok())
                        .unwrap_or(20),
                );
            }
            "--record" => {
                cli.record_path = args.next().map(PathBuf::from);
            }
            "--script" => {
                let name = args.next().unwrap_or_else(|| "lap".to_string());
                cli.script = Some(
                    trace::Script::parse(&name)
                        .unwrap_or_else(|| panic!("unknown script '{name}'")),
                );
            }
            "--seconds" => {
                cli.seconds = args.next().and_then(|value| value.parse().ok());
            }
            "--championship" => {
                cli.championship = true;
            }
            "--map" => {
                let key = args.next().unwrap_or_default();
                cli.map = menu::MapId::from_key(&key);
                if cli.map.is_none() {
                    panic!("unknown map '{key}'");
                }
            }
            "--frame-dt" => {
                cli.frame_dt = args.next().and_then(|value| value.parse().ok());
            }
            "--camera" => {
                let values: Vec<f32> = args
                    .next()
                    .map(|text| text.split(',').filter_map(|v| v.parse().ok()).collect())
                    .unwrap_or_default();
                cli.camera = <[f32; 4]>::try_from(values).ok();
            }
            "--freeze-at" => {
                cli.freeze_at = args.next().and_then(|value| value.parse().ok());
            }
            _ => {}
        }
    }
    if cli.frame_dt.is_some() && cli.script.is_none() && cli.freeze_at.is_none() {
        eprintln!("--frame-dt only applies with --script or --freeze-at; ignoring it");
        cli.frame_dt = None;
    }
    if cli.smoke_frames.is_none() {
        cli.smoke_frames = match env::var("REDLINE_SMOKE") {
            Ok(value) if value.is_empty() || value == "1" => Some(20),
            Ok(value) => Some(value.parse().expect("REDLINE_SMOKE must be a frame count")),
            Err(_) => None,
        };
    }
    if cli.record_path.is_none()
        && let Some(script) = cli.script
    {
        cli.record_path = Some(PathBuf::from(format!(
            "/tmp/redline-{}.csv",
            script.as_str()
        )));
    }
    if cli.seconds.is_none() && (cli.script.is_some() || cli.record_path.is_some()) {
        cli.seconds = Some(match cli.script {
            Some(trace::Script::Race) => 120.0,
            _ => 10.0,
        });
    }
    cli
}

/// WebGL's drawing buffer is `canvas.width` x `canvas.height`, not the CSS
/// size. If those stay at the HTML default (300x150) while Blade renders at
/// the window's device pixels, present blit crops a corner of the frame and
/// the chase camera looks like a close-up of the planet.
#[cfg(target_arch = "wasm32")]
fn sync_web_canvas(window: &winit::window::Window) {
    use winit::platform::web::WindowExtWebSys as _;
    let Some(canvas) = window.canvas() else {
        return;
    };
    let size = window.inner_size();
    let width = size.width.max(1);
    let height = size.height.max(1);
    if canvas.width() != width {
        canvas.set_width(width);
    }
    if canvas.height() != height {
        canvas.set_height(height);
    }
}

fn set_circuit_sky(engine: &mut blade_engine::Engine, map: menu::MapId) {
    // Baked sky; WebGL is happier with a smaller map.
    let (sky_w, sky_h) = if cfg!(target_arch = "wasm32") {
        (512, 256)
    } else {
        (1024, 512)
    };
    if map == menu::MapId::MarsClassic {
        engine.create_environment_map("mars-sky", sky_w, sky_h, &mars_sky::sky(sky_w, sky_h));
    } else {
        engine.create_environment_map(
            "circuit-sky",
            sky_w,
            sky_h,
            &mars_sky::sky_look(sky_w, sky_h, crate::look::look(map)),
        );
    }
}

fn assets_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets")
}

fn read_asset_bytes(path: &std::path::Path) -> Vec<u8> {
    if let Some(bytes) = blade_engine::vfs::read(path) {
        return bytes;
    }
    fs::read(path).unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()))
}

/// Racer `racer`'s team racer body for its kit's stance (None keeps the stock body).
fn livery_model(cfg: &config::Vehicle, kit: Option<vehicle::Kit>, racer: usize) -> Option<String> {
    let (front, rear) = (cfg.axles.first()?, cfg.axles.last()?);
    let widest = front.x_wheels.iter().fold(0.0f32, |a, x| x.abs().max(a));
    let stance = crate::racer::Stance {
        half_track: kit.map_or(widest, |k| k.half_track),
        front_z: front.z,
        rear_z: rear.z,
        axle_y: front.y,
        wheel_radius: vehicle::shape_radius(&cfg.wheel.collider.shape).unwrap_or(0.3),
        bulk: kit.map_or(1.0, |k| k.body_mass_scale),
        tyre_half_width: match cfg.wheel.collider.shape {
            blade_engine::config::Shape::Cylinder { half_height, .. } => half_height,
            _ => 0.13,
        },
        max_steer: front.max_steering_angle.to_radians(),
    };
    let read =
        |path: &std::path::Path| blade_engine::vfs::read(path).or_else(|| fs::read(path).ok());
    livery::model(&assets_dir(), stance, racer, &read)
}

fn relative_model(assets: &std::path::Path, model: &std::path::Path) -> String {
    model
        .strip_prefix(assets)
        .unwrap_or(model)
        .to_string_lossy()
        .into_owned()
}

/// Mean distance (m) between consecutive samples of the closed ribbon.
fn track_spacing(track: &[planet::TrackSample]) -> f32 {
    if track.len() < 2 {
        return 1.0;
    }
    let total: f32 = (0..track.len())
        .map(|i| (track[(i + 1) % track.len()].position - track[i].position).length())
        .sum();
    total / track.len() as f32
}

fn spawn_ai_drivers(
    engine: &mut blade_engine::Engine,
    veh_config: &config::Vehicle,
    track: &[planet::TrackSample],
) -> Vec<ai::Driver> {
    opponent_specs()
        .iter()
        .copied()
        .enumerate()
        .map(|(slot, spec)| {
            let kit = (spec.kit, livery_model(veh_config, Some(spec.kit), slot + 1));
            ai::Driver::spawn(
                engine, veh_config, track, spec.index, spec.lane, spec.speed, kit,
            )
            .with_id(slot + 1)
        })
        .collect()
}

fn populate_world(
    engine: &mut blade_engine::Engine,
    assets: &std::path::Path,
    map: menu::MapId,
) -> (
    planet::GeneratedPlanet,
    config::Planet,
    Vec<blade_engine::ObjectHandle>,
    trackside_life::TracksideLife,
    Isometry,
    race::Race,
    Vec<boost_pad::Pad>,
) {
    let planet_cfg = map.planet();
    let generated = assets.join("generated");
    let gen_started = time::Instant::now();
    let planet = planet::generate(planet_cfg, &generated, crate::look::look(map));
    log::info!(
        "generated {} in {:.1}ms ({} decorations, {} track samples, {:.0}m lap, {:.1}m ribbon)",
        map.label(),
        gen_started.elapsed().as_secs_f32() * 1e3,
        planet.decorations.len(),
        planet.track.len(),
        track_spacing(&planet.track) * planet.track.len() as f32,
        planet.track_width,
    );

    let mut world_handles = Vec::new();
    let planet_rel = relative_model(assets, &planet.planet_model);
    let collider_rel = relative_model(assets, &planet.collider_model);
    let planet_object = blade_engine::config::Object {
        name: "mars".to_string(),
        visuals: vec![blade_engine::config::Visual {
            model: planet_rel.clone(),
            ..Default::default()
        }],
        colliders: vec![blade_engine::config::Collider {
            density: 1.0,
            friction: 0.85,
            restitution: 0.02,
            shape: blade_engine::config::Shape::TriMesh {
                model: collider_rel,
                convex: false,
                border_radius: 0.0,
            },
            pos: [0.0; 3].into(),
            rot: [0.0; 3].into(),
        }],
        additional_mass: None,
    };
    let objects_started = time::Instant::now();
    world_handles.push(engine.add_object(
        &planet_object,
        blade_engine::Transform::default(),
        blade_engine::DynamicInput::Empty,
    ));
    for (index, deco) in planet.decorations.iter().enumerate() {
        let model = relative_model(assets, &deco.model);
        let object = blade_engine::config::Object {
            name: format!("deco-{index}"),
            visuals: vec![blade_engine::config::Visual {
                model,
                scale: deco.scale,
                ..Default::default()
            }],
            colliders: vec![blade_engine::config::Collider {
                density: 1.0,
                friction: 0.35,
                restitution: if deco.kind == planet::DecorationKind::Crystal {
                    0.08
                } else {
                    0.02
                },
                shape: blade_engine::config::Shape::ConvexHull {
                    points: deco
                        .collider_points
                        .iter()
                        .map(|point| (*point).into())
                        .collect(),
                    border_radius: 0.025,
                },
                pos: [0.0; 3].into(),
                rot: [0.0; 3].into(),
            }],
            additional_mass: None,
        };
        world_handles.push(engine.add_object(
            &object,
            blade_engine::Transform {
                position: deco.position.into(),
                orientation: deco.orientation.into(),
            },
            blade_engine::DynamicInput::Empty,
        ));
    }

    world_handles.extend(spawn_props(engine, &planet));
    world_handles.extend(crate::landmark::spawn(
        engine,
        assets,
        &generated,
        &planet,
        planet_cfg,
        crate::look::look(map).landmark,
    ));
    let race_cfg = config::Race::default();
    let boost_pads = boost_pad::place(
        &planet.track,
        race_cfg.checkpoint_count as usize,
        boost_pad::PADS_PER_SECTOR,
        planet.track_width,
    );
    if let Some(model) = boost_pad::write_model(&generated, &boost_pads, planet_cfg, &planet.track)
    {
        let pads_object = blade_engine::config::Object {
            name: "boost-pads".to_string(),
            visuals: vec![blade_engine::config::Visual {
                model: relative_model(assets, &model),
                ..Default::default()
            }],
            // Visual only: the trigger is a footprint test, so no collider bumps.
            colliders: Vec::new(),
            additional_mass: None,
        };
        world_handles.push(engine.add_object(
            &pads_object,
            blade_engine::Transform::default(),
            blade_engine::DynamicInput::Empty,
        ));
    }
    if let Some(model) = gate_pylons::write_model(
        &generated,
        &planet.track,
        planet.track_width,
        planet_cfg,
        race_cfg.checkpoint_count,
        crate::look::look(map),
    ) {
        let pylons = blade_engine::config::Object {
            name: "gate-pylons".to_string(),
            visuals: vec![blade_engine::config::Visual {
                model: relative_model(assets, &model),
                ..Default::default()
            }],
            // Cosmetic only: no colliders, so lap physics is untouched.
            colliders: Vec::new(),
            additional_mass: None,
        };
        world_handles.push(engine.add_object(
            &pylons,
            blade_engine::Transform::default(),
            blade_engine::DynamicInput::Empty,
        ));
    }
    if let Some(model) = trackside::write_model(
        &generated,
        &planet.track,
        planet.track_width,
        planet_cfg,
        race_cfg.checkpoint_count,
        crate::look::look(map),
    ) {
        let kit = blade_engine::config::Object {
            name: "trackside".to_string(),
            visuals: vec![blade_engine::config::Visual {
                model: relative_model(assets, &model),
                ..Default::default()
            }],
            // Scenery only: no colliders, so the physics trace is untouched.
            colliders: Vec::new(),
            additional_mass: None,
        };
        world_handles.push(engine.add_object(
            &kit,
            blade_engine::Transform::default(),
            blade_engine::DynamicInput::Empty,
        ));
    }
    log::info!(
        "laid {} boost pads (sector@sample: {})",
        boost_pads.len(),
        boost_pads
            .iter()
            .map(|pad| format!("{}@{}", pad.sector, pad.sample))
            .collect::<Vec<_>>()
            .join(" ")
    );
    log::info!(
        "spawned colliders in {:.1}ms",
        objects_started.elapsed().as_secs_f32() * 1e3
    );

    let trackside_life = trackside_life::spawn(
        engine,
        assets,
        &generated,
        &planet,
        planet_cfg,
        race_cfg.checkpoint_count,
    );
    world_handles.extend(trackside_life.handles());
    let spawn = vehicle::Vehicle::spawn_pose(&planet.track, vehicle::SPAWN_HOVER);
    let race = race::Race::new(&planet.track, race_cfg);
    (
        planet,
        planet_cfg,
        world_handles,
        trackside_life,
        spawn,
        race,
        boost_pads,
    )
}

fn spawn_props(
    engine: &mut blade_engine::Engine,
    planet: &planet::GeneratedPlanet,
) -> Vec<blade_engine::ObjectHandle> {
    let mut handles = Vec::new();
    let start = &planet.track[0];
    let start_side = start.normal.cross(start.tangent).normalize_or_zero();
    let flag = blade_engine::config::Object {
        name: "start-flag".to_string(),
        visuals: vec![blade_engine::config::Visual {
            model: "models/flag-checkers.glb".to_string(),
            scale: 2.4,
            ..Default::default()
        }],
        colliders: vec![blade_engine::config::Collider {
            density: 1.0,
            friction: 0.4,
            restitution: 0.05,
            shape: blade_engine::config::Shape::Cuboid {
                half: mint::Vector3 {
                    x: 0.12,
                    y: 1.4,
                    z: 0.45,
                },
            },
            pos: [0.0; 3].into(),
            rot: [0.0; 3].into(),
        }],
        additional_mass: None,
    };
    handles.push(
        engine.add_object(
            &flag,
            blade_engine::Transform {
                // Keep the start marker off the racing line; a center-line pole
                // yaws a full-throttle launch into the weeds.
                position: (start.position
                    + start.normal * 0.2
                    + start_side * (planet.track_width * 0.48))
                    .into(),
                orientation: planet::surface_quat(start.normal, start.tangent).into(),
            },
            blade_engine::DynamicInput::Empty,
        ),
    );

    let pylon = blade_engine::config::Object {
        name: "pylon".to_string(),
        visuals: vec![blade_engine::config::Visual {
            model: "models/pylon.glb".to_string(),
            scale: 1.6,
            ..Default::default()
        }],
        colliders: vec![blade_engine::config::Collider {
            density: 1.0,
            friction: 0.4,
            restitution: 0.05,
            shape: blade_engine::config::Shape::Cylinder {
                half_height: 0.55,
                radius: 0.22,
            },
            pos: [0.0; 3].into(),
            rot: [0.0; 3].into(),
        }],
        additional_mass: None,
    };
    let stride = (planet.track.len() / 14).max(1);
    for sample in planet.track.iter().step_by(stride) {
        let side = sample.normal.cross(sample.tangent).normalize_or_zero();
        let offset = planet.track_width * 0.52;
        for sign in [-1.0, 1.0] {
            let pos = sample.position + side * (offset * sign) + sample.normal * 0.1;
            handles.push(engine.add_object(
                &pylon,
                blade_engine::Transform {
                    position: pos.into(),
                    orientation: planet::surface_quat(sample.normal, sample.tangent).into(),
                },
                blade_engine::DynamicInput::Empty,
            ));
        }
    }
    handles
}

fn project_tangent(v: glam::Vec3, up: glam::Vec3) -> glam::Vec3 {
    let t = v - up * v.dot(up);
    if t.length_squared() < 1e-5 {
        let fallback = up.cross(glam::Vec3::X);
        if fallback.length_squared() < 1e-5 {
            up.cross(glam::Vec3::Z).normalize_or_zero()
        } else {
            fallback.normalize()
        }
    } else {
        t.normalize()
    }
}

fn format_time(seconds: f32) -> String {
    let m = (seconds / 60.0).floor() as u32;
    let s = seconds - m as f32 * 60.0;
    format!("{m}:{s:05.2}")
}

pub(crate) fn hash_u32(x: u32) -> u32 {
    let mut x = x.wrapping_add(0x9E37_79B9);
    x = (x ^ (x >> 16)).wrapping_mul(0x7FEB_352D);
    x = (x ^ (x >> 15)).wrapping_mul(0x846C_A68B);
    x ^ (x >> 16)
}

include!("game_ui.inc.rs");
