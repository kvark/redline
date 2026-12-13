//! Render-side motion feel: fixed-step pose interpolation, the chase-camera
//! springs, FOV easing, and visual body roll / pitch / heave.
//!
//! Everything here only *reads* the simulation. State advances on the fixed
//! physics step (so scripted captures stay deterministic) and is blended to the
//! render instant with the step accumulator's alpha.

use crate::{speed_fx, vehicle};
use vehicle::Isometry;

// ---- Tuning: every feel knob lives here. ----
/// A pose jump larger than this (m) in one step is a teleport: snap, don't blend.
pub const SNAP_DISTANCE: f32 = 6.0;
/// So is a turn larger than this (rad) in one step: automatic flip recovery stands the car up in place.
pub const SNAP_ANGLE: f32 = 0.5;
/// Spring rate (1/s) smoothing the accelerations that drive body tilt.
pub const TILT_OMEGA: f32 = 9.0;
/// Body roll / pitch (rad) per m/s² of lateral / longitudinal acceleration.
pub const ROLL_PER_ACCEL: f32 = 0.006;
pub const PITCH_PER_ACCEL: f32 = 0.004;
/// Cap on the visual tilt (rad) so hard hits never flip the shell.
pub const MAX_TILT: f32 = 0.09;
/// Pivot (m) below the chassis center the shell tilts around (reads as suspension).
pub const TILT_PIVOT_DROP: f32 = 0.35;
/// Shell heave (m) per m/s² of vertical acceleration, and its cap.
pub const HEAVE_PER_ACCEL: f32 = 0.004;
pub const MAX_HEAVE: f32 = 0.06;
/// Heading follow rate (1/s) at rest for the default `Camera::speed` (6), and the extra per m/s.
pub const YAW_OMEGA: f32 = 5.0;
pub const YAW_OMEGA_PER_SPEED: f32 = 0.08;
/// How much the velocity direction (smooth) outweighs the body nose (chatters).
pub const VELOCITY_HEADING_WEIGHT: f32 = 2.0;
/// Camera eye-offset spring rate (1/s): soaks bumps and step chatter.
pub const EYE_OMEGA: f32 = 10.0;
/// Chase distance stretch (m) per m/s, per m/s² of accel, and at full boost.
pub const DIST_PER_SPEED: f32 = 0.05;
pub const DIST_PER_ACCEL: f32 = 0.12;
pub const BOOST_PULLBACK: f32 = 1.2;
pub const DIST_OMEGA: f32 = 4.0;
/// Look-ahead (m) along the heading at full speed.
pub const LOOK_AHEAD: f32 = 2.5;
/// Camera bank into the turn per (rad/s · m/s), its cap, and the outward swing (m/rad).
pub const LEAN_GAIN: f32 = 0.012;
pub const MAX_LEAN: f32 = 0.12;
pub const LEAN_SHIFT: f32 = 3.0;
pub const LEAN_OMEGA: f32 = 4.0;
/// Landing shake: vertical accel (m/s²) that starts it, amplitude (m), decay (1/s).
pub const SHAKE_ACCEL: f32 = 25.0;
pub const SHAKE_AMPLITUDE: f32 = 0.06;
pub const SHAKE_DECAY: f32 = 6.0;

/// Critically damped spring (exact integration, stable at any dt).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spring {
    pub value: f32,
    pub rate: f32,
}

impl Spring {
    pub fn step(&mut self, target: f32, omega: f32, dt: f32) {
        let x = self.value - target;
        let e = (-omega * dt).exp();
        let t = (self.rate + omega * x) * dt;
        self.value = target + (x + t) * e;
        self.rate = (self.rate - omega * t) * e;
    }
}

/// [`Spring`] per component.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spring3 {
    pub value: glam::Vec3,
    pub rate: glam::Vec3,
}

impl Spring3 {
    pub fn at(value: glam::Vec3) -> Self {
        Self {
            value,
            rate: glam::Vec3::ZERO,
        }
    }
    pub fn step(&mut self, target: glam::Vec3, omega: f32, dt: f32) {
        let x = self.value - target;
        let e = (-omega * dt).exp();
        let t = (self.rate + omega * x) * dt;
        self.value = target + (x + t) * e;
        self.rate = (self.rate - omega * t) * e;
    }
}

