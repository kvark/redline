//! Procedural trackside kit: chevron barriers, light posts, gantries, sponsor
//! boards, a grandstand and canyon walls, merged into one collider-less GLB of
//! flat materials (no textures, so blade#432 mips never bite).

use std::path::{Path, PathBuf};

use glam::Vec3;

use crate::{config, gate_pylons::Boxes, glb, livery, planet, race};

/// Barrier inner face distance past the ribbon edge (outside the gate pylons).
const BARRIER_GAP: f32 = 2.4;
const BARRIER_HEIGHT: f32 = 1.3;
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
/// Grandstand front face past the ribbon edge, tier size, and its reach
/// (samples either side of the start line).
const STAND_GAP: f32 = 7.0;
const STAND_TIERS: usize = 6;
const TIER_DEPTH: f32 = 1.4;
const TIER_RISE: f32 = 1.1;
const STAND_SPAN: usize = 8;
const STAND_SIDE: f32 = 1.0;
/// Seat pitch along a grandstand tier.
const SEAT_PITCH: f32 = 0.55;
/// Canyon wall face past the ribbon edge, and samples per wall section.
pub const WALL_GAP: f32 = 7.0;
const WALL_SPAN: usize = 24;
/// Samples per wall slab: long faces keep the vertex count down.
const WALL_STEP: usize = 2;

/// Face masks for a box in a segment frame (across, up, along). The underside
/// of anything standing on the ground is never seen.
const HIDE_BELOW: u8 = 1 << 3;
/// Side away from the ribbon: only hidden where another mass abuts it.
const HIDE_REAR: u8 = 1 << 1;
/// Along-track end caps, hidden where neighbouring slabs butt together.
const HIDE_ENDS: u8 = 1 << 4 | 1 << 5;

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
    Concrete,
    Rock,
    Ochre,
    /// Muted dusk crowd tones, index picks one of `CROWD`.
    Crowd(usize),
}

#[rustfmt::skip]
const PAINTS: [Paint; 14] = [
    Paint::Frame, Paint::White, Paint::Amber, Paint::Lamp, Paint::Magenta,
    Paint::Team(0), Paint::Team(1), Paint::Team(2), Paint::Team(3),
    Paint::Concrete, Paint::Rock, Paint::Ochre,
    Paint::Crowd(0), Paint::Crowd(1),
];

/// sRGB spectator tones: muted dusk browns, lighter than the concrete tiers.
const CROWD: [[u8; 3]; 2] = [[112, 86, 92], [188, 156, 132]];

