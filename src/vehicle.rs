use std::{f32::consts, mem, ops};

use crate::{boost_pad, config, planet};

pub const SPAWN_HOVER: f32 = 0.42;

#[derive(Clone)]
pub struct Wheel {
    pub object: blade_engine::ObjectHandle,
    spin_joint: blade_engine::JointHandle,
    suspender: Option<blade_engine::ObjectHandle>,
    steer_joint: Option<blade_engine::JointHandle>,
    /// Body-space X of the wheel. Negative is left.
    lateral: f32,
}

pub struct Vehicle {
    pub body_handle: blade_engine::ObjectHandle,
    /// (physics body, visual proxy) pairs, body first then wheels. Visuals ride
    /// on collider-less proxies so render code can interpolate and tilt them.
    pub visuals: Vec<(blade_engine::ObjectHandle, blade_engine::ObjectHandle)>,
    pub jump_impulse: f32,
    pub roll_impulse: f32,
    pub body_mass: f32,
    pub wheels: Vec<Wheel>,
    wheel_radius: f32,
    wheel_mass: f32,
    grip_scale: f32,
    stuck_time: f32,
    inverted_time: f32,
    prev_speed: f32,
    hopped: bool,
    recoil: f32,
    /// True after leaving the ribbon far enough to arm a re-acquire boost.
    was_off_ribbon: bool,
    /// Seconds remaining on the post-rejoin boost pulse.
    ribbon_boost: f32,
    /// Intensity of ribbon boost applied on the last [`Self::drive`] call.
    last_ribbon_boost: f32,
    /// Boost-pad trigger / thrust / cooldown state.
    pad_boost: boost_pad::PadBoost,
    /// Intensity of pad boost applied on the last [`Self::drive`] call.
    last_pad_boost: f32,
    /// Combined target-speed bonus fraction applied on the last drive call.
    last_speed_bonus: f32,
}

/// Visual / stance / drive-feel override so crafts (and AI sharing a kit) differ.
#[derive(Clone, Copy)]
pub struct Kit {
    pub body_model: &'static str,
    pub wheel_model: &'static str,
    pub tint: [f32; 4],
    pub half_track: f32,
    /// Wheel spin motor damping scale vs `vehicle.ron` `drive_factor`.
    pub drive_factor_scale: f32,
    /// Wheel spin motor max-force scale vs the baseline (240).
    pub motor_max_force_scale: f32,
    /// Multiplier on `vehicle.ron` `body_mass`.
    pub body_mass_scale: f32,
    /// Wheel collider friction scale vs `vehicle.ron`.
    pub wheel_friction_scale: f32,
    /// Lateral grip assist scale in [`Vehicle::drive`] (1.0 = baseline).
    pub grip_scale: f32,
    /// Override jump impulse; `None` keeps `vehicle.ron`.
    pub jump_impulse: Option<f32>,
}

/// Baseline wheel-spin motor max force when no kit overrides it.
pub const BASE_MOTOR_MAX_FORCE: f32 = 240.0;
/// Wheel spin target over the commanded speed. Rapier 0.36 wheel motors are
/// softer and settle below their target, so they aim a bit past it.
const WHEEL_OVERDRIVE: f32 = 1.2;

/// Lateral grip multiplier while firmly on the ribbon (`off_track <= 0`).
pub const RIBBON_GRIP_BONUS: f32 = 1.42;
/// How far past the verge counts as a real scrub (arms re-acquire boost).
pub const RIBBON_OFF_ARM_DISTANCE: f32 = 0.35;
/// Duration of the championship re-acquire boost pulse.
pub const RIBBON_REACQUIRE_SECS: f32 = 0.55;
/// Peak extra target-speed fraction during re-acquire (1.0 + this).
pub const RIBBON_REACQUIRE_SPEED_BONUS: f32 = 0.26;
/// Forward accel (m/s²) scale for the re-acquire impulse at peak intensity.
pub const RIBBON_REACQUIRE_ACCEL: f32 = 20.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Isometry {
    pub position: glam::Vec3,
    pub orientation: glam::Quat,
}

impl From<blade_engine::Transform> for Isometry {
    fn from(transform: blade_engine::Transform) -> Self {
        Self {
            position: transform.position.into(),
            orientation: transform.orientation.into(),
        }
    }
}

impl Isometry {
    pub fn inverse(&self) -> Self {
        let orientation = self.orientation.inverse();
        Self {
            position: orientation * -self.position,
            orientation,
        }
    }

