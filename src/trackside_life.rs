//! Animated trackside life: hovering marshal/camera drones and slowly sweeping
//! telemetry radar dishes. Built procedurally into two tiny collider-less GLBs
//! and posed purely in `apply_feel` (never touches Rapier or sim state, so the
//! race trace stays byte-identical).

use std::path::{Path, PathBuf};

use glam::{Quat, Vec3};

use crate::{gate_pylons::Boxes, glb, planet, race, trackside};

/// One hovering camera/marshal drone patrolling a track sector.
struct Drone {
    handle: blade_engine::ObjectHandle,
    anchor: Vec3,
    normal: Vec3,
    tangent: Vec3,
    side: Vec3,
    phase: f32,
    height: f32,
}

/// One slowly rotating telemetry dish mounted above a pit or habitat site.
struct Dish {
    handle: blade_engine::ObjectHandle,
    position: Vec3,
    base_rot: Quat,
    phase: f32,
    speed: f32,
}

pub struct TracksideLife {
    drones: Vec<Drone>,
    dishes: Vec<Dish>,
}

impl TracksideLife {
    pub fn empty() -> Self {
        Self {
            drones: Vec::new(),
            dishes: Vec::new(),
        }
    }

    pub fn handles(&self) -> impl Iterator<Item = blade_engine::ObjectHandle> + '_ {
        self.drones
            .iter()
            .map(|d| d.handle)
            .chain(self.dishes.iter().map(|d| d.handle))
    }

    /// Pose every drone and radar dish for `time` (visual only).
    pub fn animate(&self, engine: &mut blade_engine::Engine, time: f32) {
        for drone in &self.drones {
            let t = time * 0.85 + drone.phase;
            let sway = t.sin() * 2.4;
            let along = (t * 0.5).cos() * 3.0;
            let bob = (t * 1.7).sin() * 0.45;
            let pos = drone.anchor
                + drone.normal * (drone.height + bob)
                + drone.side * sway
                + drone.tangent * along;
            // Face gently toward the ribbon and bank with lateral drift.
            let look =
                (-drone.side * 0.85 + drone.tangent * (0.4 * (t * 0.5).sin())).normalize_or_zero();
            let bank = -t.cos() * 0.18;
            let up = (drone.normal + drone.side * bank).normalize_or_zero();
            let rot = planet::surface_quat(up, look);
            engine.teleport_object(
                drone.handle,
                blade_engine::Transform {
                    position: pos.into(),
                    orientation: rot.into(),
                },
            );
        }
        for dish in &self.dishes {
            let yaw = Quat::from_rotation_y(time * dish.speed + dish.phase);
            let rot = dish.base_rot * yaw;
            engine.teleport_object(
                dish.handle,
                blade_engine::Transform {
                    position: dish.position.into(),
                    orientation: rot.into(),
                },
            );
        }
    }
}

fn push_part(parts: &mut Vec<glb::MeshData>, paint: trackside::Paint, name: &str, boxes: Boxes) {
    let (c, e) = trackside::look(paint);
    let mesh = boxes.finish(name, [c[0], c[1], c[2], 1.0], e);
    if !mesh.positions.is_empty() {
        parts.push(mesh);
    }
}

/// Compact marshal/camera drone in local space (+Z forward, +Y up).
fn build_drone_meshes() -> Vec<glb::MeshData> {
    let axes = [Vec3::X, Vec3::Y, Vec3::Z];
    let (mut frame, mut white, mut lamp, mut magenta) = (
        Boxes::default(),
        Boxes::default(),
        Boxes::default(),
        Boxes::default(),
    );
    // Core chassis & camera gimbal.
    frame.push(Vec3::ZERO, axes, Vec3::new(0.28, 0.14, 0.34));
    frame.push(
        Vec3::new(0.0, -0.14, 0.18),
        axes,
        Vec3::new(0.12, 0.10, 0.14),
    );
    // Glowing lens eye on the nose.
    lamp.push(
        Vec3::new(0.0, -0.14, 0.34),
        axes,
        Vec3::new(0.08, 0.06, 0.03),
    );
    // Twin side thruster nacelles on slim arms.
    for sx in [-1.0f32, 1.0] {
        frame.push(
            Vec3::new(sx * 0.42, 0.02, 0.0),
            axes,
            Vec3::new(0.18, 0.04, 0.06),
        );
        white.push(
            Vec3::new(sx * 0.62, 0.02, 0.0),
            axes,
            Vec3::new(0.12, 0.11, 0.24),
        );
        lamp.push(
            Vec3::new(sx * 0.62, -0.10, 0.0),
            axes,
            Vec3::new(0.08, 0.02, 0.12),
        );
    }
    // Dorsal status beacon (magenta, clear of amber/cyan) + antenna whip.
    magenta.push(
        Vec3::new(0.0, 0.20, -0.08),
        axes,
        Vec3::new(0.08, 0.05, 0.08),
    );
    white.push(
        Vec3::new(0.0, 0.36, -0.22),
        axes,
        Vec3::new(0.02, 0.22, 0.02),
    );

    let mut parts = Vec::new();
    push_part(&mut parts, trackside::Paint::Frame, "drone-frame", frame);
    push_part(&mut parts, trackside::Paint::White, "drone-white", white);
    push_part(&mut parts, trackside::Paint::Lamp, "drone-lamp", lamp);
    push_part(
        &mut parts,
        trackside::Paint::Magenta,
        "drone-beacon",
        magenta,
    );
    parts
}

