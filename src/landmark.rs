//! One signature landmark per circuit, visual only.

use std::path::Path;

use crate::look::Landmark;

/// Small deterministic generator owned by landmark geometry. It never touches
/// the simulation RNG stream.
struct FacetRng(u32);

impl FacetRng {
    fn new(seed: u32) -> Self {
        Self(seed | 1)
    }

    fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / 16_777_216.0
    }

    /// Uniform in -1..1.
    fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

/// Parameters for one jittered, extruded polygon.
struct Slab {
    name: String,
    /// Outline radii along local X (across) and Z (along the track).
    radius: [f32; 2],
    sides: usize,
    /// Extrusion from y0 to y1, before tilt.
    y0: f32,
    y1: f32,
    /// Fraction of the radius each outline vertex may move.
    jitter: f32,
    seed: u32,
    offset: [f32; 3],
    /// Tilt about local X and Z, in radians.
    tilt: [f32; 2],
    /// Top outline scale relative to the bottom, so walls can lean or overhang.
    top_scale: f32,
    color: [f32; 4],
}

/// Whether a counterclockwise outline is star-shaped around its vertex centroid.
fn star_shaped(outline: &[[f32; 2]]) -> bool {
    let n = outline.len();
    let cx = outline.iter().map(|p| p[0]).sum::<f32>() / n as f32;
    let cz = outline.iter().map(|p| p[1]).sum::<f32>() / n as f32;
    (0..n).all(|k| {
        let a = outline[k];
        let b = outline[(k + 1) % n];
        (a[0] - cx) * (b[1] - cz) - (a[1] - cz) * (b[0] - cx) > 0.0
    })
}

/// Shared procedural helper: a deterministic jittered polygon, extruded and
/// closed, with one flat normal per face.
fn extruded_polygon(slab: &Slab) -> crate::glb::MeshData {
    let mut rng = FacetRng::new(slab.seed);
    let n = slab.sides.max(3);
    // Radial jitter keeps every vertex on its own ray, in angular order.
    let jitter = slab.jitter.clamp(0.0, 0.35);
    let mut factors = Vec::with_capacity(n);
    let rays: Vec<[f32; 2]> = (0..n)
        .map(|k| {
            let a = k as f32 * std::f32::consts::TAU / n as f32;
            let (s, c) = a.sin_cos();
            factors.push(jitter * rng.signed());
            [c * slab.radius[0], s * slab.radius[1]]
        })
        .collect();
    let mut outline: Vec<[f32; 2]>;
    loop {
        outline = rays
            .iter()
            .zip(&factors)
            .map(|(ray, f)| [ray[0] * (1.0 + f), ray[1] * (1.0 + f)])
            .collect();
        if star_shaped(&outline) || factors.iter().all(|f| f.abs() < 1e-6) {
            break;
        }
        // Reduce the jitter until the centroid sees the whole outline.
        for f in &mut factors {
            *f *= 0.5;
        }
    }

    let (sx, cx) = slab.tilt[0].sin_cos();
    let (sz, cz) = slab.tilt[1].sin_cos();
    let place = |x: f32, y: f32, z: f32| -> [f32; 3] {
        // Tilt about X, then Z, then translate.
        let y1 = y * cx - z * sx;
        let z1 = y * sx + z * cx;
        let x2 = x * cz - y1 * sz;
        let y2 = x * sz + y1 * cz;
        [
            x2 + slab.offset[0],
            y2 + slab.offset[1],
            z1 + slab.offset[2],
        ]
    };

    let bottom: Vec<[f32; 3]> = outline.iter().map(|p| place(p[0], slab.y0, p[1])).collect();
    let top: Vec<[f32; 3]> = outline
        .iter()
        .map(|p| place(p[0] * slab.top_scale, slab.y1, p[1] * slab.top_scale))
        .collect();

    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut indices = Vec::new();
    let mut face = |pts: &[[f32; 3]]| {
        let a = glam::Vec3::from(pts[0]);
        let b = glam::Vec3::from(pts[1]);
        let c = glam::Vec3::from(pts[2]);
        let normal = (b - a).cross(c - a).normalize_or_zero();
        let base = positions.len() as u32;
        for p in pts {
            positions.push(*p);
            normals.push(normal.into());
        }
        for k in 1..pts.len() as u32 - 1 {
            indices.extend([base, base + k, base + k + 1]);
        }
    };

    // Sides. Winding follows the outline so faces point outward.
    for k in 0..n {
        let j = (k + 1) % n;
        face(&[bottom[k], bottom[j], top[j], top[k]]);
    }
    // Caps: fan from one centre vertex, since jittered outlines can be concave.
    let mut top_cap = top;
    top_cap.reverse();
    for ring in [&top_cap, &bottom] {
        let mut centre = glam::Vec3::ZERO;
        for p in ring {
            centre += glam::Vec3::from(*p);
        }
        centre /= n as f32;
        let mut local_normal = glam::Vec3::ZERO;
        for k in 0..n {
            let a = glam::Vec3::from(ring[k]) - centre;
            let b = glam::Vec3::from(ring[(k + 1) % n]) - centre;
            local_normal += a.cross(b);
        }
        local_normal = local_normal.normalize_or_zero();
        let base = positions.len() as u32;
        positions.push(centre.into());
        normals.push(local_normal.into());
        for p in ring {
            positions.push(*p);
            normals.push(local_normal.into());
        }
        for k in 0..n as u32 {
            indices.extend([base, base + 1 + k, base + 1 + (k + 1) % n as u32]);
        }
    }

    let nverts = positions.len();
    crate::glb::MeshData {
        name: slab.name.clone(),
        positions,
        normals,
        tex_coords: vec![[0.0, 0.0]; nverts],
        indices,
        base_color: slab.color,
        metallic: 0.0,
        roughness: 0.92,
        emissive: [0.0; 3],
    }
}