    pub fn to_blade(&self) -> blade_engine::Transform {
        blade_engine::Transform {
            position: self.position.into(),
            orientation: self.orientation.into(),
        }
    }
}

impl ops::Mul<Isometry> for Isometry {
    type Output = Self;
    fn mul(self, other: Self) -> Self {
        Self {
            position: self.orientation * other.position + self.position,
            orientation: self.orientation * other.orientation,
        }
    }
}

pub fn spawn(
    engine: &mut blade_engine::Engine,
    veh_config: &config::Vehicle,
    pose: Isometry,
    kit: Option<Kit>,
    livery: Option<String>,
) -> Vehicle {
    let drive_factor = match kit {
        Some(kit) => veh_config.drive_factor * kit.drive_factor_scale,
        None => veh_config.drive_factor,
    };
    let motor_max_force = match kit {
        Some(kit) => BASE_MOTOR_MAX_FORCE * kit.motor_max_force_scale,
        None => BASE_MOTOR_MAX_FORCE,
    };
    let body_mass = match kit {
        Some(kit) => veh_config.body_mass * kit.body_mass_scale,
        None => veh_config.body_mass,
    };
    let grip_scale = kit.map(|kit| kit.grip_scale).unwrap_or(1.0);
    let jump_impulse = match kit {
        Some(Kit {
            jump_impulse: Some(impulse),
            ..
        }) => impulse,
        _ => veh_config.jump_impulse,
    };

    let mut body_visual = clone_visual(&veh_config.body.visual);
    let mut wheel_visual = clone_visual(&veh_config.wheel.visual);
    let mut body_collider = clone_collider(&veh_config.body.collider);
    let mut wheel_collider = clone_collider(&veh_config.wheel.collider);
    if let Some(kit) = kit {
        body_visual.model = kit.body_model.to_string();
        body_visual.pos = mint::Vector3 {
            x: 0.0,
            y: -0.05,
            z: 0.0,
        };
        // Kenney car-kit bodies already face +Z. race-future in vehicle.ron
        // uses a 180 yaw; applying that here made opponents drive backwards.
        body_visual.rot = mint::Vector3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        wheel_visual.model = kit.wheel_model.to_string();
        wheel_collider.friction *= kit.wheel_friction_scale;
        body_collider.friction *= kit.wheel_friction_scale;
    }
    // A team racer body replaces the stock body visual in the physics body
    // frame and carries its own colors, so the kit tint is dropped. Visual only.
    let tint = kit.map(|kit| kit.tint).filter(|_| livery.is_none());
    if let Some(model) = livery {
        body_visual.model = model;
        body_visual.pos = mint::Vector3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        body_visual.rot = mint::Vector3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        body_visual.scale = 1.0;
    }
    let body_visuals = vec![body_visual];
    let body_config = blade_engine::config::Object {
        name: "vehicle/body".to_string(),
        visuals: Vec::new(),
        colliders: vec![body_collider],
        additional_mass: None,
    };
    let body_handle = engine.add_object(
        &body_config,
        pose.to_blade(),
        blade_engine::DynamicInput::Full,
    );
    engine.set_ccd_enabled(body_handle, true);
    let body_proxy = add_visual_proxy(engine, "vehicle/body-visual", body_visuals, &pose);
    if let Some(tint) = tint {
        engine.set_color_tint(body_proxy, tint);
    }

    let wheel_radius = shape_radius(&wheel_collider.shape).unwrap_or(0.28);
    let mut vehicle = Vehicle {
        body_handle,
        visuals: vec![(body_handle, body_proxy)],
        jump_impulse,
        roll_impulse: veh_config.roll_impulse,
        body_mass,
        wheels: Vec::new(),
        wheel_radius,
        wheel_mass: 8.0,
        grip_scale,
        stuck_time: 0.0,
        inverted_time: 0.0,
        prev_speed: 0.0,
        hopped: false,
        recoil: 0.0,
        was_off_ribbon: false,
        ribbon_boost: 0.0,
        last_ribbon_boost: 0.0,
        pad_boost: boost_pad::PadBoost::default(),
        last_pad_boost: 0.0,
        last_speed_bonus: 0.0,
    };
    let wheel_config = blade_engine::config::Object {
        name: "vehicle/wheel".to_string(),
        visuals: Vec::new(),
        colliders: vec![wheel_collider],
        additional_mass: None,
    };
    let suspender_config = blade_engine::config::Object {
        name: "vehicle/suspender".to_string(),
        visuals: vec![],
        colliders: vec![],
        additional_mass: Some(clone_additional_mass(&veh_config.suspender)),
    };

    let spawn_pos = pose.position;
    let spawn_rot = pose.orientation;
    for axle in veh_config.axles.iter() {
        let wheel_xs: Vec<f32> = match kit {
            Some(kit) => axle
                .x_wheels
                .iter()
                .map(|x| x.signum() * kit.half_track)
                .collect(),
            None => axle.x_wheels.clone(),
        };
        for &wheel_x in wheel_xs.iter() {
            let local = glam::Vec3::new(wheel_x, axle.y, axle.z);
            let offset = spawn_rot * local;
            let flip = if wheel_x > 0.0 {
                glam::Quat::from_rotation_y(consts::PI)
            } else {
                glam::Quat::IDENTITY
            };
            let wheel_rot = spawn_rot * flip;
            let wheel_handle = engine.add_object(
                &wheel_config,
                blade_engine::Transform {
                    position: (spawn_pos + offset).into(),
                    orientation: wheel_rot.into(),
                },
                blade_engine::DynamicInput::Full,
            );
            let wheel_pose = Isometry {
                position: spawn_pos + offset,
                orientation: wheel_rot,
            };
            let wheel_proxy = add_visual_proxy(
                engine,
                "vehicle/wheel-visual",
                vec![clone_visual(&wheel_visual)],
                &wheel_pose,
            );
            vehicle.visuals.push((wheel_handle, wheel_proxy));

            let wheel_angular_freedoms = mint::Vector3 {
                x: Some(blade_engine::FreedomAxis {
                    limits: None,
                    motor: Some(blade_engine::config::Motor {
                        stiffness: 0.0,
                        damping: drive_factor,
                        max_force: motor_max_force,
                    }),
                }),
                y: None,
                z: None,
            };

            let max_steer = axle.max_steering_angle.to_radians();
            let has_steer = max_steer > 0.0;
            let has_suspension = axle.max_suspension_offset > 0.0;
            let suspender_handle = engine.add_object(
                &suspender_config,
                blade_engine::Transform {
                    position: (spawn_pos + offset).into(),
                    orientation: spawn_rot.into(),
                },
                blade_engine::DynamicInput::Full,
            );

            let suspension_joint = engine.add_joint(
                vehicle.body_handle,
                suspender_handle,
                blade_engine::JointDesc {
                    parent_anchor: blade_engine::Transform {
                        position: local.into(),
                        ..Default::default()
                    },
                    linear: mint::Vector3 {
                        x: None,
                        y: if has_suspension {
                            Some(blade_engine::FreedomAxis {
                                limits: Some(0.0..axle.max_suspension_offset),
                                motor: Some(axle.suspension),
                            })
                        } else {
                            None
                        },
                        z: None,
                    },
                    angular: mint::Vector3 {
                        x: None,
                        y: if has_steer {
                            Some(blade_engine::FreedomAxis {
                                limits: Some(-max_steer..max_steer),
                                motor: Some(axle.steering),
                            })
                        } else {
                            None
                        },
                        z: None,
                    },
                    ..Default::default()
                },
            );

            let spin_joint = engine.add_joint(
                suspender_handle,
                wheel_handle,
                blade_engine::JointDesc {
                    child_anchor: blade_engine::Transform {
                        orientation: flip.into(),
                        ..Default::default()
                    },
                    angular: wheel_angular_freedoms,
                    ..Default::default()
                },
            );

            // Contact filter: wheels must not collide with the chassis they hang from.
            let _ = engine.add_joint(
                vehicle.body_handle,
                wheel_handle,
                blade_engine::JointDesc {
                    linear: blade_engine::FreedomAxis::ALL_FREE,
                    angular: blade_engine::FreedomAxis::ALL_FREE,
                    ..Default::default()
                },
            );

            vehicle.wheels.push(Wheel {
                object: wheel_handle,
                spin_joint,
                suspender: Some(suspender_handle),
                steer_joint: if has_steer {
                    Some(suspension_joint)
                } else {
                    None
                },
                lateral: wheel_x,
            });
        }
    }

    vehicle
}