/// Compact sweeping telemetry dish in local space (rotates around +Y).
fn build_dish_meshes() -> Vec<glb::MeshData> {
    let axes = [Vec3::X, Vec3::Y, Vec3::Z];
    let (mut frame, mut white, mut magenta) =
        (Boxes::default(), Boxes::default(), Boxes::default());
    // Pedestal & yoke.
    frame.push(Vec3::new(0.0, 0.35, 0.0), axes, Vec3::new(0.14, 0.35, 0.14));
    // Tilted dish frame (pitched 32 deg upward along +Z).
    let tilt = Quat::from_rotation_x(-0.56);
    let d_axes = [tilt * Vec3::X, tilt * Vec3::Y, tilt * Vec3::Z];
    let c = Vec3::new(0.0, 0.85, 0.0);
    white.push(c, d_axes, Vec3::new(0.95, 0.75, 0.06));
    frame.push(c - d_axes[2] * 0.08, d_axes, Vec3::new(0.82, 0.62, 0.05));
    // Feed horn boom + tip beacon.
    frame.push(c + d_axes[2] * 0.42, d_axes, Vec3::new(0.04, 0.04, 0.42));
    magenta.push(c + d_axes[2] * 0.86, d_axes, Vec3::new(0.07, 0.07, 0.07));

    let mut parts = Vec::new();
    push_part(&mut parts, trackside::Paint::Frame, "dish-frame", frame);
    push_part(&mut parts, trackside::Paint::White, "dish-white", white);
    push_part(&mut parts, trackside::Paint::Magenta, "dish-tip", magenta);
    parts
}

fn write_asset(out_dir: &Path, file: &str, meshes: &[glb::MeshData]) -> Option<PathBuf> {
    let path = out_dir.join(file);
    match glb::write_glb_if_changed(&path, meshes) {
        Ok(_) => Some(path),
        Err(err) => {
            log::warn!("failed to write {}: {err}", path.display());
            None
        }
    }
}

/// Spawn hovering marshal drones and rotating radar dishes around the circuit.
pub fn spawn(
    engine: &mut blade_engine::Engine,
    assets: &Path,
    out_dir: &Path,
    track: &[planet::TrackSample],
    track_width: f32,
    checkpoint_count: u32,
) -> TracksideLife {
    let n = track.len();
    if n < 16 {
        return TracksideLife::empty();
    }
    let gates = race::checkpoint_samples(n, checkpoint_count);
    let edge = track_width * 0.5;
    let rel = |p: &Path| {
        p.strip_prefix(assets)
            .unwrap_or(p)
            .to_string_lossy()
            .into_owned()
    };

    let mut life = TracksideLife::empty();

    if let Some(drone_path) = write_asset(out_dir, "marshal-drone.glb", &build_drone_meshes()) {
        let model = rel(&drone_path);
        // 5 drones across key sectors (start/pit, sector 4, 9, 12, 14).
        let spots: [(usize, f32, f32); 5] = [
            (0, -1.0, 5.8),
            (gates.len() * 3 / 16, 1.0, 5.4),
            (gates.len() * 8 / 16, -1.0, 5.6),
            (gates.len() * 11 / 16, 1.0, 5.2),
            (gates.len() * 13 / 16, -1.0, 5.5),
        ];
        for (idx, &(gate_i, side_sign, height)) in spots.iter().enumerate() {
            let sample = &track[gates[gate_i % gates.len()]];
            let normal = sample.normal.normalize_or_zero();
            let tangent = sample.tangent.normalize_or_zero();
            let side = normal.cross(tangent).normalize_or_zero() * side_sign;
            let anchor = sample.position + side * (edge + 4.8);
            let obj = blade_engine::config::Object {
                name: format!("marshal-drone-{idx}"),
                visuals: vec![blade_engine::config::Visual {
                    model: model.clone(),
                    ..Default::default()
                }],
                colliders: Vec::new(),
                additional_mass: None,
            };
            let handle = engine.add_object(
                &obj,
                blade_engine::Transform {
                    position: (anchor + normal * height).into(),
                    orientation: planet::surface_quat(normal, -side).into(),
                },
                blade_engine::DynamicInput::Empty,
            );
            life.drones.push(Drone {
                handle,
                anchor,
                normal,
                tangent,
                side,
                phase: idx as f32 * 1.37,
                height,
            });
        }
    }

    if let Some(dish_path) = write_asset(out_dir, "radar-dish.glb", &build_dish_meshes()) {
        let model = rel(&dish_path);
        // 3 sweeping telemetry dishes: above pit roof + two habitat overlooks.
        let sites: [(usize, f32, f32, f32); 3] = [
            (0, -1.0, 9.6, 3.85),
            (gates.len() * 4 / 16, 1.0, 8.4, 2.9),
            (gates.len() * 9 / 16, -1.0, 8.4, 2.9),
        ];
        for (idx, &(gate_i, side_sign, gap, lift)) in sites.iter().enumerate() {
            let sample = &track[gates[gate_i % gates.len()]];
            let normal = sample.normal.normalize_or_zero();
            let tangent = sample.tangent.normalize_or_zero();
            let side = normal.cross(tangent).normalize_or_zero() * side_sign;
            let position = sample.position + side * (edge + gap) + normal * lift;
            let base_rot = planet::surface_quat(normal, tangent);
            let obj = blade_engine::config::Object {
                name: format!("radar-dish-{idx}"),
                visuals: vec![blade_engine::config::Visual {
                    model: model.clone(),
                    ..Default::default()
                }],
                colliders: Vec::new(),
                additional_mass: None,
            };
            let handle = engine.add_object(
                &obj,
                blade_engine::Transform {
                    position: position.into(),
                    orientation: base_rot.into(),
                },
                blade_engine::DynamicInput::Empty,
            );
            life.dishes.push(Dish {
                handle,
                position,
                base_rot,
                phase: idx as f32 * 2.1,
                speed: 0.45 + idx as f32 * 0.12,
            });
        }
    }

    life.animate(engine, 0.0);
    life
}
