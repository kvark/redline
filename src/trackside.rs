//! Procedural trackside kit: crash barriers with amber chevrons on the outside
//! of corners, dusk light posts, overhead gantries with banners, and team
//! signage boards on the straights. All of it is box geometry merged into one
//! world-space GLB with a handful of flat materials (no textures, so blade#432
//! mips never bite), one draw per material. Visual only: no colliders.

use std::path::{Path, PathBuf};

use glam::Vec3;

use crate::{config, gate_pylons::Boxes, glb, livery, planet, race};

/// Barrier inner face distance past the ribbon edge (outside the gate pylons).
const BARRIER_GAP: f32 = 2.4;
const BARRIER_HEIGHT: f32 = 1.1;
/// A sample is a corner when its turn rate exceeds this share of the peak.
const CORNER_SHARE: f32 = 0.38;
/// Samples either side used to measure the turn rate.
const TURN_SPAN: usize = 3;
const POST_STRIDE: usize = 7;
const POST_GAP: f32 = 3.2;
const POST_HEIGHT: f32 = 5.6;
const SIGN_STRIDE: usize = 17;
const SIGN_GAP: f32 = 6.5;
/// Gantry deck height: well over the chase camera and the gate arches (7 m).
const GANTRY_HEIGHT: f32 = 9.5;
const GANTRY_GAP: f32 = 3.0;
const SINK: f32 = 0.5;

/// Material slots of the kit, one GLB mesh each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Paint {
    Frame,
    White,
    /// Edge/limit only: barrier chevrons and hazard bands.
    Amber,
    Lamp,
    Magenta,
    Team(usize),
}

const PAINTS: [Paint; 9] = [
    Paint::Frame,
    Paint::White,
    Paint::Amber,
    Paint::Lamp,
    Paint::Magenta,
    Paint::Team(0),
    Paint::Team(1),
    Paint::Team(2),
    Paint::Team(3),
];

/// Linear base colour and emissive of each paint.
pub fn look(paint: Paint) -> ([f32; 3], [f32; 3]) {
    match paint {
        Paint::Frame => ([0.05, 0.05, 0.06], [0.0; 3]),
        Paint::White => ([0.86, 0.85, 0.82], [0.12, 0.11, 0.1]),
        Paint::Amber => ([1.0, 0.42, 0.04], [1.4, 0.55, 0.04]),
        Paint::Lamp => ([1.0, 0.86, 0.66], [7.0, 5.4, 3.6]),
        Paint::Magenta => ([1.0, 0.1, 0.6], [5.0, 0.35, 3.0]),
        Paint::Team(i) => {
            let c = glb::srgb_to_linear(livery::TEAMS[i % livery::TEAMS.len()].colors[0]);
            ([c[0], c[1], c[2]], [c[0] * 0.35, c[1] * 0.35, c[2] * 0.35])
        }
    }
}

/// Kana strokes in a unit box (y down) spelling レッドライン.
#[rustfmt::skip]
const REDLINE_KANA: [&[&[(f32, f32)]]; 6] = [
    &[&[(0.28, 0.1), (0.28, 0.88), (0.86, 0.46)]],
    &[&[(0.2, 0.48), (0.3, 0.64)], &[(0.44, 0.42), (0.52, 0.58)], &[(0.82, 0.4), (0.52, 0.92)]],
    &[&[(0.3, 0.08), (0.3, 0.92)], &[(0.3, 0.4), (0.72, 0.58)], &[(0.7, 0.08), (0.78, 0.22)], &[(0.86, 0.04), (0.94, 0.18)]],
    &[&[(0.24, 0.12), (0.76, 0.12)], &[(0.14, 0.38), (0.86, 0.38), (0.74, 0.66), (0.38, 0.94)]],
    &[&[(0.82, 0.08), (0.14, 0.56)], &[(0.56, 0.34), (0.56, 0.94)]],
    &[&[(0.14, 0.18), (0.36, 0.34)], &[(0.14, 0.88), (0.88, 0.18)]],
];

#[derive(Default)]
pub struct Kit {
    parts: Vec<(Paint, Boxes)>,
}

/// A flat board: centre, right and up in its plane, and the facing normal.
#[derive(Clone, Copy)]
struct Board {
    center: Vec3,
    right: Vec3,
    up: Vec3,
    normal: Vec3,
    /// Height of the printable face above `center` along `normal`.
    face: f32,
}

impl Board {
    fn at(&self, x: f32, y: f32, lift: f32) -> Vec3 {
        self.center + self.right * x + self.up * y + self.normal * lift
    }
}

