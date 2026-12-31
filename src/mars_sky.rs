//! Equirect Mars sky for the environment map: a bold butterscotch dome that
//! sinks to dusky rust away from the sun, with horizon dust haze, high Martian
//! dust wisps, stars, plus Phobos and Deimos. Baked once on the CPU into the
//! existing env-map path, so no new shader, blend mode or texture format
//! reaches WebGL2 and runtime CPU cost is zero.

use std::f32::consts;

use crate::planet;

/// Sun disc and halo half-angles (radians).
const SUN_CORE: f32 = 0.09;
const SUN_GLOW: f32 = 0.42;
/// From the Martian surface Phobos spans ~0.6 of the Sun's disc and Deimos
/// is close to a bright point (~0.1). Deimos is nudged up to stay visible.
const PHOBOS_RADIUS: f32 = SUN_CORE * 0.68;
const DEIMOS_RADIUS: f32 = SUN_CORE * 0.16;

pub const PHOBOS_DIR: glam::Vec3 = glam::Vec3::new(0.844, 0.03, -0.535);
pub const DEIMOS_DIR: glam::Vec3 = glam::Vec3::new(0.643, 0.503, -0.577);

/// Dusk sky stops as on-screen sRGB: deep indigo away from the sun, a plum
/// band, rose-rust afterglow, and hot gold around the low sun (BeamNG dusk,
/// Redout canyon). Kept clear of the cyan/amber signal hues.
const FAR: glam::Vec3 = glam::Vec3::new(44.0, 32.0, 88.0);
const MID: glam::Vec3 = glam::Vec3::new(110.0, 54.0, 112.0);
const GLOW: glam::Vec3 = glam::Vec3::new(176.0, 78.0, 70.0);
const NEAR: glam::Vec3 = glam::Vec3::new(188.0, 128.0, 76.0);
/// Warm suspended-regolith horizon haze tint (sunward) and cool dust (anti-sun).
const HAZE_WARM: glam::Vec3 = glam::Vec3::new(196.0, 110.0, 78.0);
const HAZE_COOL: glam::Vec3 = glam::Vec3::new(118.0, 62.0, 102.0);

/// Blade's raster sky shows an `Rgba8Unorm` env texel `v` (linear) as
/// `srgb(v / (v + 1))`, a fixed Reinhard, so the brightest texel only reaches
/// half of linear white (~188 sRGB) and baked sRGB-looking bytes wash out.
/// `texel` bakes an on-screen sRGB target through the inverse of that;
/// `shown` is the forward map.
fn texel(screen: glam::Vec3) -> [u8; 4] {
    let c = screen.to_array().map(|v| {
        let l = srgb_to_linear(v / 255.0).min(0.5);
        (l / (1.0 - l) * 255.0).round().clamp(0.0, 255.0) as u8
    });
    [c[0], c[1], c[2], 255]
}

fn shown(bytes: glam::Vec3) -> glam::Vec3 {
    let l = bytes / 255.0;
    glam::Vec3::from_array((l / (l + 1.0)).to_array().map(linear_to_srgb)) * 255.0
}

fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Inverse of Blade's raster `map_equirect_dir_to_uv`.
fn texel_dir(x: u32, y: u32, width: u32, height: u32) -> glam::Vec3 {
    let u = (x as f32 + 0.5) / width as f32;
    let v = (y as f32 + 0.5) / height as f32;
    let yaw = (u * 2.0 - 1.0) * consts::PI;
    let pitch = (v - 0.5) * consts::PI;
    glam::Vec3::new(
        pitch.cos() * yaw.sin(),
        pitch.sin(),
        pitch.cos() * yaw.cos(),
    )
}

/// Subtle layered Martian dust wisps / high cirrus streaks (0..1).
fn dust_wisp(dir: glam::Vec3) -> f32 {
    let az = dir.x.atan2(dir.z);
    let el = dir.y;
    let w1 = (el * 11.0 + (az * 2.0).sin() * 0.9 + (az * 5.0 + 1.1).cos() * 0.35).sin();
    let w2 = (el * 19.0 - (az * 3.0 - 0.7).cos() * 0.7 + (dir.x * 4.5).sin() * 0.4).sin();
    let band = (1.0 - (el.abs() - 0.22).abs() * 2.6).clamp(0.0, 1.0);
    ((w1 * 0.6 + w2 * 0.4) * 0.5 + 0.5).powf(2.4) * band
}

