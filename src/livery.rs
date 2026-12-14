//! Team liveries: one original team per racer id, with bold color blocks, a
//! big mark, a race number, a katakana/kanji word and an engine glow. Teams
//! are data ([`TEAMS`]) drawn by one layout ([`art`]) as convex shapes clipped
//! into the procedural racer's paint panels (plain materials only, so
//! WebGL2-safe and crisp at any distance). Visual only. Color grammar (#44):
//! amber is edge/limit and cyan is boost/go, so no team color sits in either
//! hue band.

use std::path::Path;

use glam::{Vec2, Vec3};

use crate::glb;
use crate::racer::{self, Surface};

type Rgb = [u8; 3];
type Points = &'static [(f32, f32)];

const PAPER: Rgb = [242, 240, 234];
const INK: Rgb = [16, 16, 20];

/// Art regions of a body: right flank, left flank, roof, tail.
const FLANKS: u8 = 0b0011;
const TOP: u8 = 0b0100;
/// Every tail carries a band of the second color under its number.
#[rustfmt::skip]
const TAIL_BAND: (u8, usize, Points) = (
    0b1000,
    1,
    &[(0.0, 0.66), (1.0, 0.66), (1.0, 1.0), (0.0, 1.0)],
);

pub struct Team {
    pub name: &'static str,
    pub number: u8,
    /// Main block, second block, word ink, accent.
    pub colors: [Rgb; 4],
    /// Engine nozzle glow.
    pub glow: Rgb,
    /// Katakana/kanji word: per glyph, strokes as polylines in a unit box (y down).
    word: &'static [&'static [Points]],
    /// Mark polygons in a unit box centered on 0 (y down).
    mark: &'static [Points],
    /// Mark color slot on the flanks and on the roof (see [`slot`]).
    mark_slots: [usize; 2],
    /// Color blocks: region mask, color slot, polygon in the region's unit box.
    blocks: &'static [(u8, usize, Points)],
}