pub fn blend(a: &Isometry, b: &Isometry, alpha: f32) -> Isometry {
    let alpha = alpha.clamp(0.0, 1.0);
    Isometry {
        position: a.position.lerp(b.position, alpha),
        orientation: a.orientation.slerp(b.orientation, alpha).normalize(),
    }
}

/// Previous / current fixed-step pose of one body.
#[derive(Clone)]
pub struct PoseTrack {
    prev: Isometry,
    pub curr: Isometry,
}

impl PoseTrack {
    pub fn new(pose: Isometry) -> Self {
        Self {
            prev: pose.clone(),
            curr: pose,
        }
    }
    /// Returns true when the step was a teleport (snapped instead of blended).
    pub fn push(&mut self, pose: Isometry) -> bool {
        let snap = pose.position.distance(self.curr.position) > SNAP_DISTANCE
            || pose.orientation.angle_between(self.curr.orientation) > SNAP_ANGLE;
        self.prev = if snap {
            pose.clone()
        } else {
            self.curr.clone()
        };
        self.curr = pose;
        snap
    }
    pub fn sample(&self, alpha: f32) -> Isometry {
        blend(&self.prev, &self.curr, alpha)
    }
}

/// Smoothed body-space acceleration (lateral, longitudinal, vertical) driving
/// the shell's roll, pitch and heave.
#[derive(Clone, Default)]
pub struct Tilt {
    last_velocity: Option<glam::Vec3>,
    accel: [Spring; 3],
    prev: glam::Vec3,
    curr: glam::Vec3,
}

impl Tilt {
    pub fn step(&mut self, pose: &Isometry, velocity: glam::Vec3, dt: f32) {
        let raw = match self.last_velocity {
            Some(last) if dt > 0.0 => (velocity - last) / dt,
            _ => glam::Vec3::ZERO,
        };
        self.last_velocity = Some(velocity);
        let local = pose.orientation.inverse() * raw;
        let local = local.clamp(glam::Vec3::splat(-60.0), glam::Vec3::splat(60.0));
        for (spring, target) in self.accel.iter_mut().zip([local.x, local.z, local.y]) {
            spring.step(target, TILT_OMEGA, dt);
        }
        self.prev = self.curr;
        self.curr = glam::Vec3::new(
            self.accel[0].value,
            self.accel[1].value,
            self.accel[2].value,
        );
    }

    /// Smoothed (lateral, longitudinal, vertical) acceleration at the render instant.
    pub fn sample(&self, alpha: f32) -> glam::Vec3 {
        self.prev.lerp(self.curr, alpha.clamp(0.0, 1.0))
    }

    /// Shell pose: the chassis pose leaned away from the acceleration around a
    /// pivot under the chassis, plus a little heave. Wheels never see this.
    pub fn apply(&self, chassis: &Isometry, alpha: f32) -> Isometry {
        let a = self.sample(alpha);
        let q = chassis.orientation;
        let (right, up, fwd) = (q * glam::Vec3::X, q * glam::Vec3::Y, q * glam::Vec3::Z);
        // Lean the top toward -accel: out of the corner, nose up on throttle.
        let away = -(right * a.x * ROLL_PER_ACCEL + fwd * a.y * PITCH_PER_ACCEL);
        let tilt = up.cross(away).clamp_length_max(MAX_TILT);
        let rot = glam::Quat::from_scaled_axis(tilt);
        let pivot = chassis.position - up * TILT_PIVOT_DROP;
        let heave = (-a.z * HEAVE_PER_ACCEL).clamp(-MAX_HEAVE, MAX_HEAVE);
        Isometry {
            position: pivot + rot * (up * TILT_PIVOT_DROP) + up * heave,
            orientation: (rot * q).normalize(),
        }
    }
}

/// One racer's visual proxies: interpolated body + wheels, tilted shell.
pub struct Racer {
    body: blade_engine::ObjectHandle,
    tracks: Vec<PoseTrack>,
    pub tilt: Tilt,
    pub snapped: bool,
}

