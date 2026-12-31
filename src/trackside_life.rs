//! Animated trackside life: hovering marshal/camera drones and slowly sweeping
//! telemetry radar dishes. Collider-less GLBs posed only in `apply_feel` so the
//! physics trace stays byte-identical.

use std::path::Path;

use glam::{Quat, Vec3};

use crate::{config, gate_pylons::Boxes, glb, planet, race, trackside};

struct Drone {
    handle: blade_engine::ObjectHandle,
    anchor: Vec3,
    normal: Vec3,
    tangent: Vec3,
    side: Vec3,
    phase: f32,
    height: f32,
}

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
        for d in &self.drones {
            let t = time * 0.85 + d.phase;
            let pos = d.anchor
                + d.normal * (d.height + (t * 1.7).sin() * 0.45)
                + d.side * (t.sin() * 2.4)
                + d.tangent * ((t * 0.5).cos() * 3.0);
            let look = (-d.side * 0.85 + d.tangent * (0.4 * (t * 0.5).sin())).normalize_or_zero();
            let up = (d.normal - d.side * (t.cos() * 0.18)).normalize_or_zero();
            let rot = planet::surface_quat(up, look);
            engine.teleport_object(
                d.handle,
                blade_engine::Transform {
                    position: pos.into(),
                    orientation: rot.into(),
                },
            );
        }
        for d in &self.dishes {
            let rot = d.base_rot * Quat::from_rotation_y(time * d.speed + d.phase);
            engine.teleport_object(
                d.handle,
                blade_engine::Transform {
                    position: d.position.into(),
                    orientation: rot.into(),
                },
            );
        }
    }
}

fn finish_parts(items: [(trackside::Paint, &str, Boxes); 4]) -> Vec<glb::MeshData> {
    items
        .into_iter()
        .filter_map(|(paint, name, boxes)| {
            let (c, e) = trackside::look(paint);
            let mesh = boxes.finish(name, [c[0], c[1], c[2], 1.0], e);
            (!mesh.positions.is_empty()).then_some(mesh)
        })
        .collect()
}

#[rustfmt::skip]
fn build_drone_meshes() -> Vec<glb::MeshData> {
    let ax = [Vec3::X, Vec3::Y, Vec3::Z];
    let (mut f, mut w, mut l, mut m) = ( Boxes::default(), Boxes::default(), Boxes::default(), Boxes::default(), );
    f.push(Vec3::ZERO, ax, Vec3::new(0.28, 0.14, 0.34));
    f.push(Vec3::new(0.0, -0.14, 0.18), ax, Vec3::new(0.12, 0.10, 0.14));
    l.push(Vec3::new(0.0, -0.14, 0.34), ax, Vec3::new(0.08, 0.06, 0.03));
    for sx in [-1.0f32, 1.0] {
        f.push( Vec3::new(sx * 0.42, 0.02, 0.0), ax, Vec3::new(0.18, 0.04, 0.06), );
        w.push( Vec3::new(sx * 0.62, 0.02, 0.0), ax, Vec3::new(0.12, 0.11, 0.24), );
        l.push( Vec3::new(sx * 0.62, -0.10, 0.0), ax, Vec3::new(0.08, 0.02, 0.12), );
    }
    m.push(Vec3::new(0.0, 0.20, -0.08), ax, Vec3::new(0.08, 0.05, 0.08));
    w.push(Vec3::new(0.0, 0.36, -0.22), ax, Vec3::new(0.02, 0.22, 0.02));
    finish_parts([
        (trackside::Paint::Frame, "drone-frame", f),
        (trackside::Paint::White, "drone-white", w),
        (trackside::Paint::Lamp, "drone-lamp", l),
        (trackside::Paint::Magenta, "drone-beacon", m),
    ])
}

fn build_dish_meshes() -> Vec<glb::MeshData> {
    let ax = [Vec3::X, Vec3::Y, Vec3::Z];
    let (mut f, mut w, mut m) = (Boxes::default(), Boxes::default(), Boxes::default());
    f.push(Vec3::new(0.0, 0.35, 0.0), ax, Vec3::new(0.14, 0.35, 0.14));
    let tilt = Quat::from_rotation_x(-0.56);
    let da = [tilt * Vec3::X, tilt * Vec3::Y, tilt * Vec3::Z];
    let c = Vec3::new(0.0, 0.85, 0.0);
    w.push(c, da, Vec3::new(0.95, 0.75, 0.06));
    f.push(c - da[2] * 0.08, da, Vec3::new(0.82, 0.62, 0.05));
    f.push(c + da[2] * 0.42, da, Vec3::new(0.04, 0.04, 0.42));
    m.push(c + da[2] * 0.86, da, Vec3::new(0.07, 0.07, 0.07));
    finish_parts([
        (trackside::Paint::Frame, "dish-frame", f),
        (trackside::Paint::White, "dish-white", w),
        (trackside::Paint::Magenta, "dish-tip", m),
        (trackside::Paint::Lamp, "dish-empty", Boxes::default()),
    ])
}