/// A static, collider-less object carrying visuals; posed every frame by
/// [`crate::feel`] and invisible to the simulation.
fn add_visual_proxy(
    engine: &mut blade_engine::Engine,
    name: &str,
    visuals: Vec<blade_engine::config::Visual>,
    pose: &Isometry,
) -> blade_engine::ObjectHandle {
    let object = blade_engine::config::Object {
        name: name.to_string(),
        visuals,
        colliders: Vec::new(),
        additional_mass: None,
    };
    engine.add_object(&object, pose.to_blade(), blade_engine::DynamicInput::Empty)
}

/// 1 when the wheels should track straight, 0 at/above a small steer deadzone.
fn straight_line_hold(steering_angle: f32) -> f32 {
    let deadzone = 0.04;
    let t = (steering_angle.abs() / deadzone).min(1.0);
    1.0 - t * t
}

/// Extra lateral grip while on the ribbon; kits still scale via `grip_scale`.
pub fn ribbon_grip_factor(off_track: f32) -> f32 {
    if off_track <= 0.0 {
        RIBBON_GRIP_BONUS
    } else {
        1.0
    }
}

/// Tick re-acquire boost state. Returns intensity in [0, 1] for this frame.
pub fn tick_ribbon_reacquire(was_off: &mut bool, boost: &mut f32, off_track: f32, dt: f32) -> f32 {
    if off_track > RIBBON_OFF_ARM_DISTANCE {
        *was_off = true;
    }
    if off_track <= 0.0 && *was_off {
        *boost = RIBBON_REACQUIRE_SECS;
        *was_off = false;
    }
    if *boost > 0.0 {
        let intensity = (*boost / RIBBON_REACQUIRE_SECS).clamp(0.0, 1.0);
        *boost = (*boost - dt).max(0.0);
        intensity
    } else {
        0.0
    }
}