impl Racer {
    pub fn new(engine: &blade_engine::Engine, vehicle: &vehicle::Vehicle) -> Self {
        Self {
            body: vehicle.body_handle,
            tracks: vehicle
                .visuals
                .iter()
                .map(|&(physics, _)| PoseTrack::new(predicted(engine, physics)))
                .collect(),
            tilt: Tilt::default(),
            snapped: true,
        }
    }

    pub fn matches(&self, vehicle: &vehicle::Vehicle) -> bool {
        self.body == vehicle.body_handle && self.tracks.len() == vehicle.visuals.len()
    }

    pub fn chassis(&self) -> &Isometry {
        &self.tracks[0].curr
    }

    pub fn observe(&mut self, engine: &blade_engine::Engine, vehicle: &vehicle::Vehicle, dt: f32) {
        self.snapped = false;
        for (track, &(physics, _)) in self.tracks.iter_mut().zip(vehicle.visuals.iter()) {
            self.snapped |= track.push(predicted(engine, physics));
        }
        if self.snapped {
            self.tilt = Tilt::default();
        }
        let (velocity, _) = engine.get_velocity(vehicle.body_handle);
        self.tilt.step(&self.tracks[0].curr, velocity.into(), dt);
    }

    pub fn apply(&self, engine: &mut blade_engine::Engine, vehicle: &vehicle::Vehicle, alpha: f32) {
        for (index, (track, &(_, proxy))) in
            self.tracks.iter().zip(vehicle.visuals.iter()).enumerate()
        {
            let mut pose = track.sample(alpha);
            if index == 0 {
                pose = self.tilt.apply(&pose, alpha);
            }
            engine.teleport_object(proxy, pose.to_blade());
        }
    }
}

/// The pose Blade itself would render: last step plus its sub-step remainder.
fn predicted(engine: &blade_engine::Engine, handle: blade_engine::ObjectHandle) -> Isometry {
    engine
        .get_object_transform(handle, blade_engine::Prediction::IntegrateVelocityAndForces)
        .into()
}

/// What the chase camera needs from the player each fixed step.
pub struct CamInput<'a> {
    pub chassis: &'a Isometry,
    pub velocity: glam::Vec3,
    pub boost: f32,
    pub accel: glam::Vec3,
    pub config: &'a crate::config::Camera,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CamPose {
    pub eye: glam::Vec3,
    pub target: glam::Vec3,
    pub up: glam::Vec3,
    pub fov_kick: f32,
}

/// Spring chase camera, stepped on the fixed physics tick and blended per frame.
#[derive(Default)]
pub struct ChaseCam {
    heading: Option<glam::Vec3>,
    yaw_lag: Spring,
    distance: Spring,
    eye_offset: Spring3,
    lean: Spring3,
    shake: f32,
    shake_phase: f32,
    fov_kick: f32,
    prev: Option<CamPose>,
    curr: Option<CamPose>,
}

impl ChaseCam {
    pub fn step(&mut self, input: &CamInput, dt: f32) {
        let cc = input.config;
        let pos = input.chassis.position;
        let up = pos.normalize_or_zero();
        let speed = input.velocity.length();
        let nose = tangent(input.chassis.orientation * glam::Vec3::Z, up);
        let travel = tangent(input.velocity, up) * (speed / 10.0).min(1.0);
        let target = tangent(nose + travel * VELOCITY_HEADING_WEIGHT, up);
        let target = if target == glam::Vec3::ZERO {
            nose
        } else {
            target
        };
        let heading = self
            .heading
            .map(|h| tangent(h, up))
            .filter(|h| *h != glam::Vec3::ZERO);
        let Some(old) = heading else {
            self.reset(target, cc.distance);
            self.heading = Some(target);
            return self.finish(input, up, target, speed);
        };
        // Follow the heading angle with a spring: Rapier's per-step yaw chatter
        // is far above this cutoff, so it never reaches the view.
        self.yaw_lag.value = signed_angle(target, old, up);
        self.yaw_lag.step(
            0.0,
            YAW_OMEGA * cc.speed / 6.0 + YAW_OMEGA_PER_SPEED * speed,
            dt,
        );
        let heading = glam::Quat::from_axis_angle(up, self.yaw_lag.value) * target;
        let turn = (heading - old) / dt.max(1e-4);
        self.lean.step(
            (turn * speed * LEAN_GAIN).clamp_length_max(MAX_LEAN),
            LEAN_OMEGA,
            dt,
        );
        let dist_target = cc.distance
            + DIST_PER_SPEED * speed
            + DIST_PER_ACCEL * input.accel.y.clamp(-10.0, 20.0)
            + BOOST_PULLBACK * input.boost.clamp(0.0, 1.0);
        self.distance.step(dist_target, DIST_OMEGA, dt);
        if input.accel.z.abs() > SHAKE_ACCEL {
            self.shake = self
                .shake
                .max((input.accel.z.abs() / SHAKE_ACCEL - 1.0).min(1.0));
        }
        self.shake *= (-SHAKE_DECAY * dt).exp();
        self.shake_phase += dt;
        self.fov_kick = speed_fx::ease_kick(
            self.fov_kick,
            speed_fx::fov_kick_target(speed, input.boost),
            dt,
        );
        self.heading = Some(heading);
        let offset = self.raw_offset(cc, up, heading);
        self.eye_offset.step(offset, EYE_OMEGA, dt);
        self.finish(input, up, heading, speed);
    }