/// Lit moon color at `dir`, if it falls on the disc (`squash` < 1 flattens it).
fn moon(
    dir: glam::Vec3,
    center: glam::Vec3,
    radius: f32,
    squash: f32,
    sun: glam::Vec3,
) -> Option<glam::Vec3> {
    let center = center.normalize();
    if dir.dot(center) < (radius * 1.6).cos() {
        return None;
    }
    let e1 = center.any_orthonormal_vector();
    let e2 = center.cross(e1);
    let x = dir.dot(e1) / radius;
    let y = dir.dot(e2) / (radius * squash);
    let r2 = x * x + y * y;
    if r2 >= 1.0 {
        return None;
    }
    // The visible hemisphere faces the observer, i.e. -center.
    let normal = e1 * x + e2 * y - center * (1.0 - r2).sqrt();
    let lit = normal.dot(sun).max(0.0);
    // Soft limb so the disc does not alias into a hard square edge.
    let limb = ((1.0 - r2) * 6.0).min(1.0);
    // Coarse albedo blotches + Stickney-like crater depression without a texture.
    let blotch = 0.84 + 0.16 * ((x * 5.3).sin() * (y * 4.1 + x * 2.0).cos());
    let stickney = (((x - 0.25).powi(2) + (y + 0.15).powi(2)).sqrt() * 3.2).clamp(0.65, 1.0);
    let rim = (r2.powf(3.0) * lit * 0.35).min(0.35);
    Some(
        glam::Vec3::new(152.0, 128.0, 112.0) * (0.14 + 0.92 * lit + rim) * limb * blotch * stickney,
    )
}

pub fn sky(width: u32, height: u32) -> Vec<[u8; 4]> {
    sky_look(
        width,
        height,
        crate::look::look(crate::menu::MapId::MarsClassic),
    )
}

