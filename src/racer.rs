//! Procedural wheeled racer body: a low wedge fuselage, canopy, faired side
//! pods over the wheels (lower halves left visible), a rear wing on struts and
//! an engine block with glowing nozzles. Built in the physics body frame
//! (+Z forward, +Y up) as flat-shaded convex lofts. Visual only: colliders and
//! wheels are untouched.

use glam::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    /// Takes the team livery.
    Paint,
    Glass,
    Trim,
    Glow,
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

pub type Tri = (Surface, [Vec3; 3]);

/// Six-sided section centered on `x0`: narrower bottom and top, widest at the beltline.
fn hex(x0: f32, z: f32, hm: f32, y0: f32, y1: f32) -> Vec<Vec3> {
    let (hb, ht, ym) = (hm * 0.8, hm * 0.6, y0 + (y1 - y0) * 0.4);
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

fn rect(x0: f32, x1: f32, y0: f32, y1: f32, z: f32) -> Vec<Vec3> {
    [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
        .map(|(x, y)| Vec3::new(x, y, z))
        .to_vec()
}

fn disc(x0: f32, y0: f32, z: f32, r: f32) -> Vec<Vec3> {
    (0..6)
        .map(|i| {
            let a = i as f32 / 6.0 * std::f32::consts::TAU;
            Vec3::new(x0 + r * a.cos(), y0 + r * a.sin(), z)
        })
        .collect()
}

/// Skin consecutive convex rings and cap both ends, every face wound outward.
fn loft(out: &mut Vec<Tri>, s: Surface, rings: &[Vec<Vec3>]) {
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

pub fn build(s: Stance) -> (Vec<Tri>, Frame) {
    let (h, f, r, ay, wr) = (s.half_track, s.front_z, s.rear_z, s.axle_y, s.wheel_radius);
    let bulk = s.bulk.clamp(0.6, 1.6);
    let c = (h - 0.15).max(0.16);
    let pod = 0.2 * (0.85 + 0.15 * bulk);
    let top = ay + wr + 0.12 + 0.04 * bulk;
    let lift = 0.05 * (bulk - 1.0);
    let mut out = Vec::new();
    use Surface::*;
    // Fuselage: a long low wedge from a needle nose back to the engine bay.
    #[rustfmt::skip]
    let fuselage = [
        (f + 0.95, 0.06, -0.10, -0.03), (f + 0.45, c * 0.8, -0.12, 0.10),
        (f - 0.1, c, -0.12, 0.22 + lift), (r + 0.6, c, -0.12, 0.28 + lift),
        (r - 0.2, c * 0.95, -0.12, 0.27 + lift), (r - 0.45, c * 0.85, -0.08, 0.24 + lift),
    ];
    let rings: Vec<_> = fuselage
        .iter()
        .map(|&(z, w, y0, y1)| hex(0.0, z, w, y0, y1))
        .collect();
    loft(&mut out, Paint, &rings);
    // Canopy: a dark teardrop bubble set into the spine.
    let cy = 0.2 + lift;
    #[rustfmt::skip]
    let canopy = [(f + 0.05, 0.04, 0.02), (f - 0.4, c * 0.55, 0.2), (r + 0.45, c * 0.5, 0.17), (r + 0.1, 0.04, 0.06)];
    let rings: Vec<_> = canopy
        .iter()
        .map(|&(z, w, t)| hex(0.0, z, w, cy, cy + t))
        .collect();
    loft(&mut out, Glass, &rings);
    // Side pods fair over both wheels with a waist between them.
    for sx in [-1.0f32, 1.0] {
        #[rustfmt::skip]
        let pods = [
            (f + 0.6, 0.05, ay + 0.04, ay + 0.12), (f + 0.25, pod, ay, top - 0.04),
            (f - 0.15, pod * 1.05, ay, top), ((f + r) * 0.5, pod * 0.85, ay + 0.02, top - 0.08),
            (r + 0.25, pod * 1.1, ay, top + 0.03), (r - 0.3, pod * 1.1, ay, top + 0.02),
            (r - 0.6, pod * 0.6, ay + 0.08, top - 0.08),
        ];
        let rings: Vec<_> = pods
            .iter()
            .map(|&(z, w, y0, y1)| hex(sx * h, z, w, y0, y1))
            .collect();
        loft(&mut out, Paint, &rings);
        // Wing struts and end plates.
        let (x, wy) = (sx * c * 0.5, top + 0.26);
        let strut = [r - 0.3, r - 0.42].map(|z| rect(x - 0.025, x + 0.025, 0.15, wy, z));
        loft(&mut out, Trim, &strut);
        let x = sx * (h + 0.18);
        let plate = [r - 0.05, r - 0.65].map(|z| rect(x - 0.02, x + 0.02, wy - 0.14, wy + 0.16, z));
        loft(&mut out, Paint, &plate);
        // Glowing exhaust nozzles.
        let x = sx * c * 0.4;
        let nozzle = [r - 0.7, r - 0.82].map(|z| disc(x, 0.09, z, 0.08));
        loft(&mut out, Glow, &nozzle);
    }
    let (wx, wy) = (h + 0.18, top + 0.26);
    let wing = [
        rect(-wx, wx, wy, wy + 0.04, r - 0.1),
        rect(-wx, wx, wy + 0.06, wy + 0.1, r - 0.6),
    ];
    loft(&mut out, Paint, &wing);
    let splitter = [f + 0.55, f + 0.85].map(|z| rect(-wx, wx, ay - 0.03, ay + 0.01, z));
    loft(&mut out, Paint, &splitter);
    let engine = [r - 0.35, r - 0.75].map(|z| hex(0.0, z, c * 0.8, -0.06, 0.24 + lift));
    loft(&mut out, Trim, &engine);
    let frame = Frame {
        nose_z: f + 0.95,
        length: f + 0.95 - (r - 0.75),
        top_y: top,
        height: top - ay,
        half_width: wx,
    };
    (out, frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_wind_outward_and_clear_the_tires() {
        let stance = Stance {
            half_track: 0.5,
            front_z: 0.7,
            rear_z: -0.8,
            axle_y: -0.1,
            wheel_radius: 0.3,
            bulk: 1.0,
        };
        let (tris, frame) = build(stance);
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
}
