//! Speed feedback: chase-camera FOV kick and screen-space speed lines.
//!
//! Everything here is a pure function of speed / boost / time so it is cheap,
//! deterministic, and identical on native and WASM.

/// Speed (m/s) where the FOV starts to open up.
pub const FOV_SPEED_START: f32 = 12.0;
/// Speed (m/s) at which the speed share of the kick is fully applied.
pub const FOV_SPEED_FULL: f32 = 30.0;
/// Extra vertical FOV (radians) at full speed.
pub const FOV_SPEED_KICK: f32 = 0.09;
/// Extra vertical FOV (radians) at full boost, on top of the speed share.
pub const FOV_BOOST_KICK: f32 = 0.13;
/// Rate (1/s) the kick opens toward its target, and the slower ease back.
const FOV_ATTACK: f32 = 7.0;
const FOV_RELEASE: f32 = 2.2;

fn speed_share(speed: f32) -> f32 {
    ((speed - FOV_SPEED_START) / (FOV_SPEED_FULL - FOV_SPEED_START)).clamp(0.0, 1.0)
}

/// Target FOV kick (radians) for the current speed and boost intensity.
pub fn fov_kick_target(speed: f32, boost: f32) -> f32 {
    let s = speed_share(speed);
    FOV_SPEED_KICK * s * s + FOV_BOOST_KICK * boost.clamp(0.0, 1.0)
}

/// Ease `current` toward `target`: snappy open, gentle settle back.
pub fn ease_kick(current: f32, target: f32, dt: f32) -> f32 {
    let rate = if target > current {
        FOV_ATTACK
    } else {
        FOV_RELEASE
    };
    let t = 1.0 - (-dt.max(0.0) * rate).exp();
    current + (target - current) * t
}

/// Speed (m/s) where speed lines start; they are full strength at `LINES_FULL`.
/// The scripted race tops out near 28 m/s, so full strength sits just below it.
pub const LINES_START: f32 = 10.0;
pub const LINES_FULL: f32 = 25.0;

/// Speed-line strength in [0, 1]: off below `LINES_START`, building quickly
/// with pace (WipEout-style rush by cruising speed), and full while boosting.
pub fn line_intensity(speed: f32, boost: f32) -> f32 {
    let pace = ((speed - LINES_START) / (LINES_FULL - LINES_START)).clamp(0.0, 1.0);
    (0.92 * pace.powf(0.75) + boost.clamp(0.0, 1.0)).clamp(0.0, 1.0)
}

/// Boost surge: a cyan flash on the step boost begins plus a short glow that
/// lingers after the thrust fades. Stepped on the fixed physics step from the
/// boost level alone, so it is deterministic and `--freeze-at` reproducible.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Surge {
    /// Held boost level in [0, 1]: follows boost up, eases back down slowly.
    pub level: f32,
    /// Onset flash in [0, 1]; decays in about a fifth of a second.
    pub flash: f32,
    last: f32,
}

const SURGE_HOLD: f32 = 0.32;
const FLASH_DECAY: f32 = 0.16;

impl Surge {
    pub fn step(&mut self, boost: f32, dt: f32) {
        let b = boost.clamp(0.0, 1.0);
        let dt = dt.max(0.0);
        if b >= 0.3 && self.last < 0.1 {
            self.flash = 1.0;
        }
        self.last = b;
        self.flash *= (-dt / FLASH_DECAY).exp();
        self.level = b.max(self.level * (-dt / SURGE_HOLD).exp());
    }
}

/// Streak color (sRGB): dusk-warm white at pace; boost snaps it to cyan
/// (fully by a third of the way up), keeping cyan reserved for boost/go.
pub fn line_color(boost: f32) -> [u8; 3] {
    let warm = [255.0, 238.0, 222.0];
    let cyan = [90.0, 232.0, 255.0];
    let b = (boost.clamp(0.0, 1.0) * 3.0).clamp(0.0, 1.0);
    let b = b * b * (3.0 - 2.0 * b);
    std::array::from_fn(|i| (warm[i] + (cyan[i] - warm[i]) * b).round() as u8)
}

