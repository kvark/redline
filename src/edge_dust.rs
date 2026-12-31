//! Rust-red plumes kicked up when a craft runs the ribbon edge or scrubs.
//! The GPU pool is fixed (`POOL`) and a CPU ledger refuses bursts that would
//! overflow it, so the particle count is hard capped regardless of traffic.
//! Emission is gated on the fixed-step counter, never on wall clock or RNG.
//!
//! The same ledger also caps the regolith trails every craft drags behind
//! its rear wheels (`trail_effect` / `trail`).

use std::collections::VecDeque;

/// Particles the edge-dust system can ever hold.
pub const POOL: u32 = 768;
/// Upper particle lifetime (s); the ledger frees a burst only after this.
pub const LIFE_MAX: f32 = 1.5;
/// Each craft may emit on one fixed step in this many.
const STEP_GATE: u32 = 3;
/// Within this many metres of the edge a craft starts kicking dust; the
/// plume is full strength from `EDGE_FULL` inside the edge outward.
const EDGE_BAND: f32 = 2.0;
const EDGE_FULL: f32 = 0.4;

pub fn effect() -> blade_particle::ParticleEffect {
    blade_particle::ParticleEffect {
        capacity: POOL,
        emitter: blade_particle::Emitter {
            rate: 0.0,
            burst_count: 0,
            shape: blade_particle::EmitterShape::Sphere { radius: 0.55 },
            cone_angle: 1.05,
        },
        particle: blade_particle::ParticleConfig {
            life: [0.7, LIFE_MAX],
            speed: [0.8, 3.2],
            scale: [0.22, 0.62],
            color: blade_particle::ColorConfig::Palette(vec![
                [168, 74, 40, 170],
                [192, 98, 54, 150],
                [138, 58, 34, 180],
                [206, 132, 86, 120],
            ]),
        },
    }
}

/// Burst size for one craft this step: 0 unless it is near/over the edge or
/// scrubbing sideways at speed.
pub fn plume(off_track: f32, lateral_speed: f32, speed: f32) -> u32 {
    if speed < 5.0 {
        return 0;
    }
    let edge = ((off_track + EDGE_BAND) / (EDGE_BAND - EDGE_FULL)).clamp(0.0, 1.0);
    let scrub = ((lateral_speed.abs() - 2.5) / 4.0).clamp(0.0, 1.0);
    let pace = (speed / 18.0).clamp(0.4, 1.0);
    (edge.max(scrub) * pace * 9.0).round() as u32
}

/// Whether craft `id` may emit on fixed step `step` (staggers the field).
pub fn gate(step: u32, id: usize) -> bool {
    (step + id as u32).is_multiple_of(STEP_GATE)
}

/// Particles the wheel-trail system can ever hold (all craft together).
pub const TRAIL_POOL: u32 = 1536;
/// Upper trail particle lifetime (s).
pub const TRAIL_LIFE_MAX: f32 = 1.8;
/// Trails emit on one fixed step in this many per craft.
const TRAIL_GATE: u32 = 2;

/// Low, wide regolith haze: slow puffs that hang in the air so a craft at
/// pace drags a long tan-rust wake. Muted alpha so four cars do not fog out.
pub fn trail_effect() -> blade_particle::ParticleEffect {
    blade_particle::ParticleEffect {
        capacity: TRAIL_POOL,
        emitter: blade_particle::Emitter {
            rate: 0.0,
            burst_count: 0,
            shape: blade_particle::EmitterShape::Sphere { radius: 0.25 },
            cone_angle: 0.9,
        },
        particle: blade_particle::ParticleConfig {
            life: [0.8, TRAIL_LIFE_MAX],
            speed: [0.3, 1.6],
            scale: [0.16, 0.5],
            color: blade_particle::ColorConfig::Palette(vec![
                [150, 86, 56, 120],
                [176, 112, 76, 100],
                [124, 70, 48, 130],
                [196, 142, 104, 80],
            ]),
        },
    }
}

/// Trail particles per rear wheel this step: rises with speed, and wheel
/// slip (lateral scrub as a share of pace) thickens it into a plume.
pub fn trail(speed: f32, lateral_speed: f32) -> u32 {
    if speed < 6.0 {
        return 0;
    }
    let pace = ((speed - 6.0) / 22.0).clamp(0.0, 1.0);
    let slip = ((lateral_speed.abs() / speed.max(1.0) - 0.04) / 0.2).clamp(0.0, 1.0);
    (pace * (1.0 + 2.0 * slip) + 0.25).floor() as u32
}

/// Whether craft `id` may lay trail on fixed step `step`.
pub fn trail_gate(step: u32, id: usize) -> bool {
    (step + id as u32).is_multiple_of(TRAIL_GATE)
}

/// CPU ledger of live particles: bursts expire `life` after emission.
/// Sparse wind-blown Martian dust motes drifting across the circuit.
pub const WIND_POOL: u32 = 128;
pub const WIND_LIFE_MAX: f32 = 1.8;
const WIND_GATE: u32 = 6;

pub fn wind_effect() -> blade_particle::ParticleEffect {
    blade_particle::ParticleEffect {
        capacity: WIND_POOL,
        emitter: blade_particle::Emitter {
            rate: 0.0,
            burst_count: 0,
            shape: blade_particle::EmitterShape::Sphere { radius: 0.8 },
            cone_angle: 0.06,
        },
        particle: blade_particle::ParticleConfig {
            life: [1.0, WIND_LIFE_MAX],
            speed: [1.5, 3.0],
            scale: [0.28, 0.48],
            color: blade_particle::ColorConfig::Solid([164, 98, 66, 90]),
        },
    }
}