/// One team per racer id (0 is the player, 1.. the AI in grid order), so a
/// craft wears the same colors in every race and in the championship table.
#[rustfmt::skip]
pub const TEAMS: [Team; 4] = [
    Team {
        name: "Yari Works", number: 7, glow: [255, 236, 228],
        colors: [[200, 16, 46], PAPER, INK, INK],
        // ヤリ
        word: &[
            &[&[(0.06, 0.44), (0.92, 0.28), (0.66, 0.62)], &[(0.30, 0.08), (0.54, 0.94)]],
            &[&[(0.24, 0.12), (0.24, 0.62)], &[(0.74, 0.08), (0.74, 0.58), (0.42, 0.94)]],
        ],
        // Spearhead on a shaft.
        mark: &[&[(0.0, -0.48), (0.42, 0.05), (-0.42, 0.05)], &[(-0.08, 0.04), (0.08, 0.04), (0.08, 0.46), (-0.08, 0.46)]],
        mark_slots: [1, 3],
        blocks: &[
            (FLANKS, 1, &[(0.42, 0.0), (1.0, 0.0), (1.0, 1.0), (0.66, 1.0)]),
            (TOP, 1, &[(0.38, 0.0), (0.62, 0.0), (0.62, 1.0), (0.38, 1.0)]),
        ],
    },
    Team {
        name: "Kaze Racing", number: 23, glow: [255, 40, 196],
        colors: [[98, 36, 204], [255, 66, 162], PAPER, PAPER],
        // カゼ
        word: &[
            &[&[(0.08, 0.34), (0.86, 0.34), (0.80, 0.90), (0.62, 0.80)], &[(0.46, 0.06), (0.42, 0.54), (0.12, 0.94)]],
            &[&[(0.04, 0.48), (0.80, 0.36), (0.56, 0.64)], &[(0.30, 0.12), (0.30, 0.86), (0.84, 0.86)],
              &[(0.74, 0.04), (0.80, 0.18)], &[(0.90, 0.02), (0.96, 0.16)]],
        ],
        // Three wind slashes.
        mark: &[
            &[(-0.62, 0.4), (-0.3, -0.4), (-0.14, -0.4), (-0.46, 0.4)],
            &[(-0.24, 0.4), (0.08, -0.4), (0.24, -0.4), (-0.08, 0.4)],
            &[(0.14, 0.4), (0.46, -0.4), (0.62, -0.4), (0.3, 0.4)],
        ],
        mark_slots: [3, 3],
        blocks: &[
            (FLANKS, 1, &[(0.0, 0.64), (1.0, 0.64), (1.0, 1.0), (0.0, 1.0)]),
            (FLANKS, 3, &[(0.0, 0.56), (1.0, 0.56), (1.0, 0.6), (0.0, 0.6)]),
            (TOP, 1, &[(0.31, 0.0), (0.39, 0.0), (0.39, 1.0), (0.31, 1.0)]),
            (TOP, 1, &[(0.61, 0.0), (0.69, 0.0), (0.69, 1.0), (0.61, 1.0)]),
        ],
    },
    Team {
        name: "Hoshi Motive", number: 58, glow: [255, 54, 40],
        colors: [[134, 206, 40], INK, INK, INK],
        // ホシ
        word: &[
            &[&[(0.08, 0.30), (0.92, 0.30)], &[(0.50, 0.04), (0.50, 0.94), (0.38, 0.84)],
              &[(0.28, 0.52), (0.10, 0.80)], &[(0.72, 0.52), (0.90, 0.80)]],
            &[&[(0.14, 0.12), (0.32, 0.24)], &[(0.08, 0.40), (0.26, 0.52)], &[(0.14, 0.90), (0.56, 0.70), (0.90, 0.16)]],
        ],
        // Four-point star.
        mark: &[&[(0.0, -0.48), (0.12, 0.0), (0.0, 0.48), (-0.12, 0.0)], &[(-0.48, 0.0), (0.0, -0.12), (0.48, 0.0), (0.0, 0.12)]],
        mark_slots: [1, 4],
        blocks: &[
            (FLANKS, 1, &[(0.84, 0.0), (0.9, 0.0), (0.96, 1.0), (0.9, 1.0)]),
            (FLANKS, 1, &[(0.93, 0.0), (1.0, 0.0), (1.0, 1.0), (0.99, 1.0)]),
            (TOP, 1, &[(0.38, 0.0), (0.62, 0.0), (0.62, 1.0), (0.38, 1.0)]),
        ],
    },
    Team {
        name: "Kazan Heavy", number: 91, glow: [236, 40, 255],
        colors: [[28, 60, 212], PAPER, PAPER, [214, 22, 52]],
        // 火山
        word: &[
            &[&[(0.24, 0.30), (0.14, 0.52)], &[(0.80, 0.24), (0.66, 0.50)],
              &[(0.50, 0.06), (0.50, 0.44), (0.10, 0.94)], &[(0.50, 0.44), (0.92, 0.94)]],
            &[&[(0.50, 0.06), (0.50, 0.86)], &[(0.12, 0.34), (0.12, 0.86), (0.88, 0.86)], &[(0.88, 0.34), (0.88, 0.86)]],
        ],
        // Twin peaks.
        mark: &[&[(-0.14, -0.40), (0.30, 0.38), (-0.58, 0.38)], &[(0.22, -0.18), (0.56, 0.38), (-0.12, 0.38)]],
        mark_slots: [1, 4],
        blocks: &[
            (FLANKS, 3, &[(0.24, 1.0), (1.0, 0.08), (1.0, 0.18), (0.3, 1.0)]),
            (FLANKS, 1, &[(0.3, 1.0), (1.0, 0.18), (1.0, 1.0)]),
            (TOP, 3, &[(0.46, 0.0), (0.54, 0.0), (0.54, 1.0), (0.46, 1.0)]),
        ],
    },
];