/// Edge darkening (alpha in [0, 1]) that tunnels the view at speed. Kept
/// moderate so the terrain at the edges stays readable.
pub fn vignette(intensity: f32) -> f32 {
    0.42 * intensity.clamp(0.0, 1.0)
}

/// One radial streak in normalized screen space: `angle` around the focus,
/// `inner`/`outer` as fractions of the focus-to-corner radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Streak {
    pub angle: f32,
    pub inner: f32,
    pub outer: f32,
    pub alpha: f32,
    /// Width (px at 720p) at the outer end; streaks taper to a point inward.
    pub width: f32,
}

impl Default for Streak {
    fn default() -> Self {
        Self {
            angle: 0.0,
            inner: 0.0,
            outer: 0.0,
            alpha: 0.0,
            width: 0.0,
        }
    }
}

/// Candidate streaks; only a fraction survive the bottom-sector cull, so the
/// visible count stays well under this.
pub const MAX_STREAKS: usize = 96;
/// Streaks never start closer than this to the focus (kept clear to drive).
pub const CLEAR_RADIUS: f32 = 0.36;

/// Fixed-size streak list: no heap traffic in the per-frame UI path.
#[derive(Clone, Copy, Debug)]
pub struct Streaks {
    items: [Streak; MAX_STREAKS],
    len: usize,
}