/// Particles are unlit, so dim them away from the sun.
pub fn wind_color(up: glam::Vec3) -> blade_particle::ColorConfig {
    let day = ((up.dot(crate::planet::SUN_DIRECTION.normalize()) + 0.1) / 0.4).clamp(0.0, 1.0);
    let dim = 0.40 + 0.60 * day;
    let [r, g, b] = [164.0, 98.0, 66.0].map(|c| (c * dim) as u8);
    blade_particle::ColorConfig::Solid([r, g, b, (175.0 - 25.0 * day) as u8])
}

/// Cold grey regolith dust for circuits that use the grey palette.
pub fn color_for(
    mut color: blade_particle::ColorConfig,
    cold_grey: bool,
) -> blade_particle::ColorConfig {
    if cold_grey {
        let grey = |c: &mut [u8; 4]| {
            let v = c[0];
            c[0] = (v as f32 * 0.82) as u8;
            c[1] = (v as f32 * 0.88) as u8;
            c[2] = v;
        };
        match color {
            blade_particle::ColorConfig::Solid(ref mut c) => grey(c),
            blade_particle::ColorConfig::Palette(ref mut colors) => {
                colors.iter_mut().for_each(grey)
            }
        }
    }
    color
}

pub fn wind_gate(step: u32) -> bool {
    step.is_multiple_of(WIND_GATE)
}

pub struct Ledger {
    pool: u32,
    life: f32,
    live: VecDeque<(f32, u32)>,
    total: u32,
    peak: u32,
    emitted: u64,
    refused: u64,
}

impl Default for Ledger {
    fn default() -> Self {
        Self::new(POOL, LIFE_MAX)
    }
}

impl Ledger {
    pub fn new(pool: u32, life: f32) -> Self {
        Self {
            pool,
            life,
            live: VecDeque::new(),
            total: 0,
            peak: 0,
            emitted: 0,
            refused: 0,
        }
    }

    /// Grant up to `want` particles at sim time `now` without exceeding the pool.
    pub fn reserve(&mut self, now: f32, want: u32) -> u32 {
        while let Some(&(expiry, count)) = self.live.front() {
            if expiry > now {
                break;
            }
            self.total -= count;
            self.live.pop_front();
        }
        let granted = want.min(self.pool - self.total);
        self.refused += u64::from(want - granted);
        if granted > 0 {
            self.total += granted;
            self.emitted += u64::from(granted);
            self.live.push_back((now + self.life, granted));
            self.peak = self.peak.max(self.total);
        }
        granted
    }

    #[cfg(test)]
    fn live(&self) -> u32 {
        self.total
    }

    pub fn summary(&self, name: &str) -> String {
        format!(
            "{name}: peak_live={} pool={} emitted={} refused={}",
            self.peak, self.pool, self.emitted, self.refused
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plume_needs_edge_or_scrub_and_speed() {
        assert_eq!(plume(-3.0, 0.0, 20.0), 0, "mid-ribbon stays clean");
        assert_eq!(plume(0.5, 0.0, 3.0), 0, "crawling kicks nothing");
        assert!(plume(-0.2, 0.0, 20.0) > 0, "edge kicks dust");
        assert!(plume(-3.0, 6.0, 20.0) > 0, "scrub kicks dust");
        assert!(plume(1.0, 0.0, 20.0) >= plume(-0.6, 0.0, 20.0));
    }

    #[test]
    fn gate_staggers_cars() {
        let fires = (0..30).filter(|&s| gate(s, 0)).count();
        assert_eq!(fires, 10);
        assert!((0..3).any(|s| gate(s, 1) && !gate(s, 0)));
    }

    #[test]
    fn trail_grows_with_speed_and_slip() {
        assert_eq!(trail(4.0, 3.0), 0, "parked craft stay clean");
        assert!(trail(30.0, 0.0) >= 1, "pace drags a wake");
        assert!(trail(30.0, 6.0) > trail(30.0, 0.0), "slip thickens it");
        assert!(trail(12.0, 0.0) <= trail(30.0, 0.0));
        assert!(trail(40.0, 40.0) <= 3);
        assert_eq!((0..10).filter(|&s| trail_gate(s, 1)).count(), 5);
    }

    #[test]
    fn trail_ledger_caps_at_its_own_pool() {
        let mut ledger = Ledger::new(TRAIL_POOL, TRAIL_LIFE_MAX);
        for i in 0..2_000 {
            ledger.reserve(i as f32 * 0.001, 12);
            assert!(ledger.live() <= TRAIL_POOL);
        }
        assert_eq!(ledger.peak, TRAIL_POOL);
    }

    #[test]
    fn ledger_hard_caps_and_recycles() {
        let mut ledger = Ledger::default();
        let mut t = 0.0;
        for _ in 0..1_000 {
            ledger.reserve(t, 40);
            assert!(ledger.live() <= POOL);
            t += 0.01;
        }
        assert_eq!(ledger.peak, POOL);
        assert!(ledger.refused > 0);
        // Everything expires once LIFE_MAX passes with no new bursts.
        assert_eq!(ledger.reserve(t + LIFE_MAX + 0.1, 0), 0);
        assert_eq!(ledger.live(), 0);
    }
}