/// Stepped canyon wall after the layered upper walls of Valles Marineris.
/// Each ledge is a run of short, irregular chunks so the long face breaks up,
/// with varied depth, slight overhangs, and talus at the base.
fn canyon_wall() -> Vec<crate::glb::MeshData> {
    // radius [across, along], y0, y1, across offset, top scale, colour.
    let layers = [
        ([5.0, 12.0], 0.0, 5.4, 0.0, 0.94, [0.55, 0.16, 0.38, 1.0]),
        ([4.3, 10.5], 4.8, 10.6, 1.2, 1.08, [0.86, 0.34, 0.58, 1.0]),
        ([3.6, 9.0], 10.0, 15.4, -1.1, 0.92, [0.62, 0.18, 0.46, 1.0]),
        ([2.9, 7.4], 14.8, 20.2, 1.4, 1.10, [0.95, 0.48, 0.68, 1.0]),
        ([2.1, 5.6], 19.6, 25.0, 0.2, 0.86, [0.70, 0.24, 0.52, 1.0]),
    ];
    let mut meshes = Vec::new();
    for (i, &(radius, y0, y1, across, top_scale, color)) in layers.iter().enumerate() {
        let chunks = 3 - (i / 3);
        let span = radius[1] * 1.55;
        for c in 0..chunks {
            let along = (c as f32 - (chunks as f32 - 1.0) * 0.5) * span;
            let depth = 1.0 + 0.18 * ((i + c) % 3) as f32 - 0.12 * (c % 2) as f32;
            meshes.push(extruded_polygon(&Slab {
                name: format!("canyon-stratum-{i}-{c}"),
                radius: [radius[0] * depth, radius[1] * (0.92 + 0.08 * c as f32)],
                sides: 9,
                y0,
                y1: y1 + 0.35 * ((c + i) % 2) as f32,
                jitter: 0.26,
                seed: 0x5641_4C00 + i as u32 * 17 + c as u32 * 5,
                offset: [across + 0.7 * (c as f32 - 1.0), 0.0, along],
                tilt: [0.0, 0.04 * (c as f32 - 1.0)],
                top_scale,
                color,
            }));
        }
    }
    // Talus shed from the wall, piled along the base.
    for (i, (along, across, size)) in [
        (-24.0, 5.6, 2.6),
        (-14.0, -6.0, 2.0),
        (-4.0, 6.4, 3.0),
        (7.0, -5.6, 2.2),
        (17.0, 5.8, 2.7),
        (26.0, -5.0, 1.8),
    ]
    .into_iter()
    .enumerate()
    {
        meshes.push(extruded_polygon(&Slab {
            name: format!("canyon-talus-{i}"),
            radius: [size, size * 1.5],
            sides: 7,
            y0: 0.0,
            y1: size * 0.75,
            jitter: 0.32,
            seed: 0x5441_4C00 + i as u32 * 31,
            offset: [across, 0.0, along],
            tilt: [0.16 * if i % 2 == 0 { 1.0 } else { -1.0 }, 0.1],
            top_scale: 0.42,
            color: [0.48, 0.20, 0.32, 1.0],
        }));
    }
    meshes
}