/// Seven-segment race digits: segment polylines and per-digit masks.
#[rustfmt::skip]
const SEGMENTS: [Points; 7] = [
    &[(0.12, 0.06), (0.88, 0.06)], &[(0.88, 0.06), (0.88, 0.5)], &[(0.88, 0.5), (0.88, 0.94)],
    &[(0.12, 0.94), (0.88, 0.94)], &[(0.12, 0.5), (0.12, 0.94)], &[(0.12, 0.06), (0.12, 0.5)],
    &[(0.12, 0.5), (0.88, 0.5)],
];
const DIGITS: [u8; 10] = [0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F];

/// Shell offset off the stock paint, so the two never z-fight.
const LIFT: f32 = 0.006;

/// A convex polygon of one color in a region's 2D art space (meters).
struct Shape {
    color: Rgb,
    poly: Vec<Vec2>,
}

/// Art under construction, bottom shape first. `flip` mirrors text runs for
/// the right flank, whose art space is seen from outside mirrored.
struct Canvas {
    out: Vec<Shape>,
    flip: bool,
}

impl Canvas {
    fn poly(&mut self, color: Rgb, points: &[(f32, f32)], at: impl Fn(Vec2) -> Vec2) {
        let poly = points.iter().map(|&(x, y)| at(Vec2::new(x, y))).collect();
        self.out.push(Shape { color, poly });
    }

    /// Glyph strokes (polylines in a unit box), `size` tall, centered on `c`.
    fn text<G: AsRef<[Points]>>(&mut self, color: Rgb, glyphs: &[G], c: Vec2, size: f32) {
        let (sign, run) = (if self.flip { -1.0 } else { 1.0 }, glyphs.len() as f32);
        for (i, glyph) in glyphs.iter().enumerate() {
            let x0 = i as f32 + 0.08 - run * 0.5;
            let at = |(x, y): (f32, f32)| c + Vec2::new(sign * (x0 + x * 0.84), y - 0.5) * size;
            for w in glyph.as_ref().iter().flat_map(|line| line.windows(2)) {
                let (a, b) = (at(w[0]), at(w[1]));
                let d = (b - a).normalize_or_zero() * 0.09 * size;
                let (a, b, s) = (a - d, b + d, d.perp());
                let poly = vec![a - s, b - s, b + s, a + s];
                self.out.push(Shape { color, poly });
            }
        }
    }

    /// Ink race number on a paper disc (or plate), `size` tall, centered on `c`.
    fn number(&mut self, n: u8, c: Vec2, size: f32, disc: bool) {
        let digits: Vec<Vec<Points>> = [n / 10, n % 10]
            .into_iter()
            .skip((n < 10) as usize)
            .map(|d| {
                (0..7)
                    .filter(|b| DIGITS[d as usize] & (1 << b) != 0)
                    .map(|b| SEGMENTS[b])
                    .collect()
            })
            .collect();
        let backing: Vec<(f32, f32)> = if disc {
            let ring = |i| Vec2::from_angle(i as f32 / 24.0 * std::f32::consts::TAU) * 0.82;
            (0..24).map(|i| ring(i).into()).collect()
        } else {
            let (hx, hy) = (digits.len() as f32 * 0.5 + 0.14, 0.64);
            vec![(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)]
        };
        self.poly(PAPER, &backing, |p| c + p * size);
        self.text(INK, &digits, c, size);
    }
}