    fn reset(&mut self, heading: glam::Vec3, distance: f32) {
        *self = Self {
            heading: Some(heading),
            distance: Spring {
                value: distance,
                rate: 0.0,
            },
            ..Self::default()
        };
    }

    /// Snap to the car next step (respawn, recover, race start).
    pub fn cut(&mut self) {
        self.heading = None;
    }

    fn raw_offset(
        &self,
        cc: &crate::config::Camera,
        up: glam::Vec3,
        heading: glam::Vec3,
    ) -> glam::Vec3 {
        let right = up.cross(heading);
        let orbit = glam::Quat::from_axis_angle(up, cc.azimuth)
            * glam::Quat::from_axis_angle(right, cc.altitude);
        let mut offset = orbit * (-heading * self.distance.value + up * cc.height);
        let min_above = (cc.height * 0.55).max(1.0);
        let radial = offset.dot(up);
        if radial < min_above {
            offset += up * (min_above - radial);
        }
        offset - self.lean.value * LEAN_SHIFT
    }

    fn finish(&mut self, input: &CamInput, up: glam::Vec3, heading: glam::Vec3, speed: f32) {
        if self.prev.is_none() || self.curr.is_none() || self.eye_offset.value == glam::Vec3::ZERO {
            self.eye_offset = Spring3::at(self.raw_offset(input.config, up, heading));
        }
        let pos = input.chassis.position;
        let p = self.shake_phase * 31.0;
        let shake = glam::Vec3::new(p.sin(), (p * 1.37).sin(), (p * 0.73).cos())
            * (self.shake * SHAKE_AMPLITUDE);
        let mut eye = pos + self.eye_offset.value + shake;
        let min_r = pos.length() + 0.6;
        if eye.length() < min_r {
            eye = eye.normalize_or_zero() * min_r;
        }
        let share =
            ((speed - speed_fx::FOV_SPEED_START) / speed_fx::FOV_SPEED_FULL).clamp(0.0, 1.0);
        let pose = CamPose {
            eye,
            target: pos + up * 0.6 + heading * LOOK_AHEAD * share,
            up: (up + self.lean.value).normalize_or_zero(),
            fov_kick: self.fov_kick,
        };
        self.prev = if self.curr.is_none() {
            Some(pose)
        } else {
            self.curr
        };
        self.curr = Some(pose);
    }

    pub fn sample(&self, alpha: f32) -> Option<CamPose> {
        let (a, b) = (self.prev?, self.curr?);
        let t = alpha.clamp(0.0, 1.0);
        Some(CamPose {
            eye: a.eye.lerp(b.eye, t),
            target: a.target.lerp(b.target, t),
            up: a.up.lerp(b.up, t).normalize_or_zero(),
            fov_kick: a.fov_kick + (b.fov_kick - a.fov_kick) * t,
        })
    }
}

fn tangent(v: glam::Vec3, up: glam::Vec3) -> glam::Vec3 {
    (v - up * v.dot(up)).normalize_or_zero()
}