impl Vehicle {
    pub fn drive(
        &mut self,
        engine: &mut blade_engine::Engine,
        target_speed: f32,
        steering_angle: f32,
        off_track: f32,
        pads: &[boost_pad::Pad],
        dt: f32,
    ) {
        let mut target_speed = target_speed;
        if self.recoil > 0.0 {
            let damp = (self.recoil / 0.5).clamp(0.0, 1.0);
            self.recoil = (self.recoil - dt).max(0.0);
            target_speed *= 1.0 - 0.75 * damp;
        }
        let boost = tick_ribbon_reacquire(
            &mut self.was_off_ribbon,
            &mut self.ribbon_boost,
            off_track,
            dt,
        );
        self.last_ribbon_boost = boost;
        engine.wake_up(self.body_handle);
        let pose = self.pose(engine);
        let pad = self.pad_boost.tick(pads, pose.position, dt);
        self.last_pad_boost = pad;
        // Championship recovery (scrub→rejoin) and ribbon pads stack, capped.
        let (speed_bonus, boost_accel) = boost_pad::combine(
            boost,
            pad,
            RIBBON_REACQUIRE_SPEED_BONUS,
            RIBBON_REACQUIRE_ACCEL,
        );
        self.last_speed_bonus = speed_bonus;
        if target_speed > 0.0 {
            target_speed *= 1.0 + speed_bonus;
        }
        let up = pose.position.normalize_or_zero();
        let forward = (pose.orientation * glam::Vec3::Z).reject_from(up);
        let forward = forward.normalize_or_zero();
        let (linear, angular) = engine.get_velocity(self.body_handle);
        let linear = glam::Vec3::from(linear);
        let angular = glam::Vec3::from(angular);
        let forward_speed = linear.dot(forward);
        let yaw_rate = angular.dot(up);
        // Bicycle-model yaw for a 1.5m wheelbase. The wheel motors supply most of
        // the motion; this is a contact assist so high-speed steering still bites
        // on a sphere where the tire patch is tiny.
        let wheelbase = 1.5;
        let hold = straight_line_hold(steering_angle);
        let steer_for_yaw = steering_angle * (1.0 - hold);
        let desired_yaw = forward_speed * steer_for_yaw / wheelbase;
        // Hands-off: spin inside/outside wheels against measured yaw so a
        // locked axle on the sphere cannot inject a heading change.
        let wheel_yaw = desired_yaw - yaw_rate * 1.2 * hold;
        for wheel in self.wheels.iter() {
            let wheel_speed = target_speed * WHEEL_OVERDRIVE + wheel_yaw * wheel.lateral;
            engine.set_joint_motor(
                wheel.spin_joint,
                blade_engine::JointAxis::AngularX,
                0.0,
                wheel_omega(wheel_speed, self.wheel_radius),
            );
            if let Some(handle) = wheel.steer_joint {
                engine.set_joint_motor(
                    handle,
                    blade_engine::JointAxis::AngularY,
                    steer_for_yaw,
                    0.0,
                );
            }
        }

        let step = dt.min(0.05);
        if forward.length_squared() > 1e-5 {
            // Hands-off: damp yaw and sideslip instead of P-tracking a
            // bicycle yaw of zero, which weaves after bumps.
            let yaw_error = desired_yaw - yaw_rate;
            let yaw_damp = -yaw_rate * 7.5 * hold;
            // A bit more bite while turning so the sphere's tiny tire patch
            // can still follow the ribbon's latitude changes.
            let yaw_turn = yaw_error * 1.45 * (1.0 - hold);
            engine.apply_angular_impulse(
                self.body_handle,
                (up * (yaw_damp + yaw_turn) * self.body_mass * step).into(),
            );
            let lateral = linear - forward * forward_speed - up * linear.dot(up);
            // Hands-off uses strong sideslip kill; while steered keep a milder
            // grip so the car does not skate off the outside of a bend. On-ribbon
            // multiplies traction so the craft feels planted on the racing line.
            let grip = (2.4 + 4.2 * hold) * self.grip_scale * ribbon_grip_factor(off_track);
            if grip > 0.0 && lateral.length_squared() > 1e-6 {
                engine.apply_linear_impulse(
                    self.body_handle,
                    (-lateral * self.body_mass * grip * step).into(),
                );
            }
            if boost_accel > 0.0 {
                // Thrust through the chassis rigid body: m·a·dt along heading.
                let shove = forward * self.body_mass * boost_accel * step;
                engine.apply_linear_impulse(self.body_handle, shove.into());
            }
        }

        // If the tires have lost the ground (beached on a rock, hung on a lip),
        // the spin motors cannot recover. A small chassis shove unsticks without
        // replacing ordinary wheel drive.
        if forward.length_squared() > 1e-5 && target_speed.abs() > 2.0 && forward_speed.abs() < 0.9
        {
            let shove = forward * target_speed.signum() * self.body_mass * 7.0 * step;
            engine.apply_linear_impulse(self.body_handle, shove.into());
        }
    }