impl Kit {
    fn paint(&mut self, paint: Paint) -> &mut Boxes {
        let slot = PAINTS.iter().position(|p| *p == paint).unwrap_or(0);
        if self.parts.is_empty() {
            self.parts = PAINTS.iter().map(|&p| (p, Boxes::default())).collect();
        }
        &mut self.parts[slot].1
    }

    /// Box with half extents along an (x, y, z) frame.
    fn block(&mut self, paint: Paint, center: Vec3, axes: [Vec3; 3], half: Vec3) {
        self.paint(paint).push(center, axes, half);
    }

    /// Thin bar from `a` to `b` lying on `board`.
    fn stroke(&mut self, paint: Paint, board: &Board, a: Vec3, b: Vec3, width: f32) {
        let along = (b - a).normalize_or_zero();
        let across = board.normal.cross(along).normalize_or_zero();
        let len = (b - a).length() * 0.5 + width * 0.5;
        let half = Vec3::new(len, width * 0.5, 0.03);
        self.block(paint, (a + b) * 0.5, [along, across, board.normal], half);
    }

    /// Kana word on a board, glyphs `size` m tall, centred at (x, y).
    fn word(
        &mut self,
        paint: Paint,
        board: &Board,
        glyphs: &[&[&[(f32, f32)]]],
        x: f32,
        y: f32,
        size: f32,
    ) {
        let pitch = size * 1.05;
        let left = x - pitch * glyphs.len() as f32 * 0.5;
        for (i, glyph) in glyphs.iter().enumerate() {
            let gx = left + pitch * i as f32;
            for line in glyph.iter() {
                let point =
                    |p: &(f32, f32)| board.at(gx + p.0 * size, y + (0.5 - p.1) * size, board.face);
                for pair in line.windows(2) {
                    self.stroke(paint, board, point(&pair[0]), point(&pair[1]), size * 0.11);
                }
            }
        }
    }

    /// Geometric "sponsor" mark: a diamond over a bar.
    fn mark(&mut self, paint: Paint, board: &Board, x: f32, y: f32, size: f32) {
        let diag = (board.right + board.up).normalize_or_zero();
        let axes = [diag, board.normal.cross(diag), board.normal];
        let half = Vec3::new(size * 0.3, size * 0.3, 0.03);
        self.block(paint, board.at(x, y + size * 0.15, board.face), axes, half);
        let flat = [board.right, board.up, board.normal];
        self.block(
            paint,
            board.at(x, y - size * 0.42, board.face),
            flat,
            Vec3::new(size * 0.5, size * 0.07, 0.03),
        );
    }

    pub fn finish(self) -> Vec<glb::MeshData> {
        self.parts
            .into_iter()
            .map(|(paint, boxes)| {
                let (c, e) = look(paint);
                boxes.finish(&format!("trackside-{paint:?}"), [c[0], c[1], c[2], 1.0], e)
            })
            .filter(|mesh| !mesh.positions.is_empty())
            .collect()
    }
}

/// Signed turn rate per sample (rad/m, + turns toward +side).
pub fn turn_rates(track: &[planet::TrackSample]) -> Vec<f32> {
    let n = track.len();
    (0..n)
        .map(|i| {
            let (a, b) = (&track[(i + n - TURN_SPAN) % n], &track[(i + TURN_SPAN) % n]);
            let s = &track[i];
            let side = s.normal.cross(s.tangent).normalize_or_zero();
            let dist = (b.position - a.position).length().max(1e-3);
            b.tangent.reject_from(s.normal).dot(side) / dist
        })
        .collect()
}

/// Ground frame beside sample `i`: (foot, [across toward ribbon, up, tangent]).
fn beside(
    track: &[planet::TrackSample],
    i: usize,
    offset: f32,
    ground: &impl Fn(Vec3) -> f32,
) -> (Vec3, [Vec3; 3]) {
    let s = &track[i % track.len()];
    let side = s.normal.cross(s.tangent).normalize_or_zero();
    let up = (s.position + side * offset).normalize_or_zero();
    let tangent = s.tangent.reject_from(up).normalize_or_zero();
    let across = up.cross(tangent).normalize_or_zero() * -offset.signum();
    (up * ground(up), [across, up, tangent])
}