fn add_visual(
    engine: &mut blade_engine::Engine,
    name: String,
    model: String,
    pos: Vec3,
    rot: Quat,
) -> blade_engine::ObjectHandle {
    let obj = blade_engine::config::Object {
        name,
        visuals: vec![blade_engine::config::Visual {
            model,
            ..Default::default()
        }],
        colliders: Vec::new(),
        additional_mass: None,
    };
    engine.add_object(
        &obj,
        blade_engine::Transform {
            position: pos.into(),
            orientation: rot.into(),
        },
        blade_engine::DynamicInput::Empty,
    )
}

/// Spawn hovering marshal drones and rotating radar dishes around the circuit.
#[rustfmt::skip]
pub fn spawn(
    engine: &mut blade_engine::Engine,
    assets: &Path,
    out_dir: &Path,
    planet: &planet::GeneratedPlanet,
    planet_cfg: config::Planet,
    checkpoint_count: u32,
) -> TracksideLife {
    let (track, track_width) = (&planet.track[..], planet.track_width);
    if track.len() < 16 {
        return TracksideLife::empty();
    }
    let gates = race::checkpoint_samples(track.len(), checkpoint_count);
    let edge = track_width * 0.5;
    let rel = |p: &Path| {
        p.strip_prefix(assets)
            .unwrap_or(p)
            .to_string_lossy()
            .into_owned()
    };
    let mut life = TracksideLife::empty();

    let drone_path = out_dir.join("marshal-drone.glb");
    let drone_path_result = glb::write_glb_if_changed(&drone_path, &build_drone_meshes());
    if let Err(err) = &drone_path_result {
        log::warn!("failed to write {}: {err}", drone_path.display());
    }
    if drone_path_result.is_ok() {
        let model = rel(&drone_path);
        for (idx, &(g, s, h)) in [
            (0, -1.0, 5.8),
            (3, 1.0, 5.4),
            (8, -1.0, 5.6),
            (11, 1.0, 5.2),
            (13, -1.0, 5.5),
        ]
        .iter()
        .enumerate()
        {
            let sample = &track[gates[(gates.len() * g / 16) % gates.len()]];
            let (normal, tangent) = ( sample.normal.normalize_or_zero(), sample.tangent.normalize_or_zero(), );
            let side = normal.cross(tangent).normalize_or_zero() * s;
            let anchor = sample.position + side * (edge + 4.8);
            let handle = add_visual(
                engine,
                format!("marshal-drone-{idx}"),
                model.clone(),
                anchor + normal * h,
                planet::surface_quat(normal, -side),
            );
            life.drones.push(Drone {
                handle,
                anchor,
                normal,
                tangent,
                side,
                phase: idx as f32 * 1.37,
                height: h,
            });
        }
    }

    let dish_path = out_dir.join("radar-dish.glb");
    let dish_path_result = glb::write_glb_if_changed(&dish_path, &build_dish_meshes());
    if let Err(err) = &dish_path_result {
        log::warn!("failed to write {}: {err}", dish_path.display());
    }
    if dish_path_result.is_ok() {
        let model = rel(&dish_path);
        for (idx, &(g, s, gap, lift)) in [
            (0, -1.0, 9.6, 3.85),
            (4, 1.0, 8.4, 2.9),
            (9, -1.0, 8.4, 2.9),
        ]
        .iter()
        .enumerate()
        {
            let sample = &track[gates[(gates.len() * g / 16) % gates.len()]];
            let (normal, tangent) = ( sample.normal.normalize_or_zero(), sample.tangent.normalize_or_zero(), );
            let side = normal.cross(tangent).normalize_or_zero() * s;
            let (position, base_rot) = if idx == 0 {
                ( sample.position + side * (edge + gap) + normal * lift, planet::surface_quat(normal, tangent))
            } else {
                let (share, hside) = trackside::HABITATS[idx - 1];
                let hs = &track[track.len() * share / 64];
                let across = hs.normal.cross(hs.tangent).normalize_or_zero() * hside;
                let up =
                    (hs.position + across * (edge + trackside::HABITAT_GAP)).normalize_or_zero();
                let dirs: Vec<Vec3> = track.iter().map(|s| s.normal).collect();
                let ground = planet::surface_height(up, planet_cfg, &dirs);
                (up * (ground + 2.9), planet::surface_quat(up, hs.tangent))
            };
            let handle = add_visual(
                engine,
                format!("radar-dish-{idx}"),
                model.clone(),
                position,
                base_rot,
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