    pub fn ribbon_boost_intensity(&self) -> f32 {
        self.last_ribbon_boost
    }

    pub fn pad_boost_intensity(&self) -> f32 {
        self.last_pad_boost
    }

    /// Strongest live boost (pad or scrub→rejoin), for camera / HUD FX.
    pub fn boost_intensity(&self) -> f32 {
        self.last_pad_boost.max(self.last_ribbon_boost)
    }

    /// Target-speed bonus fraction applied on the last drive call.
    pub fn speed_bonus(&self) -> f32 {
        self.last_speed_bonus
    }

    pub fn pad_hits(&self) -> u32 {
        self.pad_boost.hits()
    }

    /// Fresh race: clear pad thrust, cooldown and hit count.
    pub fn reset_boost_stats(&mut self) {
        self.pad_boost.reset();
    }

    pub fn apply_gravity(&self, engine: &mut blade_engine::Engine, gravity: f32, dt: f32) {
        self.apply_radial_impulse(engine, self.body_handle, self.body_mass, gravity, dt);
        for wheel in self.wheels.iter() {
            self.apply_radial_impulse(engine, wheel.object, self.wheel_mass, gravity, dt);
        }
    }

    /// Keep the chassis from settling inverted on a sphere. Yaw is left to
    /// the driver; pitch/roll track the changing radial up as we drive.
    pub fn apply_stability(&self, engine: &mut blade_engine::Engine, dt: f32) {
        let pose = self.pose(engine);
        let radial_up = pose.position.normalize_or_zero();
        let body_up = pose.orientation * glam::Vec3::Y;
        if radial_up.length_squared() < 1e-6 {
            return;
        }

        let (linear, angular) = engine.get_velocity(self.body_handle);
        let linear = glam::Vec3::from(linear);
        let angular = glam::Vec3::from(angular);
        let radius = pose.position.length().max(1.0);
        // Angular velocity that tracks radial-up as we drive around the sphere.
        let geodesic = radial_up.cross(linear) / radius;
        let yaw = radial_up * angular.dot(radial_up);
        let roll_pitch = angular - yaw;
        let roll_pitch_error = roll_pitch - geodesic;
        let error_axis = body_up.cross(radial_up);
        let upright = body_up.dot(radial_up);
        let correction_axis = if error_axis.length_squared() < 1e-5 && upright < 0.0 {
            pose.orientation * glam::Vec3::Z
        } else {
            error_axis
        };
        let strength = if upright < 0.15 {
            18.0
        } else if upright < 0.55 {
            9.0
        } else {
            4.5
        };
        let impulse =
            (correction_axis * strength - roll_pitch_error * 3.4) * self.body_mass * dt.min(0.05);
        engine.apply_angular_impulse(self.body_handle, impulse.into());
    }

