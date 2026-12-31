//! Procedural wheeled racer body: a low wedge fuselage with an airbox and
//! canopy, faired side pods over the wheels (lower halves left visible, wide
//! enough to clear a tyre at full steering lock), aerofoil wings with
//! endplates, a vented engine cowl, a diffuser and glowing nozzles with a flare
//! halo. Built in the physics body frame (+Z forward, +Y up) as convex lofts.
//! Normals are smoothed across soft edges only. Visual only: colliders and
//! wheels are untouched.

use std::collections::HashMap;

use glam::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    /// Takes the team livery.
    Paint,
    Glass,
    Trim,
    Glow,
    /// Dimmer team-colored flare around a nozzle.
    Halo,
    /// Near-black inlets, louvres and panel lines.
    Vent,
}

/// Where the wheels sit, from the vehicle config and kit.
#[derive(Clone, Copy)]
pub struct Stance {
    pub half_track: f32,
    pub front_z: f32,
    pub rear_z: f32,
    pub axle_y: f32,
    pub wheel_radius: f32,
    /// Kit mass scale: heavier kits get chunkier pods.
    pub bulk: f32,
    /// Wheel half width and front steering lock (rad), from vehicle.ron:
    /// the pods are faired to clear a tyre at full lock.
    pub tyre_half_width: f32,
    pub max_steer: f32,
}

/// Livery projection frame: flanks run back from `nose_z` and down from
/// `top_y`; the roof runs across `2 * half_width`.
pub struct Frame {
    pub nose_z: f32,
    pub length: f32,
    pub top_y: f32,
    pub height: f32,
    pub half_width: f32,
}

/// Surface, corners and smoothed vertex normals.
pub type Tri = (Surface, [Vec3; 3], [Vec3; 3]);
type Raw = (Surface, [Vec3; 3]);

/// Faces meeting at less than this angle share smooth normals.
const SMOOTH_COS: f32 = 0.766;

/// Six-sided section centered on `x0`: bottom `flare` times the beltline half
/// width, top 0.6 times it, widest at 40% of the height.
fn section(x0: f32, z: f32, hm: f32, y0: f32, y1: f32, flare: f32) -> Vec<Vec3> {
    let (hb, ht, ym) = (hm * flare, hm * 0.6, y0 + (y1 - y0) * 0.4);
    [
        (-hb, y0),
        (hb, y0),
        (hm, ym),
        (ht, y1),
        (-ht, y1),
        (-hm, ym),
    ]
    .map(|(x, y)| Vec3::new(x0 + x, y, z))
    .to_vec()
}

fn hex(x0: f32, z: f32, hm: f32, y0: f32, y1: f32) -> Vec<Vec3> {
    section(x0, z, hm, y0, y1, 0.8)
}

fn rect(x0: f32, x1: f32, y0: f32, y1: f32, z: f32) -> Vec<Vec3> {
    [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
        .map(|(x, y)| Vec3::new(x, y, z))
        .to_vec()
}

fn disc(x0: f32, y0: f32, z: f32, r: f32, n: usize) -> Vec<Vec3> {
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            Vec3::new(x0 + r * a.cos(), y0 + r * a.sin(), z)
        })
        .collect()
}

/// Skin consecutive convex rings and cap both ends, every face wound outward.
fn loft(out: &mut Vec<Raw>, s: Surface, rings: &[Vec<Vec3>]) {
    let center = |r: &[Vec3]| r.iter().copied().sum::<Vec3>() / r.len() as f32;
    let mut push = |t: [Vec3; 3], inside: Vec3| {
        let n = (t[1] - t[0]).cross(t[2] - t[0]);
        if n.length_squared() > 1e-12 {
            let outward = n.dot((t[0] + t[1] + t[2]) / 3.0 - inside) >= 0.0;
            out.push((s, if outward { t } else { [t[0], t[2], t[1]] }));
        }
    };
    for w in rings.windows(2) {
        let inside = (center(&w[0]) + center(&w[1])) * 0.5;
        let k = w[0].len();
        for i in 0..k {
            let j = (i + 1) % k;
            push([w[0][i], w[0][j], w[1][j]], inside);
            push([w[0][i], w[1][j], w[1][i]], inside);
        }
    }
    let n = rings.len();
    for (cap, next) in [(&rings[0], &rings[1]), (&rings[n - 1], &rings[n - 2])] {
        let inside = center(next);
        for i in 1..cap.len() - 1 {
            push([cap[0], cap[i], cap[i + 1]], inside);
        }
    }
}