impl Streaks {
    pub fn as_slice(&self) -> &[Streak] {
        &self.items[..self.len]
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// Streaks for this frame. `phase` is a monotonically increasing time (s);
/// each streak flies outward and respawns, so the field animates cheaply.
/// `flash` (0..1) stretches and brightens them for the boost onset.
/// Downward streaks (the lower sector, where the car sits) are dropped so
/// the craft and the road just ahead stay clean.
pub fn streaks(intensity: f32, phase: f32, flash: f32) -> Streaks {
    let intensity = intensity.clamp(0.0, 1.0);
    let flash = flash.clamp(0.0, 1.0);
    let drive = intensity.max(flash);
    let mut out = Streaks {
        items: [Streak::default(); MAX_STREAKS],
        len: 0,
    };
    if drive < 0.02 {
        return out;
    }
    let count = (20.0 + (MAX_STREAKS as f32 - 20.0) * drive) as usize;
    for i in 0..count.min(MAX_STREAKS) {
        let h = hash(i as u32);
        let angle = (h & 0xFFFF) as f32 / 65_535.0 * std::f32::consts::TAU;
        // Screen y grows downward: drop the sector pointing at the car.
        let down = angle.sin();
        if down > 0.35 {
            continue;
        }
        let speed = 1.5 + ((h >> 16) & 0xFF) as f32 / 255.0 * 1.9;
        let offset = ((h >> 24) & 0xFF) as f32 / 255.0;
        let life = (phase * speed + offset).fract();
        // Keep the middle of the screen clean; streaks accelerate outward
        // and stretch as they go.
        let inner = CLEAR_RADIUS + 0.6 * life * life;
        let thick = ((h >> 8) & 0xFF) as f32 / 255.0;
        // A few long "hero" streaks sell the rush.
        let hero = if thick > 0.75 { 1.6 } else { 1.0 };
        let length = (0.18 + 0.5 * intensity + 0.4 * flash) * (0.5 + life) * hero;
        let fade = (1.0 - life) * life * 4.0;
        // Fade streaks that lean downward so the cull has no hard edge.
        let sector = (1.0 - (down - 0.05).max(0.0) / 0.3).clamp(0.0, 1.0);
        out.items[out.len] = Streak {
            angle,
            inner,
            outer: inner + length,
            alpha: ((0.7 + 0.3 * thick) * drive.sqrt() * fade * sector * (1.0 + 0.6 * flash))
                .clamp(0.0, 1.0),
            width: (1.8 + 3.6 * thick * thick) * (0.7 + 0.6 * intensity) * (1.0 + 0.5 * flash),
        };
        out.len += 1;
    }
    out
}

fn hash(x: u32) -> u32 {
    let mut x = x.wrapping_mul(0x9E37_79B9).wrapping_add(0x7F4A_7C15);
    x = (x ^ (x >> 16)).wrapping_mul(0x85EB_CA6B);
    x = (x ^ (x >> 13)).wrapping_mul(0xC2B2_AE35);
    x ^ (x >> 16)
}

#[cfg(test)]
fn surge_glow(s: &Surge) -> f32 {
    (0.75 * s.level + 0.6 * s.flash).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fov_kick_grows_with_speed_and_boost() {
        assert_eq!(fov_kick_target(5.0, 0.0), 0.0);
        let cruise = fov_kick_target(22.0, 0.0);
        let flat_out = fov_kick_target(40.0, 0.0);
        assert!(cruise > 0.0 && cruise < flat_out);
        assert!((flat_out - FOV_SPEED_KICK).abs() < 1e-6);
        assert!(fov_kick_target(22.0, 1.0) > flat_out);
    }

    #[test]
    fn kick_opens_fast_and_eases_back_slowly() {
        let up = ease_kick(0.0, 0.2, 0.1);
        let down = 0.2 - ease_kick(0.2, 0.0, 0.1);
        assert!(up > down, "attack {up} should beat release {down}");
        let mut k = 0.2;
        for _ in 0..300 {
            k = ease_kick(k, 0.0, 1.0 / 60.0);
        }
        assert!(k < 1e-3);
    }

    #[test]
    fn streaks_scale_with_intensity_and_stay_off_center() {
        assert!(streaks(0.0, 1.0, 0.0).is_empty());
        let calm = streaks(0.3, 1.0, 0.0);
        let boost = streaks(1.0, 1.0, 0.0);
        assert!(boost.len() > calm.len());
        assert!(boost.len() < 80, "crisp, not a fog: {}", boost.len());
        assert!(boost.len() <= MAX_STREAKS);
        for s in boost.as_slice() {
            assert!(s.inner >= CLEAR_RADIUS && s.outer > s.inner);
            assert!((0.0..=1.0).contains(&s.alpha));
        }
        assert!(line_intensity(30.0, 0.0) < line_intensity(30.0, 0.8));
        assert!(boost.as_slice().iter().all(|s| s.width > 0.0));
    }

    #[test]
    fn lines_wait_for_pace_and_only_boost_is_cyan() {
        assert_eq!(line_intensity(LINES_START - 1.0, 0.0), 0.0);
        assert!(line_intensity(LINES_FULL, 0.0) > 0.85);
        assert!(line_intensity(18.0, 0.0) > 0.5, "cruise already streaks");
        assert_eq!(line_intensity(0.0, 1.0), 1.0);
        let [r, _, b] = line_color(0.0);
        assert!(r > b, "pace lines stay warm white");
        let [r, g, b] = line_color(1.0);
        assert!(b > r && g > r, "boost lines go cyan");
        assert!(vignette(1.0) > vignette(0.2) && vignette(0.0) == 0.0);
    }

    #[test]
    fn surge_flashes_on_onset_and_lingers() {
        let mut surge = Surge::default();
        for _ in 0..10 {
            surge.step(0.0, 0.01);
        }
        assert_eq!(surge_glow(&surge), 0.0);
        surge.step(1.0, 0.01);
        assert!(surge.flash > 0.9 && surge_glow(&surge) > 0.9);
        // Boost fades out; the glow lingers, then dies.
        let mut boost = 1.0_f32;
        for _ in 0..20 {
            boost = (boost - 0.05).max(0.0);
            surge.step(boost, 0.01);
        }
        assert!(surge.level > 0.5 && surge.flash < 0.5);
        for _ in 0..200 {
            surge.step(0.0, 0.01);
        }
        assert!(surge_glow(&surge) < 0.01);
        // A held boost never re-flashes.
        let mut held = Surge::default();
        held.step(1.0, 0.01);
        for _ in 0..100 {
            held.step(1.0, 0.01);
        }
        assert!(held.flash < 0.01);
    }

    #[test]
    fn flash_stretches_streaks() {
        let calm = streaks(0.6, 1.0, 0.0);
        let burst = streaks(0.6, 1.0, 1.0);
        assert!(burst.len() >= calm.len());
        assert!(
            burst.as_slice()[0].outer - burst.as_slice()[0].inner
                > calm.as_slice()[0].outer - calm.as_slice()[0].inner
        );
    }
}