    fn apply_radial_impulse(
        &self,
        engine: &mut blade_engine::Engine,
        handle: blade_engine::ObjectHandle,
        mass: f32,
        gravity: f32,
        dt: f32,
    ) {
        let pos = glam::Vec3::from(engine.get_object_position(handle));
        let dir = -pos.normalize_or_zero();
        if dir.length_squared() < 1e-6 {
            return;
        }
        engine.wake_up(handle);
        engine.apply_linear_impulse(handle, (dir * mass * gravity * dt).into());
    }

    pub fn teleport(&mut self, engine: &mut blade_engine::Engine, pose: &Isometry) {
        let old = Isometry::from(
            engine.get_object_transform(self.body_handle, blade_engine::Prediction::LastKnown),
        );
        engine.teleport_object(self.body_handle, pose.to_blade());
        let relative = pose.clone() * old.inverse();
        let wheels = mem::take(&mut self.wheels);
        for wheel in wheels.iter() {
            if let Some(suspender) = wheel.suspender {
                teleport_relative(engine, suspender, &relative);
            }
            teleport_relative(engine, wheel.object, &relative);
        }
        self.wheels = wheels;
        self.stuck_time = 0.0;
        self.inverted_time = 0.0;
        self.prev_speed = 0.0;
        self.hopped = false;
        self.recoil = 0.0;
        self.was_off_ribbon = false;
        self.ribbon_boost = 0.0;
        self.last_ribbon_boost = 0.0;
        self.pad_boost.cancel();
        self.last_pad_boost = 0.0;
        self.last_speed_bonus = 0.0;
        let up = pose.position.normalize_or_zero();
        let fwd = (pose.orientation * glam::Vec3::Z).reject_from(up);
        if fwd.length_squared() > 1e-5 {
            engine.apply_linear_impulse(
                self.body_handle,
                (fwd.normalize() * self.body_mass * 10.0).into(),
            );
        }
    }

    pub fn despawn(&self, engine: &mut blade_engine::Engine) {
        for wheel in self.wheels.iter() {
            engine.remove_object(wheel.object);
            if let Some(suspender) = wheel.suspender {
                engine.remove_object(suspender);
            }
        }
        engine.remove_object(self.body_handle);
        for &(_, proxy) in self.visuals.iter() {
            engine.remove_object(proxy);
        }
    }

    pub fn wheel_radius(&self) -> f32 {
        self.wheel_radius
    }

    pub fn register_bump(&mut self) {
        self.recoil = self.recoil.max(0.5);
    }

    pub fn is_recoiling(&self) -> bool {
        self.recoil > 0.0
    }

    pub fn recoil_time(&self) -> f32 {
        self.recoil
    }