/// The art of team `index` for region `region` (0/1 right/left flank, 2 roof,
/// 3 tail), `w` by `h` meters. Flanks run `x` back from the nose and `y` down
/// from the roof; the roof runs across then back; the tail across then down.
fn art(index: usize, region: usize, w: f32, h: f32) -> Vec<Shape> {
    let team = &TEAMS[index];
    let [c0, c1, c2, c3] = team.colors;
    let palette = [c0, c1, c2, c3, PAPER, INK];
    let at = |x: f32, y: f32| Vec2::new(x * w, y * h);
    let unit = |p: Vec2| at(p.x, p.y);
    let mut art = Canvas {
        out: Vec::new(),
        flip: region == 0,
    };
    art.poly(c0, &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)], unit);
    for &(mask, s, points) in team.blocks.iter().chain([&TAIL_BAND]) {
        if mask & (1 << region) != 0 {
            art.poly(palette[s], points, unit);
        }
    }
    let mark = |art: &mut Canvas, s: usize, c: Vec2, size: f32| {
        for m in team.mark {
            art.poly(palette[team.mark_slots[s]], m, |p| c + p * size);
        }
    };
    // Sized to read from the chase camera: mark on the front pod, number on
    // the waist, kana on the rear pod; on the roof, marks on both front pods
    // and a big number on the wing.
    match region {
        0 | 1 => {
            mark(&mut art, 0, at(0.28, 0.5), 0.32);
            art.number(team.number, at(0.53, 0.52), 0.26, false);
            let word = 0.22;
            art.text(c2, team.word, at(0.8, 0.45), word);
        }
        2 => {
            for side in [-1.0, 1.0] {
                mark(
                    &mut art,
                    1,
                    Vec2::new(w * 0.5 + side * (w * 0.5 - 0.18), 0.28 * h),
                    0.26,
                );
            }
            art.number(team.number, at(0.5, 0.88), 0.28, false);
            art.number(team.number, at(0.5, 0.16), 0.13, false);
        }
        _ => {}
    }
    art.out
}

/// Clip convex `poly` to the half-plane left of `a -> b` (or right, if `!keep_left`).
fn clip(poly: &[Vec2], a: Vec2, b: Vec2, keep_left: bool) -> Vec<Vec2> {
    let side = |p: Vec2| {
        let s = (b - a).perp_dot(p - a);
        if keep_left { s } else { -s }
    };
    let mut out = Vec::new();
    for (i, &p) in poly.iter().enumerate() {
        let q = poly[(i + 1) % poly.len()];
        let (sp, sq) = (side(p), side(q));
        if sp >= 0.0 {
            out.push(p);
        }
        if (sp >= 0.0) != (sq >= 0.0) {
            out.push(p + (q - p) * (sp / (sp - sq)));
        }
    }
    out
}

fn area(poly: &[Vec2]) -> f32 {
    (1..poly.len().saturating_sub(1))
        .map(|i| (poly[i] - poly[0]).perp_dot(poly[i + 1] - poly[0]))
        .sum::<f32>()
        * 0.5
}

/// Paint `shapes` (bottom to top) over the convex fragment `frag`, returning
/// the visible convex pieces with their colors.
fn paint(frag: Vec<Vec2>, shapes: &[Shape]) -> Vec<(Rgb, Vec<Vec2>)> {
    let mut pieces = vec![(PAPER, frag)];
    for shape in shapes.iter() {
        // Counter-clockwise shapes keep the left side of each edge.
        let ccw = area(&shape.poly) > 0.0;
        let mut next = Vec::with_capacity(pieces.len());
        for (color, piece) in pieces {
            let mut inside = piece;
            for (i, &a) in shape.poly.iter().enumerate() {
                let b = shape.poly[(i + 1) % shape.poly.len()];
                let outside = clip(&inside, a, b, !ccw);
                if area(&outside).abs() > 1e-7 {
                    next.push((color, outside));
                }
                inside = clip(&inside, a, b, ccw);
                if inside.len() < 3 {
                    break;
                }
            }
            if inside.len() >= 3 && area(&inside).abs() > 1e-7 {
                next.push((shape.color, inside));
            }
        }
        pieces = next;
    }
    pieces
}

fn face_normal(p: [Vec3; 3]) -> Vec3 {
    (p[1] - p[0]).cross(p[2] - p[0])
}

