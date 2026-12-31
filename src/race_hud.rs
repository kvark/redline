//! Graphic race HUD and sun glare, painted with egui over the frame.
//! Render-only: nothing here feeds back into the simulation.

use std::f32::consts::PI;

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

pub const CYAN: Color32 = Color32::from_rgb(80, 226, 255);
pub const AMBER: Color32 = Color32::from_rgb(255, 176, 64);
const WHITE: Color32 = Color32::from_rgb(240, 236, 230);
const DIM: Color32 = Color32::from_rgb(214, 206, 200);
const TRACK: Color32 = Color32::from_rgba_premultiplied(10, 8, 14, 160);
/// Speed (m/s) at the end of the arc.
const SPEED_MAX: f32 = 40.0;

/// Everything the HUD shows for one frame.
pub struct HudView {
    /// Seconds since this race started, for the opening menu hint.
    pub hint_time: f32,
    pub speed: f32,
    pub boost: f32,
    pub place: usize,
    pub field: usize,
    pub lap: u32,
    pub laps: u32,
    pub lap_time: f32,
    pub best_lap: Option<f32>,
    pub delta: Option<f32>,
    pub off_track: f32,
}

fn text(p: &Painter, at: Pos2, anchor: Align2, s: &str, size: f32, color: Color32) {
    let shadow = pos2(at.x + size * 0.05, at.y + size * 0.06);
    p.text(
        shadow,
        anchor,
        s,
        FontId::proportional(size),
        Color32::from_black_alpha(180),
    );
    p.text(at, anchor, s, FontId::proportional(size), color);
}

fn arc(p: &Painter, c: Pos2, r: f32, a0: f32, a1: f32, stroke: Stroke) {
    let n = ((a1 - a0).abs() * 18.0).ceil().max(2.0) as usize;
    let pts = (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    p.add(Shape::line(pts, stroke));
}

fn panel(p: &Painter, rect: Rect) {
    p.rect_filled(rect, 6.0, Color32::from_black_alpha(175));
    p.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0_f32, Color32::from_white_alpha(40)),
        egui::StrokeKind::Inside,
    );
}

pub fn time_text(seconds: f32) -> String {
    let m = (seconds / 60.0).floor() as u32;
    format!("{m}:{:05.2}", seconds - m as f32 * 60.0)
}