    pub fn bump_handles(&self) -> impl Iterator<Item = blade_engine::ObjectHandle> + '_ {
        std::iter::once(self.body_handle).chain(self.wheels.iter().map(|wheel| wheel.object))
    }

    pub fn pose(&self, engine: &blade_engine::Engine) -> Isometry {
        engine
            .get_object_transform(
                self.body_handle,
                blade_engine::Prediction::IntegrateVelocityAndForces,
            )
            .into()
    }

    pub fn motion(
        &self,
        engine: &blade_engine::Engine,
    ) -> (Isometry, glam::Vec3, glam::Vec3, f32, f32) {
        let pose = self.pose(engine);
        let (linear, angular) = engine.get_velocity(self.body_handle);
        let linear = glam::Vec3::from(linear);
        let angular = glam::Vec3::from(angular);
        let up = pose.position.normalize_or_zero();
        let forward = (pose.orientation * glam::Vec3::Z).reject_from(up);
        let forward = forward.normalize_or_zero();
        let right = up.cross(forward).normalize_or_zero();
        (
            pose,
            linear,
            angular,
            linear.dot(forward),
            linear.dot(right),
        )
    }

    /// Lift, reorient, and nudge toward the road when the car is inverted or wedged.
    pub fn recover_if_needed(
        &mut self,
        engine: &mut blade_engine::Engine,
        track: &[planet::TrackSample],
        track_width: f32,
        hover: f32,
        powered: bool,
        dt: f32,
    ) -> bool {
        let pose = self.pose(engine);
        let (linear, _) = engine.get_velocity(self.body_handle);
        let speed = glam::Vec3::from(linear).length();
        let up = pose.position.normalize_or_zero();
        let upright = (pose.orientation * glam::Vec3::Y).dot(up);
        let query = planet::query_track(pose.position, track);
        let off = planet::off_track_distance(&query, track_width);

        if upright < 0.2 {
            self.inverted_time += dt.min(0.1);
        } else {
            self.inverted_time = 0.0;
        }
        let impact = self.prev_speed > 7.0 && speed < 1.8;
        let wedged = speed < 1.3 && (off > 0.4 || upright < 0.55);
        let spinning_tires = powered && speed < 0.45;
        if wedged || spinning_tires || impact {
            let gain = if impact { 3.0 } else { 1.0 };
            self.stuck_time += dt.min(0.1) * gain;
        } else {
            self.stuck_time = 0.0;
            self.hopped = false;
        }
        self.prev_speed = speed;

        if !self.hopped && self.stuck_time > 0.28 {
            // A radial hop plus a shove along heading usually clears a lip
            // without the full reorient. Teleport is the fallback.
            self.hopped = true;
            let fwd = (pose.orientation * glam::Vec3::Z).reject_from(up);
            let fwd = fwd.normalize_or_zero();
            let hop = up * self.body_mass * 9.0 + fwd * self.body_mass * 11.0;
            engine.apply_linear_impulse(self.body_handle, hop.into());
            engine.wake_up(self.body_handle);
        }

        let should_recover = self.inverted_time > 0.7 || self.stuck_time > 1.05;
        if !should_recover {
            return false;
        }
        let recovered = recovery_pose(&pose, &query, hover, off > 0.5);
        self.teleport(engine, &recovered);
        true
    }

    pub fn spawn_pose(track: &[planet::TrackSample], hover: f32) -> Isometry {
        Self::spawn_pose_at(track, 0, hover, 0.0)
    }

    pub fn spawn_pose_at(
        track: &[planet::TrackSample],
        index: usize,
        hover: f32,
        lateral_offset: f32,
    ) -> Isometry {
        let index = index % track.len();
        let start = track[index];
        let next = track[(index + 1) % track.len()];
        let normal = start.normal;
        let tangent = (next.position - start.position).normalize_or_zero();
        let side = normal.cross(tangent).normalize_or_zero();
        Isometry {
            position: start.position + normal * hover + side * lateral_offset,
            orientation: planet::surface_quat(normal, tangent),
        }
    }
}

fn teleport_relative(
    engine: &mut blade_engine::Engine,
    handle: blade_engine::ObjectHandle,
    relative: &Isometry,
) {
    let prev =
        Isometry::from(engine.get_object_transform(handle, blade_engine::Prediction::LastKnown));
    engine.teleport_object(handle, (relative.clone() * prev).to_blade());
}

pub fn wheel_omega(speed: f32, radius: f32) -> f32 {
    speed / radius.max(1e-3)
}

pub fn recovery_pose(
    pose: &Isometry,
    query: &planet::TrackQuery,
    hover: f32,
    toward_track: bool,
) -> Isometry {
    let up = query.sample.normal.normalize_or_zero();
    let up = if up.length_squared() < 1e-6 {
        pose.position.normalize_or_zero()
    } else {
        up
    };
    let fwd = (pose.orientation * glam::Vec3::Z).reject_from(up);
    let fwd = if fwd.length_squared() < 1e-5 {
        query.tangent.reject_from(up)
    } else {
        fwd
    };
    let buried = (0.35 - query.radial_error).max(0.0);
    let mut position = pose.position + up * (hover.max(0.7) + buried);
    if toward_track {
        position -= query.side * query.lateral.signum() * query.lateral.abs().min(3.2);
        position += up * 0.25;
    }
    Isometry {
        position,
        orientation: planet::surface_quat(up, fwd),
    }
}

pub fn shape_radius(shape: &blade_engine::config::Shape) -> Option<f32> {
    match *shape {
        blade_engine::config::Shape::Ball { radius } => Some(radius),
        blade_engine::config::Shape::Cylinder { radius, .. } => Some(radius),
        _ => None,
    }
}

fn clone_visual(src: &blade_engine::config::Visual) -> blade_engine::config::Visual {
    blade_engine::config::Visual {
        model: src.model.clone(),
        front_face: match src.front_face {
            blade_engine::config::FrontFace::Cw => blade_engine::config::FrontFace::Cw,
            blade_engine::config::FrontFace::Ccw => blade_engine::config::FrontFace::Ccw,
        },
        pos: src.pos,
        rot: src.rot,
        scale: src.scale,
    }
}