/// The smoothed normal at `q` in the plane of triangle `p` with corner normals `vn`.
fn shade(p: [Vec3; 3], vn: [Vec3; 3], q: Vec3) -> Vec3 {
    let (e1, e2, d) = (p[1] - p[0], p[2] - p[0], q - p[0]);
    let (a, b, c) = (e1.dot(e1), e1.dot(e2), e2.dot(e2));
    let det = a * c - b * b;
    if det.abs() < 1e-12 {
        return vn[0];
    }
    let w1 = (c * d.dot(e1) - b * d.dot(e2)) / det;
    let w2 = (a * d.dot(e2) - b * d.dot(e1)) / det;
    let n = vn[0] * (1.0 - w1 - w2) + vn[1] * w1 + vn[2] * w2;
    if n.length_squared() > 1e-12 {
        n.normalize()
    } else {
        vn[0]
    }
}

/// Team `index`'s racer: procedural body (see [`racer`]) with its livery
/// painted onto the paint panels as clipped color pieces. Plain materials
/// only: Blade cooks base-color textures with generated mips that come out
/// 75% zero (kvark/blade#432), and its raster samples them with implicit LOD,
/// so a texture livery goes black at chase-cam distance.
pub fn racer_meshes(index: usize, stance: racer::Stance) -> Vec<glb::MeshData> {
    let team = &TEAMS[index];
    let (tris, fr) = racer::build(stance);
    let forward = Vec3::Z;
    let right = forward.cross(Vec3::Y);
    let width = fr.half_width * 2.0;
    let regions = [0, 1, 2, 3].map(|r| {
        let (w, h) = match r {
            0 | 1 => (fr.length, fr.height),
            2 => (width, fr.length),
            _ => (width, fr.height),
        };
        art(index, r, w, h)
    });
    let mut meshes = std::collections::BTreeMap::<(u8, Rgb), glb::MeshData>::new();
    for &(surface, p3, vn) in tris.iter() {
        let n = face_normal(p3).normalize_or_zero();
        let (kind, pieces) = match surface {
            Surface::Paint => {
                let side = n.dot(right);
                let region = if n.y > 0.55 {
                    2
                } else if side.abs() >= n.dot(forward).abs() {
                    (side <= 0.0) as usize
                } else {
                    3
                };
                let to_2d = |p: Vec3| {
                    let a = fr.nose_z - p.z;
                    let across = p.dot(right) + fr.half_width;
                    let down = fr.top_y - p.y;
                    match region {
                        0 | 1 => Vec2::new(a, down),
                        2 => Vec2::new(across, a),
                        _ => Vec2::new(across, down),
                    }
                };
                let p2 = p3.map(to_2d);
                let det = (p2[1] - p2[0]).perp_dot(p2[2] - p2[0]);
                if n.y < -0.55 || det.abs() < 1e-7 {
                    (0, vec![(team.colors[0], p3.to_vec())])
                } else {
                    let lift = |q: Vec2| {
                        let w1 = (q - p2[0]).perp_dot(p2[2] - p2[0]) / det;
                        let w2 = (p2[1] - p2[0]).perp_dot(q - p2[0]) / det;
                        p3[0] * (1.0 - w1 - w2) + p3[1] * w1 + p3[2] * w2 + n * LIFT
                    };
                    let pieces = paint(p2.to_vec(), &regions[region]);
                    let pieces = pieces.into_iter().map(|(color, piece)| {
                        // Keep the outward winding if the projection mirrored it.
                        let mut piece: Vec<Vec3> = piece.into_iter().map(lift).collect();
                        if face_normal([piece[0], piece[1], piece[2]]).dot(n) < 0.0 {
                            piece.reverse();
                        }
                        (color, piece)
                    });
                    (0, pieces.collect())
                }
            }
            Surface::Glass => (1, vec![([14, 16, 24], p3.to_vec())]),
            Surface::Trim => (2, vec![([44, 44, 50], p3.to_vec())]),
            Surface::Glow => (3, vec![(team.glow, p3.to_vec())]),
            Surface::Halo => (4, vec![(team.glow, p3.to_vec())]),
            Surface::Vent => (5, vec![([10, 10, 13], p3.to_vec())]),
        };
        for (color, piece) in pieces {
            let mesh = meshes.entry((kind, color)).or_insert_with(|| {
                let lin = glb::srgb_to_linear(color);
                glb::MeshData {
                    name: format!("{}-{kind}-{color:02x?}", team.name),
                    base_color: if matches!(kind, 3 | 4) {
                        [0.02, 0.02, 0.02, 1.0]
                    } else {
                        lin
                    },
                    metallic: [0.1, 0.6, 0.5, 0.0, 0.0, 0.3][kind as usize],
                    roughness: [0.38, 0.12, 0.55, 0.9, 0.9, 0.7][kind as usize],
                    emissive: {
                        let k = [0.0, 0.0, 0.0, 6.0, 0.9, 0.0][kind as usize];
                        [lin[0] * k, lin[1] * k, lin[2] * k]
                    },
                    ..Default::default()
                }
            });
            let base = mesh.positions.len() as u32;
            for q in piece.iter() {
                mesh.positions.push((*q).into());
                mesh.normals.push(shade(p3, vn, *q).into());
                mesh.tex_coords.push([0.0; 2]);
            }
            for k in 1..piece.len() as u32 - 1 {
                mesh.indices
                    .extend_from_slice(&[base, base + k, base + k + 1]);
            }
        }
    }
    meshes
        .into_values()
        .filter(|m| !m.indices.is_empty())
        .collect()
}