/// Linear base colour and emissive of each paint.
pub fn look(paint: Paint) -> ([f32; 3], [f32; 3]) {
    match paint {
        Paint::Frame => ([0.05, 0.05, 0.06], [0.0; 3]),
        Paint::White => ([0.86, 0.85, 0.82], [0.12, 0.11, 0.1]),
        Paint::Amber => ([1.0, 0.42, 0.04], [1.4, 0.55, 0.04]),
        Paint::Lamp => ([1.0, 0.86, 0.66], [7.0, 5.4, 3.6]),
        Paint::Magenta => ([1.0, 0.1, 0.6], [5.0, 0.35, 3.0]),
        Paint::Concrete => ([0.3, 0.29, 0.27], [0.0; 3]),
        Paint::Rock => ([0.12, 0.03, 0.016], [0.0; 3]),
        Paint::Ochre => ([0.42, 0.13, 0.04], [0.0; 3]),
        Paint::Crowd(i) => {
            let c = glb::srgb_to_linear(CROWD[i % CROWD.len()]);
            ([c[0], c[1], c[2]], [0.0; 3])
        }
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

    /// Like block, without the faces in the skip mask.
    fn block_skipping(
        &mut self,
        paint: Paint,
        center: Vec3,
        axes: [Vec3; 3],
        half: Vec3,
        skip: u8,
    ) {
        self.paint(paint).push_skipping(center, axes, half, skip);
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
    #[rustfmt::skip]
    fn word(&mut self, paint: Paint, board: &Board, glyphs: &[&[&[(f32, f32)]]], x: f32, y: f32, size: f32) {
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
        let bar = board.at(x, y - size * 0.42, board.face);
        self.block(paint, bar, flat, Vec3::new(size * 0.5, size * 0.07, 0.03));
    }

    /// Flat patch on a board's face, half size (hx, hy).
    fn patch(&mut self, paint: Paint, board: &Board, x: f32, y: f32, hx: f32, hy: f32) {
        let axes = [board.right, board.up, board.normal];
        self.block(
            paint,
            board.at(x, y, board.face),
            axes,
            Vec3::new(hx, hy, 0.03),
        );
    }

    /// Octagonal ring logo of radius `r` centred at (x, y).
    fn ring(&mut self, paint: Paint, board: &Board, x: f32, y: f32, r: f32) {
        let at = |k: usize| {
            let a = k as f32 * std::f32::consts::TAU / 8.0;
            board.at(x + r * a.cos(), y + r * a.sin(), board.face)
        };
        for k in 0..8 {
            self.stroke(paint, board, at(k), at(k + 1), r * 0.28);
        }
    }

    /// Quad on a segment's track-facing plane at across `x`, `y0..y1` up,
    /// spanning the full segment length.
    fn face(&mut self, paint: Paint, seg: &Seg, x: f32, y0: f32, y1: f32) {
        let [across, up, along] = seg.axes;
        self.paint(paint).quad(
            seg.at(x, (y0 + y1) * 0.5, 0.0),
            along,
            up,
            across,
            seg.half_len * 1.02,
            (y1 - y0) * 0.5,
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
#[rustfmt::skip]
fn beside(track: &[planet::TrackSample], i: usize, offset: f32, ground: &impl Fn(Vec3) -> f32) -> (Vec3, [Vec3; 3]) {
    let s = &track[i % track.len()];
    let side = s.normal.cross(s.tangent).normalize_or_zero();
    let up = (s.position + side * offset).normalize_or_zero();
    let tangent = s.tangent.reject_from(up).normalize_or_zero();
    let across = up.cross(tangent).normalize_or_zero() * -offset.signum();
    (up * ground(up), [across, up, tangent])
}

/// Ground frame of the span from sample `i` to `i + 1`, `offset` m from the
/// centreline: axes are [toward the ribbon, up, along].
struct Seg {
    base: Vec3,
    axes: [Vec3; 3],
    half_len: f32,
}

impl Seg {
    fn new(t: &[planet::TrackSample], i: usize, offset: f32, g: &impl Fn(Vec3) -> f32) -> Self {
        Self::span(t, i, 1, offset, g)
    }

    /// Span from sample `i` over `step` samples, `offset` m from the centreline.
    #[rustfmt::skip]
    fn span(track: &[planet::TrackSample], i: usize, step: usize, offset: f32, ground: &impl Fn(Vec3) -> f32) -> Self {
        let (a, _) = beside(track, i, offset, ground);
        let (b, _) = beside(track, i + step, offset, ground);
        let up = ((a + b) * 0.5).normalize_or_zero();
        let tangent = (b - a).reject_from(up).normalize_or_zero();
        let across = up.cross(tangent).normalize_or_zero() * -offset.signum();
        let half_len = (b - a).length() * 0.5;
        Self {
            base: (a + b) * 0.5,
            axes: [across, up, tangent],
            half_len,
        }
    }

    fn at(&self, x: f32, y: f32, z: f32) -> Vec3 {
        self.base + self.axes[0] * x + self.axes[1] * y + self.axes[2] * z
    }

    /// Full-length slab `x ± hx` across and `y0..y1` up.
    fn slab(&self, kit: &mut Kit, paint: Paint, x: f32, hx: f32, y0: f32, y1: f32) {
        let half = Vec3::new(hx, (y1 - y0) * 0.5, self.half_len * 1.02);
        kit.block(paint, self.at(x, (y0 + y1) * 0.5, 0.0), self.axes, half);
    }

    /// Slab standing on the ground facing the ribbon, with the underside
    /// dropped (plus any extra faces in the skip mask).
    fn mass(
        &self,
        kit: &mut Kit,
        paint: Paint,
        (x, hx): (f32, f32),
        (y0, y1): (f32, f32),
        skip: u8,
    ) {
        let half = Vec3::new(hx, (y1 - y0) * 0.5, self.half_len * 1.02);
        let at = self.at(x, (y0 + y1) * 0.5, 0.0);
        kit.block_skipping(paint, at, self.axes, half, HIDE_BELOW | skip);
    }
}

/// Cheap deterministic hash in [0, 1).
fn hash(k: usize) -> f32 {
    let mut x = (k as u32).wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65536.0
}

/// Whether sample `i` is within `span` samples of `c` around the loop.
fn near(i: usize, c: usize, span: usize, n: usize) -> bool {
    let d = (i + n - c) % n;
    d.min(n - d) <= span
}

#[rustfmt::skip]
pub fn build(track: &[planet::TrackSample], track_width: f32, checkpoint_count: u32, ground: impl Fn(Vec3) -> f32) -> Kit {
    let mut kit = Kit::default();
    let n = track.len();
    let edge = track_width * 0.5;
    let turns = turn_rates(track);
    let peak = turns.iter().fold(0.0f32, |m, t| m.max(t.abs()));
    let gates = race::checkpoint_samples(n, checkpoint_count);
    let start = gates[0];

    // Barriers: one panel per sample on the outside of every corner.
    for (i, &turn) in turns.iter().enumerate() {
        if peak <= 0.0 || turn.abs() < peak * CORNER_SHARE {
            continue;
        }
        let seg = Seg::new(track, i, -turn.signum() * (edge + BARRIER_GAP), &ground);
        barrier(&mut kit, &seg);
    }

    // Light posts, alternating sides, arm out over the verge.
    for (k, i) in (0..n).step_by(POST_STRIDE).enumerate() {
        let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
        let (foot, axes) = beside(track, i, sign * (edge + POST_GAP), &ground);
        let [across, up, _] = axes;
        let mid = (POST_HEIGHT - SINK) * 0.5;
        let pole = Vec3::new(0.12, (POST_HEIGHT + SINK) * 0.5, 0.12);
        kit.block(Paint::Frame, foot + up * mid, axes, pole);
        let top = foot + up * POST_HEIGHT;
        kit.block(Paint::Frame, top + across * 0.8, axes, Vec3::new(0.9, 0.08, 0.1));
        let lamp = top + across * 1.45 - up * 0.1;
        kit.block(Paint::Lamp, lamp, axes, Vec3::new(0.32, 0.05, 0.16));
        let band = if k % 4 == 1 { Paint::Magenta } else { Paint::White };
        let at = foot + up * (POST_HEIGHT * 0.55);
        kit.block(band, at, axes, Vec3::new(0.14, 0.25, 0.14));
        if k.is_multiple_of(3) {
            let pennant = foot + up * (POST_HEIGHT - 0.72) + across * 0.46;
            kit.block(Paint::Team(k % livery::TEAMS.len()), pennant, axes, Vec3::new(0.28, 0.46, 0.03));
        }
    }

    // Signage boards on the straights, angled toward oncoming craft.
    for (k, i) in (SIGN_STRIDE / 2..n).step_by(SIGN_STRIDE).enumerate() {
        if peak > 0.0 && turns[i].abs() >= peak * CORNER_SHARE {
            continue;
        }
        let sign = if k % 2 == 0 { -1.0 } else { 1.0 };
        if sign == STAND_SIDE && near(i, start, STAND_SPAN + 3, n) {
            continue;
        }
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
        let back = board.at(0.0, 0.0, -0.1);
        kit.block(Paint::Frame, back, axes, Vec3::new(3.15, 1.35, 0.05));
        let under = board.at(0.0, -1.32, 0.12);
        kit.block(Paint::Lamp, under, axes, Vec3::new(2.9, 0.04, 0.04));
        for x in [-2.2f32, 2.2] {
            let leg = foot + right * x + up * 1.0;
            kit.block(Paint::Frame, leg, axes, Vec3::new(0.1, 1.5, 0.1));
        }
        sponsor(&mut kit, &board, k);
    }

    // Gantries: start/finish, then two more over checkpoints.
    let picks = [(0usize, 3), (gates.len() / 4, 6), (gates.len() * 5 / 8, 6)];
    for (slot, &(gate, shift)) in picks.iter().enumerate() {
        let i = (gates[gate % gates.len()] + shift) % n;
        gantry(&mut kit, track, i, edge + GANTRY_GAP, slot, &ground);
    }

    grandstand(&mut kit, track, start, edge, &ground);
    pit_lane(&mut kit, track, start, edge, &ground);
    for (idx, &(share, side)) in [(4usize, 1.0f32), (9, -1.0), (14, 1.0)].iter().enumerate() {
        let i = gates[gates.len() * share / 16];
        habitat(&mut kit, track, i, side * (edge + 8.4), idx, &ground);
    }
    for (idx, &(share, side)) in [
        (2usize, -1.0f32),
        (4, -1.0),
        (7, 1.0),
        (9, 1.0),
        (12, -1.0),
        (14, -1.0),
    ]
    .iter()
    .enumerate()
    {
        let i = gates[gates.len() * share / 16];
        antenna_mast(&mut kit, track, i, side * (edge + 6.4), idx, &ground);
    }
    for share in [2, 5, 7] {
        let center = gates[gates.len() * share / 8];
        canyon(&mut kit, track, center, edge, &ground);
    }
    kit
}

/// Barrier profile (x toward the ribbon): concrete footing, dark wall with a
/// white kerb step, white top rail, and bold amber chevrons on the face.
fn barrier(kit: &mut Kit, seg: &Seg) {
    let h = BARRIER_HEIGHT;
    seg.slab(kit, Paint::Concrete, 0.0, 0.42, -SINK, 0.22);
    seg.slab(kit, Paint::Frame, -0.08, 0.18, 0.0, h);
    seg.slab(kit, Paint::White, 0.2, 0.12, 0.22, 0.42);
    seg.slab(kit, Paint::White, -0.04, 0.28, h, h + 0.14);
    let [across, up, bend] = seg.axes;
    let count = if seg.half_len > 0.7 { 2 } else { 1 };
    let (mid, reach) = ((0.5 + h - 0.1) * 0.5, (h - 0.6) * 0.5);
    for c in 0..count {
        let z = seg.half_len * ((2 * c + 1) as f32 / count as f32 - 1.0);
        // Chevron pointing the way the road bends.
        let tip = seg.at(0.12, mid, z + 0.25);
        for k in [-1.0f32, 1.0] {
            let v = -bend * 0.45 + up * (reach * k);
            let dir = v.normalize_or_zero();
            let ortho = across.cross(dir).normalize_or_zero();
            let half = Vec3::new(v.length() * 0.5 + 0.06, 0.08, 0.03);
            kit.block(Paint::Amber, tip + v * 0.5, [dir, ortho, across], half);
        }
    }
}

/// Sponsor graphics on a 6 x 2.4 m board: a dark logo panel with a ring and
/// diamond, kana, a barcode row, go-faster slashes and pinstripes.
fn sponsor(kit: &mut Kit, board: &Board, k: usize) {
    let teams = livery::TEAMS.len();
    let ink = if k % teams == 2 {
        Paint::Frame
    } else {
        Paint::White
    };
    kit.patch(Paint::Frame, board, -2.1, 0.0, 0.85, 1.15);
    let panel = Board {
        face: board.face + 0.04,
        ..*board
    };
    kit.ring(Paint::Team((k + 1) % teams), &panel, -2.1, 0.15, 0.6);
    let diag = (board.right + board.up).normalize_or_zero();
    let axes = [diag, board.normal.cross(diag), board.normal];
    let at = panel.at(-2.1, 0.15, panel.face);
    kit.block(Paint::White, at, axes, Vec3::new(0.24, 0.24, 0.03));
    kit.patch(Paint::White, &panel, -2.1, -0.82, 0.6, 0.08);
    kit.patch(ink, board, 0.85, 0.98, 2.05, 0.06);
    kit.patch(Paint::Magenta, board, 0.85, -1.02, 2.05, 0.05);
    let start = (k * 2) % (REDLINE_KANA.len() - 1);
    kit.word(ink, board, &REDLINE_KANA[start..start + 2], 0.2, 0.25, 1.1);
    const BARS: [f32; 7] = [0.05, 0.12, 0.05, 0.08, 0.14, 0.05, 0.1];
    for b in 0..BARS.len() {
        let x = -0.9 + b as f32 * 0.32;
        kit.patch(ink, board, x, -0.68, BARS[(b + k) % BARS.len()], 0.16);
    }
    let slant = (board.right * 0.5 + board.up).normalize_or_zero();
    let axes = [slant, board.normal.cross(slant), board.normal];
    for (s, paint) in [ink, Paint::Magenta, ink].into_iter().enumerate() {
        let at = board.at(1.75 + s as f32 * 0.33, 0.0, board.face);
        kit.block(paint, at, axes, Vec3::new(0.9, 0.08, 0.03));
    }
}

/// Tiered grandstand beside the grid: six tall concrete tiers with muted
/// dusk-toned spectators scattered along each, a back wall, and a canopy
/// with a dark fascia.
#[rustfmt::skip]
fn grandstand(kit: &mut Kit, track: &[planet::TrackSample], start: usize, edge: f32, ground: &impl Fn(Vec3) -> f32) {
    let n = track.len();
    let depth = STAND_TIERS as f32 * TIER_DEPTH;
    let roof = STAND_TIERS as f32 * TIER_RISE + 3.6;
    for j in 0..=STAND_SPAN * 2 {
        let i = (start + n - STAND_SPAN + j) % n;
        let seg = Seg::new(track, i, STAND_SIDE * (edge + STAND_GAP), ground);
        // End caps only where the stand really ends: the rest abut.
        let ends = if j == 0 || j == STAND_SPAN * 2 { 0 } else { HIDE_ENDS };
        for t in 0..STAND_TIERS {
            let x = -(t as f32 + 0.5) * TIER_DEPTH;
            let top = (t + 1) as f32 * TIER_RISE;
            seg.mass(kit, Paint::Concrete, (x, TIER_DEPTH * 0.5), (-SINK, top), HIDE_REAR | ends);
            // Spectators: small figures with varied tones, gaps and heads.
            let len = seg.half_len * 2.0;
            let seats = (len / SEAT_PITCH).round().max(1.0) as usize;
            let pitch = len / seats as f32;
            for s in 0..seats {
                let key = (i * 977 + t * 131 + s * 17 + 5) % 1_000_003;
                // Empty seats and the odd aisle break the rows up.
                if hash(key) < 0.38 || s % 7 == 3 {
                    continue;
                }
                let z = -seg.half_len + (s as f32 + 0.5) * pitch;
                // Dark jackets and mauve coats under pale heads read as people.
                let coat = if hash(key + 2) < 0.5 { Paint::Crowd(0) } else { Paint::Frame };
                let tall = 0.7 + 0.2 * hash(key + 3);
                let wide = 0.16 + 0.04 * hash(key + 4);
                // Stand near the front lip of the tier, jittered back.
                let fx = -(t as f32) * TIER_DEPTH - 0.3 - 0.35 * hash(key + 5);
                let skip = HIDE_BELOW;
                let torso = seg.at(fx, top + (tall - 0.2) * 0.5, z);
                let half = Vec3::new(0.12, (tall - 0.2) * 0.5, wide * 0.8);
                kit.block_skipping(coat, torso, seg.axes, half, skip);
                // Broad shoulders, then a lighter head.
                let shoulders = seg.at(fx, top + tall - 0.1, z);
                let half = Vec3::new(0.14, 0.1, wide * 1.2);
                kit.block_skipping(coat, shoulders, seg.axes, half, skip);
                let head = seg.at(fx, top + tall + 0.12, z);
                kit.block_skipping(Paint::Crowd(1), head, seg.axes, Vec3::splat(0.11), skip);
            }
        }
        seg.mass(kit, Paint::Concrete, (-depth - 0.1, 0.1), (-SINK, roof), ends);
        seg.slab(kit, Paint::Frame, (1.8 - depth) * 0.5, (1.8 + depth) * 0.5, roof, roof + 0.3);
        // Canopy fascia: dark dusk brown instead of hot magenta.
        seg.slab(kit, Paint::Frame, 1.8, 0.06, roof - 0.7, roof + 0.3);
        seg.slab(kit, Paint::Lamp, 1.2, 0.2, roof - 0.08, roof);
        if j % 4 == 0 {
            let at = seg.at(1.3, (roof - SINK) * 0.5, -seg.half_len);
            kit.block(Paint::Frame, at, seg.axes, Vec3::new(0.18, (roof + SINK) * 0.5, 0.18));
        }
    }
}

/// Red Canyon strata walls on both sides of a stretch: three tall rock and
/// ochre bands stepping back as they rise, dark shadow strata and a lighter
/// rim on the top edge, tapered at the ends, with a
/// flat-topped mesa standing behind the middle.
#[rustfmt::skip]
fn canyon(kit: &mut Kit, track: &[planet::TrackSample], center: usize, edge: f32, ground: &impl Fn(Vec3) -> f32) {
    let n = track.len();
    for j in (0..WALL_SPAN).step_by(WALL_STEP) {
        let i = (center + n - WALL_SPAN / 2 + j) % n;
        let end = j.min(WALL_SPAN - WALL_STEP - j);
        let ramp = ((end + WALL_STEP) as f32 / 8.0).min(1.0);
        for side in [-1.0f32, 1.0] {
            let off = side * (edge + WALL_GAP);
            let seg = Seg::span(track, i, WALL_STEP, off, ground);
            let mut y = -SINK - 2.0;
            for layer in 0..3 {
                let r = hash(i / WALL_STEP * 13 + layer * 5 + (side > 0.0) as usize);
                let sunk = if layer == 0 { SINK + 2.0 } else { 0.0 };
                let rise = (2.6 + 1.6 * r) * ramp + sunk;
                let back = layer as f32 * 1.4;
                let paint = if layer % 2 == 0 { Paint::Rock } else { Paint::Ochre };
                seg.mass(kit, paint, (-back - 3.0, 3.0), (y, y + rise), 0);
                // Dark shadow strata: thin quads on the visible face only.
                for b in 1..3 {
                    let by = y + rise * b as f32 / 3.0 + (r - 0.5) * 0.6;
                    if by > 0.3 {
                        kit.face(Paint::Frame, &seg, -back + 0.06, by - 0.26, by + 0.26);
                    }
                }
                y += rise;
            }
            // Lighter rim along the top edge, catching the dusk light.
            kit.face(Paint::White, &seg, -2.8 + 0.06, y - 0.9, y + 0.05);
        }
    }
    // Mesa: a wide butte behind the right-hand wall, mid-section.
    let i = (center + n - 2 * WALL_STEP) % n;
    let seg = Seg::span(track, i, 2 * WALL_STEP, -(edge + WALL_GAP + 9.0), ground);
    seg.mass(kit, Paint::Rock, (-8.0, 8.0), (-SINK - 2.0, 16.0), 0);
    seg.mass(kit, Paint::Ochre, (-8.0, 8.3), (16.0, 18.0), 0);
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
        let leg = Vec3::new(0.35, (GANTRY_HEIGHT + 1.0 + SINK) * 0.5, 0.35);
        kit.block(Paint::Frame, foot + up * mid, axes, leg);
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
    let strip = board.at(0.0, -1.04, 0.1);
    kit.block(
        Paint::Magenta,
        strip,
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
                let at = board.at(x, y, 0.22);
                kit.block(paint, at, axes, Vec3::new(cell * 0.5, cell * 0.25, 0.02));
            }
        }
        kit.word(Paint::White, &board, &REDLINE_KANA, 0.0, -0.25, 1.0);
    } else {
        for (t, x) in [-0.62f32, 0.0, 0.62].into_iter().enumerate() {
            let team = Paint::Team((slot + t) % livery::TEAMS.len());
            let at = board.at(x * span, 0.0, 0.22);
            kit.block(team, at, axes, Vec3::new(span * 0.28, 0.8, 0.02));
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

#[rustfmt::skip]
/// Compact 4-bay pit/service structure opposite the start/finish grandstand.
fn pit_lane(
    kit: &mut Kit,
    track: &[planet::TrackSample],
    start: usize,
    edge: f32,
    ground: &impl Fn(Vec3) -> f32,
) {
    let n = track.len();
    let span = 6usize;
    let first = (start + n - span) % n;
    for step in 0..span * 2 {
        let i = (first + step) % n;
        let seg = Seg::span(track, i, 1, -STAND_SIDE * (edge + 6.8), ground);
        let bay = (step * livery::TEAMS.len()) / (span * 2);
        let ends = if step == 0 || step + 1 == span * 2 { 0 } else { HIDE_ENDS };
        // Low concrete service apron + dark recessed back wall.
        seg.mass(kit, Paint::Concrete, (-1.4, 2.2), (-SINK, 0.25), HIDE_BELOW | ends);
        seg.mass(kit, Paint::Frame, (-3.2, 0.25), (0.25, 3.2), HIDE_BELOW | ends);
        // Slim overhanging service roof + team-colored fascia + warm work lamp strip.
        seg.mass(kit, Paint::Frame, (-1.5, 2.0), (3.2, 3.55), ends);
        seg.slab(kit, Paint::Team(bay), 0.52, 0.08, 2.95, 3.45);
        seg.slab(kit, Paint::Lamp, 0.35, 0.06, 2.82, 2.94);
        // Partition pillars between the four team bays.
        if step.is_multiple_of(3) {
            let [across, up, along] = seg.axes;
            let p = seg.at(-0.2, 1.7, -seg.half_len * 0.9);
            kit.block(Paint::Frame, p, [across, up, along], Vec3::new(0.16, 1.5, 0.16));
        }
        // Compact roof equipment pods on alternating bays.
        if step % 4 == 1 {
            let [across, up, along] = seg.axes;
            let pod = seg.at(-1.8, 3.9, 0.0);
            kit.block(Paint::White, pod, [across, up, along], Vec3::new(0.7, 0.35, 0.85));
        }
    }
}

/// Compact faceted Mars habitat dome with lit viewport strip, airlock & solar wing.
fn habitat(
    kit: &mut Kit,
    track: &[planet::TrackSample],
    i: usize,
    offset: f32,
    idx: usize,
    ground: &impl Fn(Vec3) -> f32,
) {
    let (foot, [across, up, tangent]) = beside(track, i, offset, ground);
    let axes = [across, up, tangent];
    // Concrete foundation pad.
    kit.block(
        Paint::Concrete,
        foot + up * 0.1,
        axes,
        Vec3::new(3.2, 0.45, 3.2),
    );
    // Tiered octagonal-feel geodesic shell (low fill, crisp silhouette).
    kit.block(
        Paint::White,
        foot + up * 1.15,
        axes,
        Vec3::new(2.55, 0.72, 2.55),
    );
    let diag = [
        (across + tangent).normalize_or_zero(),
        up,
        (tangent - across).normalize_or_zero(),
    ];
    kit.block(
        Paint::White,
        foot + up * 1.15,
        diag,
        Vec3::new(2.5, 0.7, 2.5),
    );
    kit.block(
        Paint::White,
        foot + up * 2.15,
        axes,
        Vec3::new(1.85, 0.48, 1.85),
    );
    kit.block(
        Paint::Frame,
        foot + up * 2.72,
        axes,
        Vec3::new(1.05, 0.18, 1.05),
    );
    // Dark structural rib bands & warm glowing viewport slit facing the track.
    kit.block(
        Paint::Frame,
        foot + up * 1.82,
        axes,
        Vec3::new(2.62, 0.09, 2.62),
    );
    kit.block(
        Paint::Lamp,
        foot + up * 1.38 + across * 2.52,
        axes,
        Vec3::new(0.08, 0.18, 1.35),
    );
    // Side airlock module + team-colored trim stripe.
    kit.block(
        Paint::Frame,
        foot + up * 0.95 + tangent * 2.95,
        axes,
        Vec3::new(0.95, 0.65, 0.65),
    );
    kit.block(
        Paint::Team(idx % livery::TEAMS.len()),
        foot + up * 1.65 + tangent * 2.95,
        axes,
        Vec3::new(0.98, 0.09, 0.68),
    );
    // Slim tilted solar wing on the far side.
    let tilt_up = (up * 0.85 + across * 0.52).normalize_or_zero();
    let tilt_ac = tangent.cross(tilt_up).normalize_or_zero();
    let s_axes = [tilt_ac, tilt_up, tangent];
    kit.block(
        Paint::Frame,
        foot + up * 1.5 - tangent * 3.8,
        axes,
        Vec3::new(0.12, 1.4, 0.12),
    );
    kit.block(
        Paint::Frame,
        foot + up * 2.5 - tangent * 3.8,
        s_axes,
        Vec3::new(1.3, 0.05, 1.9),
    );
    kit.block(
        Paint::White,
        foot + up * 2.56 - tangent * 3.8,
        s_axes,
        Vec3::new(1.22, 0.02, 0.08),
    );
}

/// Tall, ultra-thin telemetry/comms antenna mast with cross-arms, dish & beacon.
fn antenna_mast(
    kit: &mut Kit,
    track: &[planet::TrackSample],
    i: usize,
    offset: f32,
    idx: usize,
    ground: &impl Fn(Vec3) -> f32,
) {
    let (foot, [across, up, tangent]) = beside(track, i, offset, ground);
    let axes = [across, up, tangent];
    let h = 11.5 + (idx % 3) as f32 * 2.2;
    // Footing + ultra-thin tapered mast (negligible fill cost).
    kit.block(
        Paint::Concrete,
        foot + up * 0.25,
        axes,
        Vec3::new(0.75, 0.55, 0.75),
    );
    kit.block(
        Paint::Frame,
        foot + up * (h * 0.35),
        axes,
        Vec3::new(0.14, h * 0.35, 0.14),
    );
    kit.block(
        Paint::Frame,
        foot + up * (h * 0.82),
        axes,
        Vec3::new(0.08, h * 0.22, 0.08),
    );
    // Twin cross-arms & telemetry array bars.
    for frac in [0.58f32, 0.78] {
        let arm = foot + up * (h * frac);
        kit.block(Paint::Frame, arm, axes, Vec3::new(1.25, 0.05, 0.05));
        kit.block(
            Paint::White,
            arm + across * 1.1,
            axes,
            Vec3::new(0.06, 0.38, 0.06),
        );
        kit.block(
            Paint::White,
            arm - across * 1.1,
            axes,
            Vec3::new(0.06, 0.38, 0.06),
        );
    }
    // Small tilted comms dish midway up.
    let dish_n = (across * 0.75 + up * 0.66).normalize_or_zero();
    let dish_u = tangent.cross(dish_n).normalize_or_zero();
    kit.block(
        Paint::White,
        foot + up * (h * 0.66) + across * 0.35,
        [dish_u, tangent, dish_n],
        Vec3::new(0.65, 0.65, 0.05),
    );
    // Bright beacon tip (magenta or white, never amber/cyan).
    let tip = if idx.is_multiple_of(2) {
        Paint::Magenta
    } else {
        Paint::Lamp
    };
    kit.block(
        tip,
        foot + up * (h + 0.18),
        axes,
        Vec3::new(0.14, 0.22, 0.14),
    );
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
    let written = glb::write_glb_if_changed(&path, &meshes).ok()?;
    log::info!(
        "trackside kit: {} meshes, {} vertices (written: {written})",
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
        assert_eq!(meshes.len(), PAINTS.len(), "every paint gets used");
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
                let off = planet::off_track_distance(&query, 8.0);
                // Canyon walls and grandstand tiers stay well back from the ribbon.
                let rock = mesh.name == "trackside-Rock" || mesh.name == "trackside-Ochre";
                assert!(!rock || off > WALL_GAP - 1.5, "{} at {off:.1} m", mesh.name);
                let stand = mesh.name == "trackside-Concrete" && height > 2.0;
                assert!(!stand || off > STAND_GAP - 1.5, "stand at {off:.1} m");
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