fn clone_collider(src: &blade_engine::config::Collider) -> blade_engine::config::Collider {
    blade_engine::config::Collider {
        density: src.density,
        shape: clone_shape(&src.shape),
        friction: src.friction,
        restitution: src.restitution,
        pos: src.pos,
        rot: src.rot,
    }
}

fn clone_additional_mass(
    src: &blade_engine::config::AdditionalMass,
) -> blade_engine::config::AdditionalMass {
    blade_engine::config::AdditionalMass {
        density: src.density,
        shape: clone_shape(&src.shape),
    }
}

fn clone_shape(src: &blade_engine::config::Shape) -> blade_engine::config::Shape {
    match *src {
        blade_engine::config::Shape::Ball { radius } => {
            blade_engine::config::Shape::Ball { radius }
        }
        blade_engine::config::Shape::Cylinder {
            half_height,
            radius,
        } => blade_engine::config::Shape::Cylinder {
            half_height,
            radius,
        },
        blade_engine::config::Shape::Cuboid { half } => {
            blade_engine::config::Shape::Cuboid { half }
        }
        blade_engine::config::Shape::ConvexHull {
            ref points,
            border_radius,
        } => blade_engine::config::Shape::ConvexHull {
            points: points.clone(),
            border_radius,
        },
        blade_engine::config::Shape::TriMesh {
            ref model,
            convex,
            border_radius,
        } => blade_engine::config::Shape::TriMesh {
            model: model.clone(),
            convex,
            border_radius,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_omega_matches_target_speed() {
        assert!((wheel_omega(28.0, 0.28) - 100.0).abs() < 1e-4);
    }

    #[test]
    fn straight_line_hold_is_full_when_centered() {
        assert_eq!(straight_line_hold(0.0), 1.0);
        assert!(straight_line_hold(0.01) > 0.9);
        assert_eq!(straight_line_hold(0.04), 0.0);
        assert_eq!(straight_line_hold(-0.5), 0.0);
    }

    #[test]
    fn recovery_pose_stands_up_and_leans_toward_the_road() {
        let pose = Isometry {
            position: glam::Vec3::new(4.0, 80.0, 0.0),
            orientation: glam::Quat::from_rotation_x(consts::PI),
        };
        let query = planet::TrackQuery {
            index: 0,
            sample: planet::TrackSample {
                position: glam::Vec3::new(0.0, 80.0, 0.0),
                tangent: glam::Vec3::Z,
                normal: glam::Vec3::Y,
            },
            tangent: glam::Vec3::Z,
            side: glam::Vec3::X,
            lateral: 4.0,
            radial_error: -0.2,
        };
        let recovered = recovery_pose(&pose, &query, 1.2, true);
        let up = recovered.position.normalize();
        assert!((recovered.orientation * glam::Vec3::Y).dot(up) > 0.95);
        assert!(recovered.position.x.abs() < pose.position.x.abs());
        assert!(recovered.position.y > pose.position.y);
    }

    #[test]
    fn ribbon_grip_is_stickier_on_track() {
        assert!((ribbon_grip_factor(-1.0) - RIBBON_GRIP_BONUS).abs() < 1e-6);
        assert!((ribbon_grip_factor(0.0) - RIBBON_GRIP_BONUS).abs() < 1e-6);
        assert_eq!(ribbon_grip_factor(0.5), 1.0);
        assert!(ribbon_grip_factor(-0.1) > ribbon_grip_factor(2.0));
    }

    #[test]
    fn scrub_then_rejoin_fires_boost_pulse() {
        let mut was_off = false;
        let mut boost = 0.0;
        // Edge kiss does not arm.
        assert_eq!(
            tick_ribbon_reacquire(&mut was_off, &mut boost, 0.1, 0.05),
            0.0
        );
        assert!(!was_off);
        // Deep scrub arms.
        assert_eq!(
            tick_ribbon_reacquire(&mut was_off, &mut boost, 1.2, 0.05),
            0.0
        );
        assert!(was_off);
        // Rejoin starts the pulse at full intensity.
        let first = tick_ribbon_reacquire(&mut was_off, &mut boost, -0.2, 0.05);
        assert!((first - 1.0).abs() < 1e-5);
        assert!(!was_off);
        assert!(boost > 0.0);
        // Subsequent ticks decay.
        let second = tick_ribbon_reacquire(&mut was_off, &mut boost, -0.2, 0.1);
        assert!(second > 0.0 && second < first);
    }
}