/// Model path (relative to `assets`) of racer `racer`'s body for `stance`,
/// (re)written when its bytes change.
pub fn model(
    assets: &Path,
    stance: racer::Stance,
    racer: usize,
    read_file: &dyn Fn(&Path) -> Option<Vec<u8>>,
) -> Option<String> {
    let index = racer % TEAMS.len();
    let meshes = racer_meshes(index, stance);
    // Everything that shapes the body is in the name, so a kit change never reuses a stale file.
    let key = [
        stance.half_track,
        stance.bulk,
        stance.front_z,
        stance.rear_z,
        stance.axle_y,
        stance.wheel_radius,
        stance.tyre_half_width,
        stance.max_steer,
    ]
    .map(|v| ((v * 1000.0).round() as i32).to_string())
    .join("_");
    let rel = format!("generated/racer-{index}-{key}.glb");
    // Unchanged files keep their mtime, so Blade's asset cache stays warm.
    let path = assets.join(&rel);
    let bytes = glb::encode_glb(&meshes).ok()?;
    if read_file(&path).as_ref() != Some(&bytes) {
        glb::write_glb(&path, &meshes).ok()?;
    }
    Some(rel)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hue_sat(c: Rgb) -> (f32, f32) {
        let [r, g, b] = c.map(|v| v as f32 / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let d = max - min;
        if d < 1e-4 {
            return (0.0, 0.0);
        }
        let h = if max == r {
            60.0 * ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / d + 2.0)
        } else {
            60.0 * ((r - g) / d + 4.0)
        };
        (h, d / max)
    }

    #[test]
    fn teams_avoid_amber_and_cyan() {
        for team in TEAMS.iter() {
            for c in team.colors.iter().copied().chain([PAPER, INK, team.glow]) {
                let (h, s) = hue_sat(c);
                let reserved = (25.0..62.0).contains(&h) || (165.0..205.0).contains(&h);
                assert!(s < 0.3 || !reserved, "{} uses {c:?} (hue {h})", team.name);
            }
        }
        // Every shape the art draws uses a team color or paper/ink.
        for index in 0..TEAMS.len() {
            let shapes = [0, 1, 2, 3].map(|r| art(index, r, 2.6, 1.0));
            for shape in shapes.iter().flatten() {
                let (h, s) = hue_sat(shape.color);
                assert!(s < 0.3 || !((25.0..62.0).contains(&h) || (165.0..205.0).contains(&h)));
            }
        }
    }

    #[test]
    fn teams_are_distinct() {
        for (i, a) in TEAMS.iter().enumerate() {
            for b in TEAMS.iter().skip(i + 1) {
                assert_ne!(a.colors[0], b.colors[0]);
                assert_ne!(a.number, b.number);
            }
        }
    }

    #[test]
    fn racers_paint_with_every_team_color() {
        for (index, team) in TEAMS.iter().enumerate() {
            let stance = racer::Stance {
                half_track: [0.5, 0.32][index % 2],
                front_z: 0.7,
                rear_z: -0.8,
                axle_y: -0.1,
                wheel_radius: 0.3,
                bulk: 0.8 + index as f32 * 0.15,
                tyre_half_width: 0.13,
                max_steer: 0.56,
            };
            let meshes = racer_meshes(index, stance);
            let colors: Vec<[f32; 4]> = meshes.iter().map(|m| m.base_color).collect();
            for c in team.colors.iter().chain([&PAPER]) {
                assert!(
                    colors.contains(&glb::srgb_to_linear(*c)),
                    "{} lacks {c:?}",
                    team.name
                );
            }
            assert!(meshes.iter().any(|m| m.emissive != [0.0; 3]));
            // Nozzles glow brighter than their halo, both in the team glow color.
            let glow = glb::srgb_to_linear(team.glow);
            let glows: Vec<_> = meshes.iter().filter(|m| m.emissive != [0.0; 3]).collect();
            assert_eq!(glows.len(), 2);
            for m in glows.iter() {
                let k = m.emissive[0] / glow[0];
                assert!((k - 6.0).abs() < 1e-3 || (k - 0.9).abs() < 1e-3, "{k}");
                assert!((m.emissive[1] / glow[1] - k).abs() < 1e-3);
            }
            for mesh in meshes.iter() {
                assert_eq!(mesh.indices.len() % 3, 0);
                assert!(mesh.positions.iter().flatten().all(|v| v.is_finite()));
            }
        }
    }

    #[test]
    fn model_name_follows_every_stance_field() {
        let base = racer::Stance {
            half_track: 0.32,
            front_z: 0.7,
            rear_z: -0.8,
            axle_y: -0.1,
            wheel_radius: 0.3,
            bulk: 1.0,
            tyre_half_width: 0.13,
            max_steer: 0.56,
        };
        let dir = std::env::temp_dir().join("redline-livery-key-test");
        let name = |s: racer::Stance| model(&dir, s, 0, &|_| None).unwrap();
        let first = name(base);
        let tweaks: [fn(&mut racer::Stance); 8] = [
            |s| s.half_track += 0.05,
            |s| s.bulk += 0.1,
            |s| s.front_z += 0.1,
            |s| s.rear_z -= 0.1,
            |s| s.axle_y += 0.05,
            |s| s.wheel_radius += 0.02,
            |s| s.tyre_half_width += 0.02,
            |s| s.max_steer += 0.05,
        ];
        for tweak in tweaks {
            let mut s = base;
            tweak(&mut s);
            assert_ne!(name(s), first);
        }
        assert_eq!(name(base), first);
    }

    #[test]
    fn paint_covers_the_fragment_exactly() {
        let frag = vec![Vec2::ZERO, Vec2::new(2.0, 0.0), Vec2::new(0.0, 2.0)];
        let shapes = art(0, 1, 2.6, 1.0);
        let total: f32 = paint(frag, &shapes)
            .iter()
            .map(|&(_, ref p)| area(p).abs())
            .sum();
        assert!((total - 2.0).abs() < 1e-3, "{total}");
    }
}