/// Draw the graphic HUD on the left, clear of the right-side control panel.
pub fn draw_hud(p: &Painter, rect: Rect, v: &HudView) {
    let s = (rect.height() / 720.0).clamp(0.6, 2.0);
    let w = 236.0 * s;
    let left = rect.left() + 14.0 * s;
    let right = left + w;

    // Lap and position block.
    let top = rect.top() + 12.0 * s;
    let block = Rect::from_min_max(pos2(left, top), pos2(right, top + 62.0 * s));
    panel(p, block);
    let mid = left + w * 0.5;
    text(
        p,
        pos2(left + 14.0 * s, top + 8.0 * s),
        Align2::LEFT_TOP,
        "POS",
        11.0 * s,
        DIM,
    );
    text(
        p,
        pos2(left + 14.0 * s, top + 20.0 * s),
        Align2::LEFT_TOP,
        &format!("{}", v.place),
        34.0 * s,
        WHITE,
    );
    text(
        p,
        pos2(left + 40.0 * s, top + 36.0 * s),
        Align2::LEFT_TOP,
        &format!("/ {}", v.field),
        15.0 * s,
        DIM,
    );
    p.line_segment(
        [
            pos2(mid + 6.0 * s, top + 10.0 * s),
            pos2(mid + 6.0 * s, top + 52.0 * s),
        ],
        Stroke::new(1.0_f32, Color32::from_white_alpha(40)),
    );
    text(
        p,
        pos2(mid + 20.0 * s, top + 8.0 * s),
        Align2::LEFT_TOP,
        "LAP",
        11.0 * s,
        DIM,
    );
    text(
        p,
        pos2(mid + 20.0 * s, top + 20.0 * s),
        Align2::LEFT_TOP,
        &format!("{}", v.lap.min(v.laps)),
        34.0 * s,
        WHITE,
    );
    text(
        p,
        pos2(mid + 46.0 * s, top + 36.0 * s),
        Align2::LEFT_TOP,
        &format!("/ {}", v.laps),
        15.0 * s,
        DIM,
    );
    for i in 0..v.laps.min(8) {
        let x = right - 14.0 * s - i as f32 * 11.0 * s;
        let c = if i < v.lap {
            WHITE
        } else {
            Color32::from_white_alpha(50)
        };
        p.circle_filled(pos2(x, top + 12.0 * s), 3.2 * s, c);
    }

    // Lap time and delta to best.
    let t0 = block.bottom() + 6.0 * s;
    let times = Rect::from_min_max(pos2(left, t0), pos2(right, t0 + 50.0 * s));
    panel(p, times);
    text(
        p,
        pos2(left + 14.0 * s, t0 + 7.0 * s),
        Align2::LEFT_TOP,
        "LAP TIME",
        11.0 * s,
        DIM,
    );
    text(
        p,
        pos2(left + 14.0 * s, t0 + 20.0 * s),
        Align2::LEFT_TOP,
        &time_text(v.lap_time),
        24.0 * s,
        WHITE,
    );
    let best = v.best_lap.map_or("--:--.--".to_string(), time_text);
    text(
        p,
        pos2(right - 14.0 * s, t0 + 7.0 * s),
        Align2::RIGHT_TOP,
        &format!("BEST {best}"),
        11.0 * s,
        DIM,
    );
    let (delta, color) = match v.delta {
        Some(d) if d < 0.0 => (format!("-{:.2}", -d), WHITE),
        Some(d) => (format!("+{d:.2}"), Color32::from_rgb(255, 120, 120)),
        None => ("--.--".to_string(), DIM),
    };
    text(
        p,
        pos2(right - 14.0 * s, t0 + 20.0 * s),
        Align2::RIGHT_TOP,
        &delta,
        24.0 * s,
        color,
    );

    // Speed arc with big speed number, bottom left, and a thin boost meter.
    let a0 = PI * 0.75;
    let a1 = PI * 2.25;
    let r = 74.0 * s;
    let c = pos2(left + r + 8.0 * s, rect.bottom() - 36.0 * s - r);
    let share = (v.speed / SPEED_MAX).clamp(0.0, 1.0);
    arc(p, c, r, a0, a1, Stroke::new(9.0 * s, TRACK));
    for i in 0..=8 {
        let a = a0 + (a1 - a0) * i as f32 / 8.0;
        let d = vec2(a.cos(), a.sin());
        p.line_segment(
            [c + d * (r - 8.0 * s), c + d * (r - 2.0 * s)],
            Stroke::new(1.5 * s, Color32::from_white_alpha(90)),
        );
    }
    if share > 0.001 {
        arc(
            p,
            c,
            r,
            a0,
            a0 + (a1 - a0) * share,
            Stroke::new(7.0 * s, WHITE),
        );
    }
    let tip = a0 + (a1 - a0) * share;
    let d = vec2(tip.cos(), tip.sin());
    p.line_segment(
        [c + d * (r - 12.0 * s), c + d * (r + 6.0 * s)],
        Stroke::new(2.5 * s, WHITE),
    );
    text(
        p,
        c + vec2(0.0, -6.0 * s),
        Align2::CENTER_CENTER,
        &format!("{:.0}", v.speed),
        52.0 * s,
        WHITE,
    );
    text(
        p,
        c + vec2(0.0, 26.0 * s),
        Align2::CENTER_CENTER,
        "M/S",
        12.0 * s,
        DIM,
    );

    let bw = r * 1.6;
    let by = c.y + r * 0.78;
    let bar = Rect::from_min_max(pos2(c.x - bw * 0.5, by), pos2(c.x + bw * 0.5, by + 5.0 * s));
    p.rect_filled(bar, 2.0 * s, TRACK);
    let boost = v.boost.clamp(0.0, 1.0);
    if boost > 0.01 {
        let fill = Rect::from_min_max(
            bar.min,
            pos2(bar.left() + bar.width() * boost, bar.bottom()),
        );
        p.rect_filled(fill, 2.0 * s, CYAN);
    }
    text(
        p,
        pos2(bar.center().x, by - 3.0 * s),
        Align2::CENTER_BOTTOM,
        "BOOST",
        10.0 * s,
        if boost > 0.01 { CYAN } else { DIM },
    );

    // Faint menu hint for the first few seconds of each race.
    let hint = ((7.0 - v.hint_time) / 2.0).clamp(0.0, 1.0);
    if hint > 0.0 {
        text(
            p,
            pos2(rect.center().x, rect.bottom() - 18.0 * s),
            Align2::CENTER_BOTTOM,
            "Tab · menu",
            15.0 * s,
            Color32::from_rgba_unmultiplied(214, 206, 200, (150.0 * hint) as u8),
        );
    }

    // Edge warning: amber, only while off the ribbon.
    if v.off_track > 0.0 {
        let y = by + 16.0 * s;
        text(
            p,
            pos2(c.x, y),
            Align2::CENTER_TOP,
            &format!("OFF TRACK {:.1} m", v.off_track),
            15.0 * s,
            AMBER,
        );
    }
}