/// A thin box between two z planes.
fn slab(out: &mut Vec<Raw>, s: Surface, x: [f32; 2], y: [f32; 2], z: [f32; 2]) {
    loft(out, s, &z.map(|z| rect(x[0], x[1], y[0], y[1], z)));
}

/// Linear blend of table rows (z first, descending) at `z`.
fn at<const N: usize>(rows: &[[f32; N]], z: f32) -> [f32; N] {
    let k = rows
        .iter()
        .position(|r| r[0] < z)
        .unwrap_or(rows.len() - 1)
        .max(1);
    let (a, b) = (rows[k - 1], rows[k]);
    let t = ((a[0] - z) / (a[0] - b[0])).clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// Aerofoil section (chord fraction, height fraction): blunt nose, cambered
/// top, flat bottom, sharp tail. Convex, so it lofts.
#[rustfmt::skip]
const FOIL: [(f32, f32); 8] = [
    (0.0, 0.08), (0.06, 0.0), (1.0, 0.0), (1.0, 0.12),
    (0.7, 0.55), (0.35, 1.0), (0.1, 0.9), (0.0, 0.35),
];

fn foil(x: f32, z: f32, chord: f32, y: f32, thick: f32) -> Vec<Vec3> {
    FOIL.iter()
        .map(|&(t, k)| Vec3::new(x, y + k * thick, z - t * chord))
        .collect()
}

/// Splitter section (z ahead of the front axle, y above the axle): a chamfered wedge.
#[rustfmt::skip]
const SPLITTER: [(f32, f32); 6] = [
    (0.90, -0.025), (0.78, 0.02), (0.50, 0.035), (0.46, -0.01), (0.55, -0.04), (0.85, -0.04),
];

/// Half width the front pods need to hold a tyre at full steering lock.
pub fn tyre_reach(s: &Stance, steer: f32) -> f32 {
    s.tyre_half_width * steer.cos() + s.wheel_radius * steer.sin()
}

pub fn build(s: Stance) -> (Vec<Tri>, Frame) {
    let (h, f, r, ay, wr) = (s.half_track, s.front_z, s.rear_z, s.axle_y, s.wheel_radius);
    let bulk = s.bulk.clamp(0.6, 1.6);
    let c = (h - 0.15).max(0.16);
    let pod = 0.2 * (0.85 + 0.15 * bulk);
    let wide = ((tyre_reach(&s, s.max_steer) + 0.025) / 0.92).max(pod * 1.1);
    let wx = h + wide;
    let top = ay + wr + 0.12 + 0.04 * bulk;
    let lift = 0.05 * (bulk - 1.0);
    let mut out = Vec::new();
    use Surface::*;
    // Fuselage: a long low wedge from a needle nose back to the engine bay.
    #[rustfmt::skip]
    let fuselage = [
        [f + 0.95, 0.06, -0.10, -0.03], [f + 0.45, c * 0.8, -0.12, 0.10],
        [f - 0.1, c, -0.12, 0.22 + lift], [r + 0.6, c, -0.12, 0.28 + lift],
        [r - 0.2, c * 0.95, -0.12, 0.27 + lift], [r - 0.45, c * 0.85, -0.08, 0.24 + lift],
    ];
    let rings: Vec<_> = fuselage
        .iter()
        .map(|&[z, w, y0, y1]| hex(0.0, z, w, y0, y1))
        .collect();
    loft(&mut out, Paint, &rings);
    // Panel lines across the nose and rear deck.
    for z in [f + 0.62, f + 0.3, r + 0.0, r - 0.17, r - 0.32] {
        let [w, y1] = [1, 3].map(|i| at(&fuselage, z)[i]);
        slab(
            &mut out,
            Vent,
            [-w * 0.58, w * 0.58],
            [y1 + 0.006, y1 + 0.012],
            [z, z - 0.012],
        );
    }
    // Canopy: a dark teardrop bubble set into the spine.
    let cy = 0.2 + lift;
    #[rustfmt::skip]
    let canopy = [(f + 0.05, 0.04, 0.02), (f - 0.4, c * 0.55, 0.2), (r + 0.45, c * 0.5, 0.17), (r + 0.1, 0.04, 0.06)];
    let rings: Vec<_> = canopy
        .iter()
        .map(|&(z, w, t)| hex(0.0, z, w, cy, cy + t))
        .collect();
    loft(&mut out, Glass, &rings);
    // Airbox behind the driver with a dark mouth.
    #[rustfmt::skip]
    let airbox = [(r + 0.12, 0.40), (r - 0.12, 0.34), (r - 0.4, 0.25)];
    let rings: Vec<_> = airbox
        .iter()
        .enumerate()
        .map(|(i, &(z, y1))| hex(0.0, z, c * (0.3 - 0.05 * i as f32), 0.2 + lift, y1 + lift))
        .collect();
    loft(&mut out, Trim, &rings);
    let m = c * 0.3 * 0.6 * 0.9;
    slab(
        &mut out,
        Vent,
        [-m, m],
        [0.27 + lift, 0.37 + lift],
        [r + 0.128, r + 0.122],
    );
    // Dorsal shark fin running from the airbox back toward the rear wing.
    #[rustfmt::skip]
    let fin_profile = [
        (r - 0.10, 0.25 + lift, 0.35 + lift),
        (r - 0.28, 0.23 + lift, 0.39 + lift),
        (r - 0.44, 0.20 + lift, 0.33 + lift),
    ];
    let fin_rings: Vec<_> = fin_profile
        .iter()
        .map(|&(z, y0, y1)| rect(-0.016, 0.016, y0, y1, z))
        .collect();
    loft(&mut out, Paint, &fin_rings);
    let fin_crest: Vec<_> = fin_profile
        .iter()
        .map(|&(z, _, y1)| rect(-0.018, 0.018, y1 - 0.014, y1 + 0.008, z))
        .collect();
    loft(&mut out, Trim, &fin_crest);
    // Side pods fair over both wheels, bulging at the axles, with a waist between.
    let bulge = |a: f32, up: f32| {
        [
            [a + 0.38, pod, ay, top - 0.04 + up, 0.85],
            [a + 0.2, wide, ay, top + up, 0.92],
            [a - 0.2, wide, ay, top + up, 0.92],
            [a - 0.38, pod, ay, top - 0.04 + up, 0.85],
        ]
    };
    let mut pods = vec![[f + 0.62, 0.05, ay + 0.04, ay + 0.12, 0.8]];
    pods.extend(bulge(f, 0.0));
    pods.push([(f + r) * 0.5, pod * 0.85, ay + 0.02, top - 0.08, 0.8]);
    pods.extend(bulge(r, 0.02));
    pods.push([r - 0.65, pod * 0.55, ay + 0.08, top - 0.08, 0.8]);
    let (wy, nr) = (top + 0.26, 0.065);
    let nx = (c * 0.4).max(nr * 1.35);
    for sx in [-1.0f32, 1.0] {
        let rings: Vec<_> = pods
            .iter()
            .map(|&[z, w, y0, y1, fl]| section(sx * h, z, w, y0, y1, fl))
            .collect();
        loft(&mut out, Paint, &rings);
        // Sculpted sidepod air intake on the forward shoulder + dorsal seam.
        let iz = (f + r) * 0.5 + 0.22;
        let [iw, iy0, iy1, _] = [1, 2, 3, 4].map(|i| at(&pods, iz)[i]);
        let ix = sx * h;
        let intake_lip = [iz + 0.05, iz - 0.08].map(|z| {
            rect(
                ix - iw * 0.58,
                ix + iw * 0.58,
                iy0 + (iy1 - iy0) * 0.38,
                iy1 - 0.01,
                z,
            )
        });
        loft(&mut out, Trim, &intake_lip);
        slab(
            &mut out,
            Vent,
            [ix - iw * 0.46, ix + iw * 0.46],
            [iy0 + (iy1 - iy0) * 0.44, iy1 - 0.025],
            [iz + 0.056, iz + 0.044],
        );
        for z in [f - 0.22, (f + r) * 0.5, r + 0.22] {
            let [pw, _, py1, _] = [1, 2, 3, 4].map(|i| at(&pods, z)[i]);
            slab(
                &mut out,
                Vent,
                [ix - pw * 0.42, ix + pw * 0.42],
                [py1 + 0.003, py1 + 0.009],
                [z, z - 0.014],
            );
        }
        // Gills on the rear pod wall.
        for z in [r - 0.1, r - 0.19, r - 0.28] {
            let [w, y0, y1, _] = [1, 2, 3, 4].map(|i| at(&pods, z)[i]);
            let ym = y0 + (y1 - y0) * 0.4;
            let x = [sx * (h + w * 0.7), sx * (h + w + 0.008)];
            slab(
                &mut out,
                Vent,
                [x[0].min(x[1]), x[0].max(x[1])],
                [ym + 0.01, ym + 0.07],
                [z, z - 0.04],
            );
        }
        // Wing struts and swept endplates.
        let x = sx * c * 0.5;
        let strut = [r - 0.3, r - 0.42].map(|z| rect(x - 0.025, x + 0.025, 0.15, wy, z));
        loft(&mut out, Trim, &strut);
        #[rustfmt::skip]
        let plate = [(-0.02, -0.06), (-0.45, -0.12), (-0.70, -0.02), (-0.72, 0.2), (-0.30, 0.14), (-0.03, 0.08)];
        let rings = [-0.02, 0.02].map(|dx| {
            plate
                .iter()
                .map(|&(z, y)| Vec3::new(sx * wx + dx, wy + y, r + z))
                .collect::<Vec<_>>()
        });
        loft(&mut out, Trim, &rings);
        // Rear wing endplate tail-light bar in the team glow colour.
        let lx = [sx * wx - 0.012, sx * wx + 0.012];
        slab(
            &mut out,
            Glow,
            [lx[0].min(lx[1]), lx[0].max(lx[1])],
            [wy - 0.01, wy + 0.16],
            [r - 0.70, r - 0.735],
        );
        // Dark outer exhaust shroud framing the glowing inner thruster core.
        let x = sx * nx;
        let shroud = [
            disc(x, 0.07, r - 0.66, nr * 1.24, 8),
            disc(x, 0.07, r - 0.79, nr * 1.12, 8),
        ];
        loft(&mut out, Trim, &shroud);
        let nozzle = [
            disc(x, 0.07, r - 0.72, nr * 0.92, 8),
            disc(x, 0.07, r - 0.835, nr * 0.78, 8),
        ];
        loft(&mut out, Glow, &nozzle);
        let (a, b) = (
            disc(x, 0.07, r - 0.82, nr, 8),
            disc(x, 0.07, r - 0.89, nr * 1.8, 8),
        );
        for i in 0..8 {
            let j = (i + 1) % 8;
            for t in [[a[i], b[i], b[j]], [a[i], b[j], a[j]]] {
                out.push((Halo, t));
                out.push((Halo, [t[0], t[2], t[1]]));
            }
        }
    }
    // Main plane and flap, each a cambered aerofoil with raised tips.
    let tip = |x: f32| 0.035 * (x / (wx - 0.02)).powi(2);
    let xs = [-(wx - 0.02), -wx * 0.5, 0.0, wx * 0.5, wx - 0.02];
    let main: Vec<_> = xs
        .iter()
        .map(|&x| foil(x, r - 0.1, 0.4, wy + tip(x), 0.075))
        .collect();
    loft(&mut out, Paint, &main);
    let flap: Vec<_> = xs
        .iter()
        .map(|&x| foil(x, r - 0.36, 0.3, wy + 0.09 + tip(x), 0.05))
        .collect();
    loft(&mut out, Paint, &flap);
    // Splitter: a chamfered wedge whose tips sweep back.
    let z0 = f + 0.68;
    let splitter: Vec<Vec<Vec3>> = [(-wx, 0.55), (-wx * 0.8, 1.0), (wx * 0.8, 1.0), (wx, 0.55)]
        .iter()
        .map(|&(x, k)| {
            SPLITTER
                .iter()
                .map(|&(dz, dy)| Vec3::new(x, ay + dy, z0 + (f + dz - z0) * k))
                .collect()
        })
        .collect();
    loft(&mut out, Paint, &splitter);
    // Engine cowl tapering to the nozzles, louvred on both flanks.
    #[rustfmt::skip]
    let cowl = [[r - 0.35, c * 0.78, -0.08, 0.235 + lift], [r - 0.54, c * 0.66, -0.05, 0.19 + lift], [r - 0.74, c * 0.5, 0.0, 0.13 + lift]];
    let rings: Vec<_> = cowl
        .iter()
        .map(|&[z, w, y0, y1]| hex(0.0, z, w, y0, y1))
        .collect();
    loft(&mut out, Trim, &rings);
    for k in 0..4 {
        let z = r - 0.43 - 0.07 * k as f32;
        let [w, y0, y1] = [1, 2, 3].map(|i| at(&cowl, z)[i]);
        let ym = y0 + (y1 - y0) * 0.4;
        for sx in [-1.0f32, 1.0] {
            let (a, b) = (sx * w * 0.8, sx * (w + 0.006));
            slab(
                &mut out,
                Vent,
                [a.min(b), a.max(b)],
                [ym, ym + 0.05],
                [z, z - 0.035],
            );
        }
    }
    // Diffuser ramp under the tail.
    let ramp = [(r - 0.45, -0.12, -0.05), (r - 0.9, -0.04, 0.01)]
        .map(|(z, y0, y1)| rect(-c * 0.7, c * 0.7, y0, y1, z));
    loft(&mut out, Trim, &ramp);
    for dx in [-c * 0.45, 0.0, c * 0.45] {
        let strake = [(r - 0.50, -0.12, -0.04), (r - 0.88, -0.07, 0.01)]
            .map(|(z, y0, y1)| rect(dx - 0.012, dx + 0.012, y0, y1, z));
        loft(&mut out, Trim, &strake);
    }
    let frame = Frame {
        nose_z: f + 0.95,
        length: f + 0.95 - (r - 0.75),
        top_y: top,
        height: top - ay,
        half_width: wx + 0.02,
    };
    (smooth(&out), frame)
}

/// Vertex normals: area-weighted over the faces that meet at a corner within
/// [`SMOOTH_COS`] of each other, so soft curves shade smoothly and hard edges stay crisp.
fn smooth(raw: &[Raw]) -> Vec<Tri> {
    let face = |t: &[Vec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]);
    let key = |s: Surface, p: Vec3| (s, (p * 1e4).round().as_ivec3());
    let mut corners = HashMap::<_, Vec<Vec3>>::new();
    for &(s, ref t) in raw {
        for &p in t {
            corners.entry(key(s, p)).or_default().push(face(t));
        }
    }
    raw.iter()
        .map(|&(s, t)| {
            let n = face(&t).normalize_or_zero();
            let vn = t.map(|p| {
                let sum: Vec3 = corners[&key(s, p)]
                    .iter()
                    .filter(|m| m.normalize_or_zero().dot(n) > SMOOTH_COS)
                    .sum();
                if sum.length_squared() > 1e-18 {
                    sum.normalize()
                } else {
                    n
                }
            });
            (s, t, vn)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stance(half_track: f32, bulk: f32) -> Stance {
        Stance {
            half_track,
            front_z: 0.7,
            rear_z: -0.8,
            axle_y: -0.1,
            wheel_radius: 0.3,
            bulk,
            tyre_half_width: 0.13,
            max_steer: 32f32.to_radians(),
        }
    }

    /// Distance along a ray to a triangle (Moller-Trumbore).
    fn hit(o: Vec3, d: Vec3, p: &[Vec3; 3]) -> Option<f32> {
        let (e1, e2) = (p[1] - p[0], p[2] - p[0]);
        let q = d.cross(e2);
        let det = e1.dot(q);
        if det.abs() < 1e-9 {
            return None;
        }
        let s = o - p[0];
        let u = s.dot(q) / det;
        let v = d.dot(s.cross(e1)) / det;
        let t = e2.dot(s.cross(e1)) / det;
        (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 1e-5).then_some(t)
    }

    /// A point is inside when its ray leaves more surfaces than it enters
    /// (counts overlapping solids; the skew keeps the ray off shared edges).
    fn inside(tris: &[Tri], o: Vec3, d: Vec3) -> bool {
        let d = (d + Vec3::new(0.0131, 0.0173, 0.0097)).normalize();
        let net: i32 = tris
            .iter()
            .filter_map(|&(_, ref p, _)| {
                let n = (p[1] - p[0]).cross(p[2] - p[0]);
                hit(o, d, p).map(|_| if n.dot(d) > 0.0 { 1 } else { -1 })
            })
            .sum();
        net > 0
    }

    #[test]
    fn faces_wind_outward_and_clear_the_tires() {
        let (tris, frame) = build(stance(0.5, 1.0));
        assert!(tris.len() > 100);
        // Fairings sit above the tire tops.
        assert!(frame.top_y > -0.1 + 0.3);
        // Top faces of the wing point up.
        let up = tris
            .iter()
            .filter(|t| t.1.iter().all(|v| v.y > frame.top_y + 0.2))
            .map(|t| (t.1[1] - t.1[0]).cross(t.1[2] - t.1[0]).y)
            .fold(0.0, |a, b| a + b);
        assert!(up > 0.0);
    }

    /// The upper half of every tyre stays inside the pods, sideways and
    /// upward, with the front wheels at full steering lock either way.
    #[test]
    fn pods_hold_the_tires_at_full_lock() {
        for (h, bulk) in [(0.5, 1.0), (0.32, 0.82), (0.32, 1.05), (0.32, 1.28)] {
            let s = stance(h, bulk);
            let (tris, _) = build(s);
            let wheels = [
                (s.front_z, s.max_steer),
                (s.front_z, -s.max_steer),
                (s.front_z, 0.0),
                (s.rear_z, 0.0),
            ];
            for sx in [-1.0f32, 1.0] {
                for (z, lock) in wheels {
                    for v in [-s.tyre_half_width, 0.0, s.tyre_half_width] {
                        for i in 0..=16 {
                            let a = std::f32::consts::PI * i as f32 / 16.0;
                            let (u, dy) = (s.wheel_radius * a.cos(), s.wheel_radius * a.sin());
                            if dy < 0.02 {
                                continue;
                            }
                            let p = Vec3::new(
                                sx * (h + 0.005) + v * lock.cos() + u * lock.sin(),
                                s.axle_y + dy,
                                z - v * lock.sin() + u * lock.cos(),
                            );
                            for d in [Vec3::new(sx, 0.0, 0.0), Vec3::Y] {
                                assert!(
                                    inside(&tris, p, d),
                                    "h {h} bulk {bulk} lock {lock} {p:?} {d:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn normals_are_smooth_only_across_soft_edges() {
        let (tris, _) = build(stance(0.32, 1.0));
        let mut soft = 0;
        for &(_, ref p, vn) in tris.iter() {
            let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
            for v in vn {
                assert!((v.length() - 1.0).abs() < 1e-3);
                assert!(v.dot(n) > SMOOTH_COS - 1e-3, "{v:?} vs {n:?}");
                soft += (v.dot(n) < 0.9999) as usize;
            }
        }
        assert!(soft > 100, "{soft}");
    }
}
