//! One signature landmark per circuit, visual only.

use std::path::Path;

use crate::look::Landmark;

fn box_mesh(name: &str, half: [f32; 3], color: [f32; 4]) -> crate::glb::MeshData {
    let [hx, hy, hz] = half;
    let corners = [
        [-hx, -hy, -hz],
        [hx, -hy, -hz],
        [hx, hy, -hz],
        [-hx, hy, -hz],
        [-hx, -hy, hz],
        [hx, -hy, hz],
        [hx, hy, hz],
        [-hx, hy, hz],
    ];
    let faces = [
        [0, 1, 2, 3],
        [5, 4, 7, 6],
        [4, 0, 3, 7],
        [1, 5, 6, 2],
        [3, 2, 6, 7],
        [4, 5, 1, 0],
    ];
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut indices = Vec::new();
    for face in faces {
        let a = glam::Vec3::from(corners[face[0]]);
        let b = glam::Vec3::from(corners[face[1]]);
        let c = glam::Vec3::from(corners[face[2]]);
        let n = (b - a).cross(c - a).normalize_or_zero();
        let base = positions.len() as u32;
        for idx in face {
            positions.push(corners[idx]);
            normals.push(n.into());
        }
        indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let nverts = positions.len();
    crate::glb::MeshData {
        name: name.to_string(),
        positions,
        normals,
        tex_coords: vec![[0.0, 0.0]; nverts],
        indices,
        base_color: color,
        metallic: 0.0,
        roughness: 0.9,
        emissive: [0.0; 3],
    }
}

/// Stepped canyon wall: stacked irregular strata, not a single box.
fn canyon_wall() -> Vec<crate::glb::MeshData> {
    // Each layer is a slightly inset, offset polygon so the silhouette steps.
    let layers = [
        (0.0, 6.0, 16.0, 5.5, 0.0, [0.55, 0.16, 0.38, 1.0]),
        (5.6, 5.2, 13.5, 4.6, 1.1, [0.86, 0.34, 0.58, 1.0]),
        (10.4, 4.6, 11.2, 3.8, -0.8, [0.62, 0.18, 0.46, 1.0]),
        (14.6, 4.2, 8.6, 3.0, 1.4, [0.95, 0.48, 0.68, 1.0]),
        (18.4, 4.0, 5.8, 2.2, 0.3, [0.70, 0.24, 0.52, 1.0]),
    ];
    layers
        .iter()
        .enumerate()
        .map(|(i, &(y, h, rx, rz, shift, color))| {
            stratum(&format!("canyon-stratum-{i}"), y, h, rx, rz, shift, color)
        })
        .collect()
}

fn stratum(
    name: &str,
    y0: f32,
    height: f32,
    rx: f32,
    rz: f32,
    shift: f32,
    color: [f32; 4],
) -> crate::glb::MeshData {
    // Eight-sided footprint with uneven radii so the wall reads as rock, not a box.
    let radii = [1.0, 0.86, 1.08, 0.78, 0.96, 0.82, 1.12, 0.9];
    let mut ring_lo = Vec::new();
    let mut ring_hi = Vec::new();
    for (k, radius) in radii.iter().enumerate() {
        let a = k as f32 * std::f32::consts::TAU / radii.len() as f32;
        let (s, c) = a.sin_cos();
        let x = c * rx * radius + shift;
        let z = s * rz * radius;
        ring_lo.push(glam::Vec3::new(x, y0, z));
        ring_hi.push(glam::Vec3::new(x * 0.92, y0 + height, z * 0.92));
    }
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut indices = Vec::new();
    let mut quad = |a: glam::Vec3, b: glam::Vec3, c: glam::Vec3, d: glam::Vec3| {
        let n = (b - a).cross(c - a).normalize_or_zero();
        let base = positions.len() as u32;
        for p in [a, b, c, d] {
            positions.push(p.into());
            normals.push(n.into());
        }
        indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    };
    let n = ring_lo.len();
    for k in 0..n {
        let j = (k + 1) % n;
        quad(ring_lo[k], ring_lo[j], ring_hi[j], ring_hi[k]);
    }
    // Caps.
    let top = glam::Vec3::new(shift, y0 + height, 0.0);
    let bot = glam::Vec3::new(shift, y0, 0.0);
    for k in 0..n {
        let j = (k + 1) % n;
        quad(ring_hi[k], ring_hi[j], top, top);
        quad(ring_lo[j], ring_lo[k], bot, bot);
    }
    let nverts = positions.len();
    crate::glb::MeshData {
        name: name.to_string(),
        positions,
        normals,
        tex_coords: vec![[0.0, 0.0]; nverts],
        indices,
        base_color: color,
        metallic: 0.0,
        roughness: 0.92,
        emissive: [color[0] * 0.7, color[1] * 0.45, color[2] * 0.65],
    }
}

/// Writes a landmark model, or None when this circuit has no ground landmark.
pub fn write(out_dir: &Path, landmark: Landmark) -> Option<std::path::PathBuf> {
    let meshes = match landmark {
        Landmark::FrostShelf => {
            vec![box_mesh(
                "frost-shelf",
                [7.0, 1.6, 4.0],
                [0.90, 0.94, 0.96, 1.0],
            )]
        }
        Landmark::CalderaRim => {
            vec![box_mesh(
                "caldera-rim",
                [4.5, 14.0, 3.2],
                [0.78, 0.70, 0.62, 1.0],
            )]
        }
        Landmark::CanyonWall => canyon_wall(),
        Landmark::None | Landmark::MarsInSky => return None,
    };
    let path = out_dir.join("landmark.glb");
    crate::glb::write_glb(&path, &meshes).ok()?;
    Some(path)
}

pub fn spawn(
    engine: &mut blade_engine::Engine,
    assets: &Path,
    out_dir: &Path,
    planet: &crate::planet::GeneratedPlanet,
    planet_cfg: crate::config::Planet,
    landmark: Landmark,
) -> Vec<blade_engine::ObjectHandle> {
    let Some(model) = write(out_dir, landmark) else {
        return Vec::new();
    };
    let rel = model
        .strip_prefix(assets)
        .unwrap_or(&model)
        .to_string_lossy()
        .into_owned();
    let dirs: Vec<glam::Vec3> = planet.track.iter().map(|s| s.normal).collect();
    let count = match landmark {
        Landmark::FrostShelf => 4,
        Landmark::CalderaRim => 5,
        Landmark::CanyonWall => 6,
        _ => 0,
    };
    let mut handles = Vec::new();
    for k in 0..count {
        let i = if landmark == Landmark::CanyonWall {
            planet.track.len() * (k + 1) / 7
        } else {
            planet.track.len() * (k + 1) / 48
        };
        let sample = &planet.track[i % planet.track.len()];
        let side = sample.normal.cross(sample.tangent).normalize_or_zero();
        let gap = planet.track_width * 0.5
            + if landmark == Landmark::CalderaRim {
                6.0
            } else if landmark == Landmark::CanyonWall {
                10.0
            } else {
                1.2
            };
        let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
        let ahead = sample.tangent
            * (if landmark == Landmark::CalderaRim {
                48.0
            } else {
                70.0
            } + k as f32 * 18.0);
        let mut dir = (sample.position + ahead + side * gap * sign).normalize_or_zero();
        if landmark == Landmark::CalderaRim {
            dir = (sample.position + ahead + side * gap * sign + sample.normal * 2.0)
                .normalize_or_zero();
        }
        let height = crate::planet::surface_height(dir, planet_cfg, &dirs);
        let position = dir
            * (height
                + if landmark == Landmark::CalderaRim {
                    3.0
                } else {
                    0.2
                });
        let object = blade_engine::config::Object {
            name: format!("landmark-{k}"),
            visuals: vec![blade_engine::config::Visual {
                model: rel.clone(),
                ..Default::default()
            }],
            colliders: Vec::new(),
            additional_mass: None,
        };
        handles.push(engine.add_object(
            &object,
            blade_engine::Transform {
                position: position.into(),
                orientation: crate::planet::surface_quat(dir, sample.tangent).into(),
            },
            blade_engine::DynamicInput::Empty,
        ));
    }
    handles
}