/// Angle (rad) rotating `from` onto `to` around `axis`.
pub fn signed_angle(from: glam::Vec3, to: glam::Vec3, axis: glam::Vec3) -> f32 {
    from.cross(to).dot(axis).atan2(from.dot(to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_settles_without_overshoot() {
        let mut s = Spring::default();
        let mut peak = 0.0f32;
        for _ in 0..400 {
            s.step(1.0, 8.0, 0.008);
            peak = peak.max(s.value);
        }
        assert!((s.value - 1.0).abs() < 1e-3, "{}", s.value);
        assert!(peak <= 1.0 + 1e-5, "overshoot {peak}");
    }

    #[test]
    fn spring_is_step_size_independent() {
        let (mut a, mut b) = (Spring::default(), Spring::default());
        for _ in 0..100 {
            a.step(2.0, 6.0, 0.01);
        }
        for _ in 0..10 {
            b.step(2.0, 6.0, 0.1);
        }
        assert!(
            (a.value - b.value).abs() < 1e-4,
            "{} vs {}",
            a.value,
            b.value
        );
    }

    #[test]
    fn spring_filters_alternating_chatter() {
        let mut s = Spring::default();
        let mut worst = 0.0f32;
        for i in 0..500 {
            let target = if i % 2 == 0 { 0.05 } else { -0.05 };
            s.step(target, 6.0, 0.01);
            if i > 100 {
                worst = worst.max(s.value.abs());
            }
        }
        assert!(worst < 0.01, "chatter leaked: {worst}");
    }

    #[test]
    fn pose_blend_hits_endpoints_and_midpoint() {
        let a = Isometry {
            position: glam::Vec3::ZERO,
            orientation: glam::Quat::IDENTITY,
        };
        let b = Isometry {
            position: glam::Vec3::new(2.0, 0.0, 0.0),
            orientation: glam::Quat::from_rotation_y(0.4),
        };
        let mut track = PoseTrack::new(a.clone());
        assert!(!track.push(b.clone()));
        assert_eq!(track.sample(0.0).position, a.position);
        assert_eq!(track.sample(1.0).position, b.position);
        let mid = track.sample(0.5);
        assert!((mid.position.x - 1.0).abs() < 1e-6);
        let angle = mid.orientation.angle_between(glam::Quat::IDENTITY);
        assert!((angle - 0.2).abs() < 1e-4, "{angle}");
    }

    #[test]
    fn teleport_snaps_instead_of_blending() {
        let at = |x: f32| Isometry {
            position: glam::Vec3::new(x, 0.0, 0.0),
            orientation: glam::Quat::IDENTITY,
        };
        let mut track = PoseTrack::new(at(0.0));
        assert!(track.push(at(50.0)));
        assert_eq!(track.sample(0.0).position.x, 50.0);
    }

    #[test]
    fn flip_recovery_snaps_in_place() {
        let at = |angle: f32| Isometry {
            position: glam::Vec3::ZERO,
            orientation: glam::Quat::from_rotation_z(angle),
        };
        let mut track = PoseTrack::new(at(0.0));
        assert!(!track.push(at(0.1)));
        assert!(track.push(at(std::f32::consts::PI)));
        assert_eq!(
            track.sample(0.0).orientation,
            at(std::f32::consts::PI).orientation
        );
    }

    #[test]
    fn tilt_leans_away_from_acceleration() {
        let pose = Isometry {
            position: glam::Vec3::new(0.0, 100.0, 0.0),
            orientation: glam::Quat::IDENTITY,
        };
        let mut tilt = Tilt::default();
        for i in 0..200 {
            // Steady +X acceleration of 10 m/s².
            tilt.step(&pose, glam::Vec3::new(i as f32 * 0.08, 0.0, 0.0), 0.008);
        }
        let shell = tilt.apply(&pose, 1.0);
        let top = shell.orientation * glam::Vec3::Y;
        assert!(top.x < -0.01, "top should lean to -X, got {top}");
        assert!(top.angle_between(glam::Vec3::Y) <= MAX_TILT + 1e-4);
    }

    #[test]
    fn signed_angle_sign() {
        let up = glam::Vec3::Y;
        let a = signed_angle(glam::Vec3::Z, glam::Vec3::X, up);
        assert!((a - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
    }
}