pub fn sky_look(width: u32, height: u32, look: crate::look::Look) -> Vec<[u8; 4]> {
    let sun = planet::SUN_DIRECTION.normalize();
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            let dir = texel_dir(x, y, width, height);
            let t = (dir.dot(sun) + 1.0) * 0.5;
            // Indigo holds most of the dome; the afterglow hugs the sun.
            let mut color = if t < 0.45 {
                FAR.lerp(MID, (t / 0.45).powf(1.3))
            } else if t < 0.78 {
                MID.lerp(GLOW, (t - 0.45) / 0.33)
            } else {
                GLOW.lerp(NEAR, ((t - 0.78) / 0.22).powf(0.8))
            };
            // Suspended Martian horizon haze: strongest near the equatorial dust
            // belt and warmer toward the sun, giving depth without washing out dusk.
            let horizon = (1.0 - dir.y.abs() * 2.4).clamp(0.0, 1.0).powf(2.2);
            let clear_sky = color;
            let haze_tint = HAZE_COOL.lerp(HAZE_WARM, t.powf(1.2));
            color = color.lerp(haze_tint, horizon * (0.14 + 0.18 * t));
            // High-altitude Martian dust wisps.
            let wisp = dust_wisp(dir);
            let wisp_tint =
                glam::Vec3::new(136.0, 74.0, 116.0).lerp(glam::Vec3::new(204.0, 134.0, 92.0), t);
            color = color.lerp(wisp_tint, wisp * (0.10 + 0.14 * t));
            // Fine suspended-dust grain keeps the dome from banding.
            let grain = (crate::game::hash_u32(x ^ y.wrapping_mul(width)) & 7) as f32 - 3.5;
            color += glam::Vec3::splat(grain * 0.8);
            // Two-tier starfield on the dark indigo side.
            let h = crate::game::hash_u32(x.wrapping_mul(9_781) ^ y.wrapping_mul(6_271));
            if t < 0.38 {
                let dark = 1.0 - t / 0.38;
                if h.is_multiple_of(1_200) {
                    color += glam::Vec3::new(125.0, 122.0, 138.0) * dark;
                } else if h.is_multiple_of(320) {
                    color += glam::Vec3::splat(46.0 * dark);
                }
            }
            let angle = dir.dot(sun).clamp(-1.0, 1.0).acos();
            if angle < SUN_GLOW {
                let core = (1.0 - (angle / SUN_CORE).min(1.0)).powf(0.6);
                let halo = (1.0 - angle / SUN_GLOW).powf(2.2) * 0.48;
                color = color.lerp(glam::Vec3::new(255.0, 238.0, 200.0), (core + halo).min(1.0));
            }
            for (center, radius, squash) in [
                (PHOBOS_DIR, PHOBOS_RADIUS, 0.8),
                (DEIMOS_DIR, DEIMOS_RADIUS, 1.0),
            ] {
                // Soft dusty aureole around Phobos so it reads cleanly against dusk.
                let m_ang = dir.dot(center.normalize()).clamp(-1.0, 1.0).acos();
                if m_ang < radius * 2.2 {
                    let aura = (1.0 - m_ang / (radius * 2.2)).powf(2.0) * 0.16;
                    color = color.lerp(glam::Vec3::new(170.0, 146.0, 132.0), aura);
                }
                // Moons keep the on-screen look they had as raw texels.
                if let Some(lit) = moon(dir, center, radius, squash, sun) {
                    color = shown(lit);
                }
            }
            if look.sky != [1.0, 1.0, 1.0] || look.sky_lift != [0.0; 3] {
                color = glam::Vec3::new(
                    color.x * look.sky[0] + look.sky_lift[0],
                    color.y * look.sky[1] + look.sky_lift[1],
                    color.z * look.sky[2] + look.sky_lift[2],
                );
                let haze_mix = (look.haze - 1.0).clamp(-1.0, 0.8);
                if haze_mix > 0.0 {
                    let haze = glam::Vec3::from_array(look.haze_color) * 180.0;
                    color = color.lerp(haze, horizon * haze_mix * 0.35);
                } else if haze_mix < 0.0 {
                    let clear_sky = glam::Vec3::new(
                        clear_sky.x * look.sky[0] + look.sky_lift[0],
                        clear_sky.y * look.sky[1] + look.sky_lift[1],
                        clear_sky.z * look.sky[2] + look.sky_lift[2],
                    );
                    color = color.lerp(clear_sky, horizon * -haze_mix);
                }
            }
            if look.landmark == crate::look::Landmark::MarsInSky {
                let mars_dir = glam::Vec3::new(-0.36, -0.61, -0.71).normalize();
                let ang = dir.dot(mars_dir).clamp(-1.0, 1.0).acos();
                let radius = 0.32;
                if ang < radius {
                    color = glam::Vec3::new(214.0, 104.0, 62.0);
                }
            }
            pixels.push(texel(
                color.clamp(glam::Vec3::ZERO, glam::Vec3::splat(255.0)),
            ));
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(sky: &[[u8; 4]], w: u32, h: u32, dir: glam::Vec3) -> [u8; 4] {
        let dir = dir.normalize();
        let u = (dir.x.atan2(dir.z) / consts::PI + 1.0) * 0.5;
        let v = dir.y.clamp(-1.0, 1.0).asin() / consts::PI + 0.5;
        let x = ((u * w as f32) as u32).min(w - 1);
        let y = ((v * h as f32) as u32).min(h - 1);
        sky[(y * w + x) as usize]
    }

    #[test]
    fn dusk_is_warm_near_sun_and_indigo_away() {
        let (w, h) = (512, 256);
        let sky = sky(w, h);
        assert_eq!(sky.len(), (w * h) as usize);
        let sun = planet::SUN_DIRECTION.normalize();
        let side = sun.any_orthonormal_vector();
        let near = at(&sky, w, h, sun + side * 0.7);
        let far = at(&sky, w, h, -sun);
        assert!(
            near[0] > near[1] && near[1] > near[2],
            "warm butterscotch {near:?}"
        );
        assert!(far[0] < near[0] / 2, "anti-sun stays dusky {far:?}");
        assert!(
            far[2] > far[0] && far[2] > far[1],
            "anti-sun is indigo {far:?}"
        );
    }

    #[test]
    fn stops_land_on_screen_as_baked() {
        // Every stop sits inside the sky pass's displayable range, so the
        // inverse bake round-trips to within a byte of its sRGB target.
        for stop in [FAR, MID, GLOW, NEAR] {
            let t = texel(stop);
            let back = shown(glam::Vec3::new(t[0] as f32, t[1] as f32, t[2] as f32));
            assert!((back - stop).abs().max_element() < 2.0, "{stop} -> {back}");
        }
    }

    #[test]
    fn phobos_reads_larger_than_deimos() {
        // Same angular sweep for both, so the hit count measures disc width.
        let disc = |center: glam::Vec3, radius: f32| {
            let e1 = center.normalize().any_orthonormal_vector();
            (0..400)
                .filter(|i| {
                    let off = (*i as f32 / 200.0 - 1.0) * 0.12;
                    let dir = (center.normalize() + e1 * off).normalize();
                    moon(dir, center, radius, 1.0, planet::SUN_DIRECTION.normalize()).is_some()
                })
                .count()
        };
        let phobos = disc(PHOBOS_DIR, PHOBOS_RADIUS);
        let deimos = disc(DEIMOS_DIR, DEIMOS_RADIUS);
        assert!(phobos > deimos * 3, "phobos {phobos} deimos {deimos}");
        assert!(deimos > 0);
    }
}