pub fn build(
    track: &[planet::TrackSample],
    track_width: f32,
    checkpoint_count: u32,
    ground: impl Fn(Vec3) -> f32,
) -> Kit {
    let mut kit = Kit::default();
    let n = track.len();
    let edge = track_width * 0.5;
    let turns = turn_rates(track);
    let peak = turns.iter().fold(0.0f32, |m, t| m.max(t.abs()));

    // Barriers: one panel per sample on the outside of every corner.
    for (i, &turn) in turns.iter().enumerate() {
        if peak <= 0.0 || turn.abs() < peak * CORNER_SHARE {
            continue;
        }
        let sign = -turn.signum();
        let offset = sign * (edge + BARRIER_GAP);
        let (a, _) = beside(track, i, offset, &ground);
        let (b, _) = beside(track, i + 1, offset, &ground);
        let up = ((a + b) * 0.5).normalize_or_zero();
        let tangent = (b - a).reject_from(up).normalize_or_zero();
        let across = up.cross(tangent).normalize_or_zero() * -sign;
        let axes = [across, up, tangent];
        let half_len = (b - a).length() * 0.5;
        let base = (a + b) * 0.5;
        let mid = (BARRIER_HEIGHT - SINK) * 0.5;
        kit.block(
            Paint::Frame,
            base + up * mid,
            axes,
            Vec3::new(0.18, (BARRIER_HEIGHT + SINK) * 0.5, half_len),
        );
        kit.block(
            Paint::White,
            base + up * (BARRIER_HEIGHT + 0.06),
            axes,
            Vec3::new(0.24, 0.07, half_len),
        );
        // Chevron pointing the way the road bends, on the ribbon-facing side.
        let face = base + across * 0.2 + up * (BARRIER_HEIGHT * 0.5);
        let bend = tangent;
        for k in [-1.0f32, 1.0] {
            let dir = (bend * 0.7 + up * (0.7 * k)).normalize_or_zero();
            let ortho = across.cross(dir).normalize_or_zero();
            kit.block(
                Paint::Amber,
                face - bend * 0.18 + up * (k * 0.18),
                [dir, ortho, across],
                Vec3::new(0.3, 0.07, 0.03),
            );
        }
    }

    // Light posts, alternating sides, arm out over the verge.
    for (k, i) in (0..n).step_by(POST_STRIDE).enumerate() {
        let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
        let (foot, axes) = beside(track, i, sign * (edge + POST_GAP), &ground);
        let [across, up, _] = axes;
        let mid = (POST_HEIGHT - SINK) * 0.5;
        kit.block(
            Paint::Frame,
            foot + up * mid,
            axes,
            Vec3::new(0.12, (POST_HEIGHT + SINK) * 0.5, 0.12),
        );
        let top = foot + up * POST_HEIGHT;
        kit.block(
            Paint::Frame,
            top + across * 0.8,
            axes,
            Vec3::new(0.9, 0.08, 0.1),
        );
        kit.block(
            Paint::Lamp,
            top + across * 1.45 - up * 0.1,
            axes,
            Vec3::new(0.32, 0.05, 0.16),
        );
        let band = if k % 4 == 1 {
            Paint::Magenta
        } else {
            Paint::White
        };
        kit.block(
            band,
            foot + up * (POST_HEIGHT * 0.55),
            axes,
            Vec3::new(0.14, 0.25, 0.14),
        );
    }

    // Signage boards on the straights, angled toward oncoming craft.
    for (k, i) in (SIGN_STRIDE / 2..n).step_by(SIGN_STRIDE).enumerate() {
        if peak > 0.0 && turns[i].abs() >= peak * CORNER_SHARE {
            continue;
        }
        let sign = if k % 2 == 0 { -1.0 } else { 1.0 };
        let (foot, [across, up, tangent]) = beside(track, i, sign * (edge + SIGN_GAP), &ground);
        let normal = (-tangent * 0.8 + across * 0.6).normalize_or_zero();
        let right = up.cross(normal).normalize_or_zero();
        let board = Board {
            center: foot + up * 3.4,
            right,
            up,
            normal,
            face: 0.08,
        };
        let team = Paint::Team(k % livery::TEAMS.len());
        let axes = [right, up, normal];
        kit.block(team, board.center, axes, Vec3::new(3.0, 1.2, 0.06));
        kit.block(
            Paint::Frame,
            board.at(0.0, 0.0, -0.1),
            axes,
            Vec3::new(3.15, 1.35, 0.05),
        );
        kit.block(
            Paint::Lamp,
            board.at(0.0, -1.32, 0.12),
            axes,
            Vec3::new(2.9, 0.04, 0.04),
        );
        for x in [-2.2f32, 2.2] {
            kit.block(
                Paint::Frame,
                foot + right * x + up * 1.0,
                axes,
                Vec3::new(0.1, 1.5, 0.1),
            );
        }
        let ink = if k % livery::TEAMS.len() == 2 {
            Paint::Frame
        } else {
            Paint::White
        };
        kit.mark(ink, &board, -2.1, 0.0, 1.6);
        let start = (k * 2) % (REDLINE_KANA.len() - 1);
        kit.word(ink, &board, &REDLINE_KANA[start..start + 2], 0.9, 0.0, 1.5);
    }

    // Gantries: start/finish, then two more over checkpoints.
    let gates = race::checkpoint_samples(n, checkpoint_count);
    let picks = [(0usize, 3), (gates.len() / 4, 6), (gates.len() * 5 / 8, 6)];
    for (slot, &(gate, shift)) in picks.iter().enumerate() {
        let i = (gates[gate % gates.len()] + shift) % n;
        gantry(&mut kit, track, i, edge + GANTRY_GAP, slot, &ground);
    }
    kit
}

