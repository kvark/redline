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

/// Writes a landmark model, or None when this circuit has no ground landmark.
pub fn write(out_dir: &Path, landmark: Landmark) -> Option<std::path::PathBuf> {
    let mesh = match landmark {
        Landmark::FrostShelf => box_mesh("frost-shelf", [7.0, 1.6, 4.0], [0.90, 0.94, 0.96, 1.0]),
        Landmark::CalderaRim => box_mesh("caldera-rim", [4.5, 14.0, 3.2], [0.78, 0.70, 0.62, 1.0]),
        Landmark::None | Landmark::MarsInSky => return None,
    };
    let path = out_dir.join("landmark.glb");
    crate::glb::write_glb(&path, &[mesh]).ok()?;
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
        _ => 0,
    };
    let mut handles = Vec::new();
    for k in 0..count {
        let i = planet.track.len() * (k + 1) / 48;
        let sample = &planet.track[i % planet.track.len()];
        let side = sample.normal.cross(sample.tangent).normalize_or_zero();
        let gap = planet.track_width * 0.5
            + if landmark == Landmark::CalderaRim {
                6.0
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