/// Chipped frost plates after seasonal frost in Hellas: irregular outlines,
/// faceted edges, and a slight tilt.
fn frost_shelf() -> Vec<crate::glb::MeshData> {
    let plates = [
        ([7.2, 4.2], [0.0, 0.0, 0.0], 1.5, [0.04, -0.03]),
        ([4.4, 2.8], [3.6, 0.35, 2.2], 1.1, [-0.08, 0.06]),
        ([3.6, 2.4], [-3.8, 0.2, -1.8], 0.9, [0.07, 0.05]),
        ([2.6, 1.8], [1.4, 0.55, -2.6], 0.7, [-0.05, -0.09]),
    ];
    plates
        .iter()
        .enumerate()
        .map(|(i, &(radius, offset, height, tilt))| {
            extruded_polygon(&Slab {
                name: format!("frost-plate-{i}"),
                radius,
                sides: 9,
                y0: 0.0,
                y1: height,
                jitter: 0.22,
                seed: 0x4845_4C00 + i as u32 * 23,
                offset,
                tilt,
                top_scale: 0.92,
                color: if i % 2 == 0 {
                    [0.90, 0.94, 0.96, 1.0]
                } else {
                    [0.78, 0.86, 0.92, 1.0]
                },
            })
        })
        .collect()
}

/// Jagged, slumped scarp blocks with a terraced rim, after the Olympus Mons
/// caldera rim.
fn caldera_rim() -> Vec<crate::glb::MeshData> {
    // Local +X points away from the track on both sides of the circuit.
    let blocks = [
        (
            [6.0, 5.5],
            -4.0,
            10.0,
            [4.3, 0.0, 0.0],
            [0.0, -0.01],
            0.94,
            [0.78, 0.7, 0.62, 1.0],
        ),
        (
            [5.4, 4.8],
            8.5,
            21.0,
            [4.8, 0.0, 0.5],
            [0.0, 0.0],
            0.9,
            [0.7, 0.62, 0.56, 1.0],
        ),
        (
            [4.8, 4.2],
            19.5,
            32.0,
            [5.2, 0.0, -0.3],
            [0.0, 0.0],
            0.84,
            [0.84, 0.76, 0.66, 1.0],
        ),
        // Slumped blocks leaning off the scarp along the track.
        (
            [4.0, 3.2],
            -4.0,
            8.0,
            [2.0, 0.0, 6.5],
            [0.12, 0.0],
            0.62,
            [0.64, 0.56, 0.5, 1.0],
        ),
        (
            [3.8, 3.0],
            -4.0,
            6.0,
            [1.8, 0.0, -6.5],
            [-0.12, 0.0],
            0.58,
            [0.6, 0.52, 0.48, 1.0],
        ),
    ];
    blocks
        .iter()
        .enumerate()
        .map(|(i, &(radius, y0, y1, offset, tilt, top_scale, color))| {
            extruded_polygon(&Slab {
                name: format!("caldera-block-{i}"),
                radius,
                sides: 8,
                y0,
                y1,
                jitter: 0.24,
                seed: 0x4F4C_5900 + i as u32 * 29,
                offset,
                tilt,
                top_scale,
                color,
            })
        })
        .collect()
}