fn gantry(
    kit: &mut Kit,
    track: &[planet::TrackSample],
    i: usize,
    half_span: f32,
    slot: usize,
    ground: &impl Fn(Vec3) -> f32,
) {
    let mut tops = Vec::new();
    for sign in [-1.0f32, 1.0] {
        let (foot, axes) = beside(track, i, sign * half_span, ground);
        let up = axes[1];
        let mid = (GANTRY_HEIGHT + 1.0 - SINK) * 0.5;
        kit.block(
            Paint::Frame,
            foot + up * mid,
            axes,
            Vec3::new(0.35, (GANTRY_HEIGHT + 1.0 + SINK) * 0.5, 0.35),
        );
        // Amber hazard collar at the base: the legs are the limit.
        kit.block(
            Paint::Amber,
            foot + up * 0.6,
            axes,
            Vec3::new(0.38, 0.12, 0.38),
        );
        tops.push(foot + up * GANTRY_HEIGHT);
    }
    let center = (tops[0] + tops[1]) * 0.5;
    let x = (tops[1] - tops[0]).normalize_or_zero();
    let up = center
        .normalize_or_zero()
        .reject_from(x)
        .normalize_or_zero();
    // Face oncoming traffic (-tangent).
    let tangent = track[i].tangent;
    let normal = (-tangent).reject_from(up).normalize_or_zero();
    let right = up.cross(normal).normalize_or_zero();
    let span = (tops[1] - tops[0]).length() * 0.5;
    let axes = [right, up, normal];
    kit.block(
        Paint::Frame,
        center + up * 0.9,
        axes,
        Vec3::new(span + 0.4, 0.25, 0.45),
    );
    let board = Board {
        center: center + up * 0.3,
        right,
        up,
        normal,
        face: 0.26,
    };
    kit.block(
        Paint::Frame,
        board.center,
        axes,
        Vec3::new(span - 0.2, 1.0, 0.2),
    );
    kit.block(
        Paint::Magenta,
        board.at(0.0, -1.04, 0.1),
        axes,
        Vec3::new(span - 0.4, 0.05, 0.06),
    );
    if slot == 0 {
        // Checker band over the word.
        let cells = 16;
        let cell = (span - 0.4) * 2.0 / cells as f32;
        for c in 0..cells {
            for r in 0..2 {
                let paint = if (c + r) % 2 == 0 {
                    Paint::White
                } else {
                    Paint::Frame
                };
                let x = -span + 0.4 + cell * (c as f32 + 0.5);
                let y = 0.72 - r as f32 * cell * 0.5;
                kit.block(
                    paint,
                    board.at(x, y, 0.22),
                    axes,
                    Vec3::new(cell * 0.5, cell * 0.25, 0.02),
                );
            }
        }
        kit.word(Paint::White, &board, &REDLINE_KANA, 0.0, -0.25, 1.0);
    } else {
        for (t, x) in [-0.62f32, 0.0, 0.62].into_iter().enumerate() {
            let team = Paint::Team((slot + t) % livery::TEAMS.len());
            kit.block(
                team,
                board.at(x * span, 0.0, 0.22),
                axes,
                Vec3::new(span * 0.28, 0.8, 0.02),
            );
        }
        kit.mark(Paint::White, &board, -0.62 * span, 0.0, 1.2);
        let start = slot % (REDLINE_KANA.len() - 2);
        kit.word(
            Paint::White,
            &board,
            &REDLINE_KANA[start..start + 3],
            0.62 * span,
            0.0,
            1.0,
        );
        kit.word(Paint::White, &board, &REDLINE_KANA[..1], 0.0, 0.0, 1.2);
    }
}