/// Soft round glow that fades to transparent, with no hard disc edge.
fn warm_glow(mesh: &mut egui::Mesh, c: Pos2, radius: f32, tint: [u8; 3], alpha: f32) {
    const SEGMENTS: u32 = 24;
    let rings = [
        (0.0, 1.0),
        (0.18, 0.55),
        (0.4, 0.24),
        (0.7, 0.07),
        (1.0, 0.0),
    ];
    let base = mesh.vertices.len() as u32;
    let n = rings.len() as u32;
    for k in 0..SEGMENTS {
        let a = k as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
        let dir = vec2(a.cos(), a.sin());
        for &(r, weight) in &rings {
            let color = Color32::from_rgba_unmultiplied(
                tint[0],
                tint[1],
                tint[2],
                (alpha * weight).round() as u8,
            );
            mesh.colored_vertex(c + dir * (radius * r), color);
        }
    }
    for k in 0..SEGMENTS {
        let c0 = base + k * n;
        let c1 = base + ((k + 1) % SEGMENTS) * n;
        for i in 0..n - 1 {
            mesh.add_triangle(c0 + i, c0 + i + 1, c1 + i + 1);
            mesh.add_triangle(c0 + i, c1 + i + 1, c1 + i);
        }
    }
}

/// Subtle glare and lens flare when the camera faces the sun.
/// `sun_view` is the sun direction in view space (camera looks down -Z).
/// The chase camera usually keeps the high sun above the frame, so the glare
/// is driven by how directly the camera faces the sun and is clamped to the
/// screen edge rather than requiring the disc to be on screen.
pub fn draw_sun(p: &Painter, rect: Rect, sun_view: glam::Vec3, cam_up_dot_sun: f32, fov_y: f32) {
    let dir = sun_view.normalize_or_zero();
    if dir.z >= -0.08 {
        return;
    }
    let horizon = ((cam_up_dot_sun + 0.12) / 0.2).clamp(0.0, 1.0);
    if horizon <= 0.0 {
        return;
    }
    let facing = ((-dir.z - 0.05) / 0.55).clamp(0.0, 1.0);
    let k = facing * horizon;
    if k <= 0.02 {
        return;
    }
    let tan = (fov_y * 0.5).tan().max(0.05);
    let aspect = rect.width() / rect.height().max(1.0);
    let mut nx = dir.x / -dir.z / (tan * aspect);
    let mut ny = dir.y / -dir.z / tan;
    // Keep the glare source on or just past the frame, even when the sun
    // sits well above the chase camera's view.
    nx = nx.clamp(-0.95, 0.95);
    ny = ny.clamp(-0.82, 0.82);
    let sun = rect.center() + vec2(nx, -ny) * rect.height() * 0.5;
    let h = rect.height();
    let mut mesh = egui::Mesh::default();
    warm_glow(&mut mesh, sun, h * 0.40, [255, 190, 112], 150.0 * k);
    let centre = rect.center();
    for (t, radius, tint) in [
        (0.35, 0.012, [255, 204, 132]),
        (0.7, 0.018, [255, 176, 96]),
        (1.25, 0.020, [255, 190, 120]),
        (1.6, 0.010, [255, 212, 144]),
    ] {
        let at = sun + (centre - sun) * t;
        warm_glow(&mut mesh, at, h * radius, tint, 120.0 * k);
    }
    p.add(Shape::mesh(mesh));
    let streak = Rect::from_center_size(sun, vec2(h * 0.75, h * 0.007));
    p.rect_filled(
        streak,
        h * 0.003,
        Color32::from_rgba_unmultiplied(255, 200, 128, (70.0 * k) as u8),
    );
}