/// Distance from the track edge to the centre of an Olympus scarp.
const CALDERA_GAP: f32 = 5.0;
const CALDERA_SLOTS: [f32; 5] = [0.178, 0.230, 0.30, 0.52, 0.77];

/// Writes a landmark model, or None when this circuit has no ground landmark.
pub fn write(out_dir: &Path, landmark: Landmark) -> Option<std::path::PathBuf> {
    let meshes = match landmark {
        Landmark::FrostShelf => frost_shelf(),
        Landmark::CalderaRim => caldera_rim(),
        Landmark::CanyonWall => canyon_wall(),
        Landmark::None | Landmark::MarsInSky => return None,
    };
    let path = out_dir.join("landmark.glb");
    crate::glb::write_glb(&path, &meshes).ok()?;
    Some(path)
}
/// Direction and tangent of an Olympus scarp, anchored beside the curved track.
fn caldera_placement(
    planet: &crate::planet::GeneratedPlanet,
    cfg: crate::config::Planet,
    dirs: &[glam::Vec3],
    k: usize,
) -> (glam::Vec3, glam::Vec3, glam::Vec3) {
    let i = (planet.track.len() as f32 * CALDERA_SLOTS[k]) as usize % planet.track.len();
    let sample = &planet.track[i];
    let side = sample.normal.cross(sample.tangent).normalize_or_zero();
    let sign = if k < 2 || k % 2 == 0 { 1.0 } else { -1.0 };
    let gap = planet.track_width * 0.5 + CALDERA_GAP;
    let dir = (sample.position + side * gap * sign + sample.normal * 2.0).normalize_or_zero();
    let position = dir * (crate::planet::surface_height(dir, cfg, dirs) + 3.0);
    // Turn the scarp on the opposite side so its body always extends outward.
    let tangent = if sign < 0.0 {
        -sample.tangent
    } else {
        sample.tangent
    };
    (dir, position, tangent)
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
    // Lap fractions from the Valles profile: the long sweeper near 0.15 and
    // the crest near 0.27. Each stretch is flanked on both sides.
    let canyon_slots = [
        (0.15, 1.0),
        (0.15, -1.0),
        (0.27, 1.0),
        (0.27, -1.0),
        (0.84, 1.0),
        (0.84, -1.0),
    ];
    let mut handles = Vec::new();
    for k in 0..count {
        let i = if landmark == Landmark::CanyonWall {
            (planet.track.len() as f32 * canyon_slots.get(k).map(|slot| slot.0).unwrap_or(0.0))
                as usize
        } else if landmark == Landmark::CalderaRim {
            // Anchor directly on the curved track near the opening climb, then
            // spread the remaining scarps around the lap.
            (planet.track.len() as f32 * CALDERA_SLOTS[k]) as usize
        } else {
            planet.track.len() * (k + 1) / 48
        };
        let sample = &planet.track[i % planet.track.len()];
        let side = sample.normal.cross(sample.tangent).normalize_or_zero();
        let gap = planet.track_width * 0.5
            + if landmark == Landmark::CalderaRim {
                CALDERA_GAP
            } else if landmark == Landmark::CanyonWall {
                8.0
            } else {
                1.2
            };
        let sign = if landmark == Landmark::CanyonWall {
            canyon_slots.get(k).map(|slot| slot.1).unwrap_or(1.0)
        } else if landmark == Landmark::CalderaRim {
            if k < 2 || k % 2 == 0 { 1.0 } else { -1.0 }
        } else if k % 2 == 0 {
            1.0
        } else {
            -1.0
        };
        let ahead = if landmark == Landmark::CanyonWall || landmark == Landmark::CalderaRim {
            glam::Vec3::ZERO
        } else {
            sample.tangent * (70.0 + k as f32 * 18.0)
        };
        let mut dir = (sample.position + ahead + side * gap * sign).normalize_or_zero();
        if landmark == Landmark::CalderaRim {
            dir = (sample.position + side * gap * sign + sample.normal * 2.0).normalize_or_zero();
        }
        let (position, tangent) = if landmark == Landmark::CalderaRim {
            let placement = caldera_placement(planet, planet_cfg, &dirs, k);
            (placement.1, placement.2)
        } else {
            let height = crate::planet::surface_height(dir, planet_cfg, &dirs);
            (dir * (height + 0.2), sample.tangent)
        };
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
                orientation: crate::planet::surface_quat(dir, tangent).into(),
            },
            blade_engine::DynamicInput::Empty,
        ));
    }
    handles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landmark_caps_face_outward_from_their_centres() {
        for mesh in canyon_wall()
            .into_iter()
            .chain(frost_shelf())
            .chain(caldera_rim())
        {
            // 4 side vertices per outline edge, plus two caps with a centre each.
            let n = (mesh.positions.len() - 2) / 6;
            assert_eq!(mesh.indices.len() / 3, 4 * n, "{}", mesh.name);
            let caps = &mesh.positions[4 * n..];
            let top = glam::Vec3::from(caps[0]);
            let bottom = glam::Vec3::from(caps[n + 1]);
            let up = top - bottom;
            for (i, tri) in mesh.indices[6 * n..].chunks_exact(3).enumerate() {
                let a = glam::Vec3::from(mesh.positions[tri[0] as usize]);
                let b = glam::Vec3::from(mesh.positions[tri[1] as usize]);
                let c = glam::Vec3::from(mesh.positions[tri[2] as usize]);
                let normal = (b - a).cross(c - a);
                let direction = if i < n { up } else { -up };
                assert!(
                    normal.dot(direction) > 0.0,
                    "{} cap triangle {i}",
                    mesh.name
                );
                let stored = glam::Vec3::from(mesh.normals[tri[0] as usize]);
                assert!(normal.dot(stored) > 0.0, "{} cap normal {i}", mesh.name);
            }
        }
    }

    #[test]
    fn olympus_scarps_stay_beyond_the_track_edge() {
        let map = crate::menu::MapId::OlympusClimb;
        let cfg = map.planet();
        let out = std::env::temp_dir().join(format!("redline-olympus-test-{}", std::process::id()));
        let planet = crate::planet::generate(cfg, &out, crate::look::look(map));
        let dirs: Vec<glam::Vec3> = planet.track.iter().map(|s| s.normal).collect();
        for k in 0..CALDERA_SLOTS.len() {
            let (dir, position, tangent) = caldera_placement(&planet, cfg, &dirs, k);
            let rotation = crate::planet::surface_quat(dir, tangent);
            for mesh in caldera_rim() {
                for p in &mesh.positions {
                    let world = position + rotation * glam::Vec3::from(*p);
                    let nearest = dirs
                        .iter()
                        .map(|d| d.dot(world.normalize_or_zero()).clamp(-1.0, 1.0).acos())
                        .fold(f32::INFINITY, f32::min)
                        * planet.radius;
                    assert!(
                        nearest > planet.track_width * 0.5 + 1.0,
                        "scarp {k}, {} at {p:?}: {nearest} m from track centre",
                        mesh.name
                    );
                }
            }
        }
        let _ = std::fs::remove_dir_all(&out);
    }
}