pub fn write_model(
    out_dir: &Path,
    track: &[planet::TrackSample],
    track_width: f32,
    planet_cfg: config::Planet,
    checkpoint_count: u32,
) -> Option<PathBuf> {
    let dirs: Vec<Vec3> = track.iter().map(|s| s.normal).collect();
    let ground = |up: Vec3| planet::surface_height(up, planet_cfg, &dirs);
    let meshes = build(track, track_width, checkpoint_count, ground).finish();
    if meshes.is_empty() {
        return None;
    }
    let path = out_dir.join("trackside.glb");
    glb::write_glb(&path, &meshes).ok()?;
    log::info!(
        "trackside kit: {} meshes, {} vertices",
        meshes.len(),
        meshes.iter().map(|m| m.positions.len()).sum::<usize>()
    );
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hue in degrees and saturation of a linear colour.
    fn hue_sat(c: [f32; 3]) -> (f32, f32) {
        let max = c[0].max(c[1]).max(c[2]);
        let min = c[0].min(c[1]).min(c[2]);
        if max <= 0.0 || max - min < 1e-4 {
            return (0.0, 0.0);
        }
        let d = max - min;
        let h = if max == c[0] {
            60.0 * ((c[1] - c[2]) / d).rem_euclid(6.0)
        } else if max == c[1] {
            60.0 * ((c[2] - c[0]) / d + 2.0)
        } else {
            60.0 * ((c[0] - c[1]) / d + 4.0)
        };
        (h, d / max)
    }

    #[test]
    fn palette_has_no_cyan() {
        for paint in PAINTS {
            let (base, glow) = look(paint);
            for c in [base, glow] {
                let (h, s) = hue_sat(c);
                assert!(
                    !(s > 0.3 && (160.0..=210.0).contains(&h)),
                    "{paint:?} reads cyan: {c:?} (hue {h:.0})"
                );
            }
        }
        // Sanity: the check really trips on boost cyan.
        let (h, s) = hue_sat([0.1, 0.8, 1.0]);
        assert!(s > 0.3 && (160.0..=210.0).contains(&h));
    }

    fn wavy_track() -> Vec<planet::TrackSample> {
        let r = 50.0;
        let n = 128;
        let pos = |i: usize| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            let lat = 0.25 * (2.0 * a).sin();
            Vec3::new(a.cos() * lat.cos(), lat.sin(), a.sin() * lat.cos()) * r
        };
        (0..n)
            .map(|i| planet::TrackSample {
                position: pos(i),
                tangent: (pos(i + 1) - pos(i)).normalize(),
                normal: pos(i).normalize(),
            })
            .collect()
    }

    #[test]
    fn kit_keeps_the_ribbon_clear() {
        let track = wavy_track();
        let meshes = build(&track, 8.0, 16, |_| 50.0).finish();
        assert!(meshes.len() >= 8, "every paint gets used");
        for mesh in &meshes {
            for p in &mesh.positions {
                let p = Vec3::from(*p);
                let query = planet::query_track(p, &track);
                let height = p.length() - 50.0;
                // Anything over the ribbon must clear the camera and the gate arches.
                assert!(
                    planet::off_track_distance(&query, 8.0) > 0.5 || height > 7.5,
                    "{} intrudes at {p:?} (h {height:.1})",
                    mesh.name
                );
            }
        }
    }

    #[test]
    fn barriers_line_the_outside_of_corners() {
        let track = wavy_track();
        let turns = turn_rates(&track);
        let peak = turns.iter().fold(0.0f32, |m, t| m.max(t.abs()));
        assert!(peak > 0.0);
        let meshes = build(&track, 8.0, 16, |_| 50.0).finish();
        let amber = meshes.iter().find(|m| m.name == "trackside-Amber").unwrap();
        let mut outside = 0;
        let mut inside = 0;
        for p in &amber.positions {
            let p = Vec3::from(*p);
            if p.length() - 50.0 > 1.5 {
                continue; // gantry collars sit on both sides
            }
            let query = planet::query_track(p, &track);
            if query.lateral.abs() > 8.0 * 0.5 + 2.5 {
                continue;
            }
            // Outside of a turn toward +side is the -side.
            if query.lateral * turns[query.index] < 0.0 {
                outside += 1;
            } else {
                inside += 1;
            }
        }
        assert!(
            outside > 0 && inside * 10 < outside,
            "outside {outside}, inside {inside}"
        );
    }
}
