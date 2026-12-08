//! Arcade flight models for helicopters and jets, plus the `Fly` and `Sail` systems.
//!
//! The helicopter model tilts the body toward the cyclic and points rotor thrust along the
//! body's up axis, so pushing the nose down trades lift for forward acceleration, as in
//! the real thing. Thrust is compensated for tilt so a centred collective holds altitude;
//! drag caps the speed. The player's gunship adds two arcade aids: an extra push along its
//! lean, and a brake when it leans against its motion, so it stops and reverses in a
//! second or two instead of coasting. Jets fly at their throttle-set airspeed along their nose and turn by
//! banking.

use glam::Vec3;

use crate::sim::battlefield::{BattlefieldState, DT};
use crate::sim::components::{
    BodyData, BrainData, HullData, Mode, MotionData, PilotData, PoseData, UnitKind,
};
use crate::sim::controls::Controls;
use crate::sim::ecs::{ApplyFlySystem, ApplySailSystem, BodyComponent, BrainComponent, FlySystem};
use crate::sim::ecs::{HullComponent, MotionComponent, PilotComponent, PoseComponent, SailSystem};
use crate::terrain::Terrain;

/// Gravity in metres per second squared.
pub const GRAVITY: f32 = 9.81;

/// Highest altitude above sea level any aircraft may climb to.
pub const CEILING: f32 = 900.0;

/// Clearance between a helicopter's origin and its skids, in metres.
pub const SKID_HEIGHT: f32 = 1.6;

/// Handling numbers for one helicopter type.
#[derive(Debug, Clone, Copy)]
pub struct Rotorcraft {
    /// Largest nose-down / nose-up angle the cyclic commands, in radians.
    pub max_pitch: f32,
    /// Largest bank angle the cyclic commands, in radians.
    pub max_roll: f32,
    /// How fast the body follows the cyclic, per second.
    pub agility: f32,
    /// Pedal yaw rate at full deflection, radians per second.
    pub yaw_rate: f32,
    /// Extra lift at full collective, as a fraction of gravity.
    pub climb: f32,
    /// Horizontal drag coefficient (per second).
    pub drag: f32,
    /// Vertical drag coefficient (per second); damps climbs and sinks.
    pub vertical_drag: f32,
    /// How fast the collective follows its control, per second.
    pub spool: f32,
    /// Arcade push along the body's lean, in m/s² per unit of lean; zero for realism.
    pub assist: f32,
    /// Extra horizontal drag (per second) while the body leans against its motion; zero
    /// for realism.
    pub brake: f32,
}

/// The player's nimble gunship.
pub const GUNSHIP: Rotorcraft = Rotorcraft {
    max_pitch: 0.45,
    max_roll: 0.55,
    agility: 6.0,
    yaw_rate: 2.2,
    climb: 1.4,
    drag: 0.17,
    vertical_drag: 0.75,
    spool: 9.0,
    assist: 12.0,
    brake: 1.2,
};

/// The heavier enemy assault helicopter.
pub const HIND: Rotorcraft = Rotorcraft {
    max_pitch: 0.36,
    max_roll: 0.45,
    agility: 2.2,
    yaw_rate: 1.0,
    climb: 0.8,
    drag: 0.1,
    vertical_drag: 0.7,
    spool: 4.0,
    assist: 0.0,
    brake: 0.0,
};

/// Advances a helicopter by one tick of `dt` seconds under `controls`.
pub fn fly_rotorcraft(
    model: &Rotorcraft,
    state: (&mut PoseData, &mut MotionData, &mut PilotData),
    controls: &Controls,
    terrain: &Terrain,
    dt: f32,
) {
    let (pose, motion, pilot) = state;
    let c = controls.sanitized();
    steer_body(model, pose, &c, pilot.landed, dt);
    pilot.collective += (c.collective - pilot.collective) * (model.spool * dt).min(1.0);
    pilot.rotor = (pilot.rotor + dt * 38.0) % std::f32::consts::TAU;
    motion.vel += rotor_acceleration(model, pose, motion.vel, pilot.collective) * dt;
    pose.pos += motion.vel * dt;
    settle_on_ground(pose, motion, pilot, terrain, SKID_HEIGHT);
}

/// Eases attitude toward the cyclic and applies the pedals. On the ground the body levels
/// and only yaws.
fn steer_body(model: &Rotorcraft, pose: &mut PoseData, c: &Controls, landed: bool, dt: f32) {
    let follow = (model.agility * dt).min(1.0);
    let (target_pitch, target_roll) = if landed && c.collective <= 0.1 {
        (0.0, 0.0)
    } else {
        (-c.pitch * model.max_pitch, -c.roll * model.max_roll)
    };
    pose.pitch += (target_pitch - pose.pitch) * follow;
    pose.roll += (target_roll - pose.roll) * follow;
    // Pedals turn, and banking adds a coordinated turn the way the real cyclic does.
    pose.yaw -= (c.yaw * model.yaw_rate - pose.roll * 0.9) * dt;
}

/// Net acceleration from rotor thrust, gravity and drag.
fn rotor_acceleration(model: &Rotorcraft, pose: &PoseData, vel: Vec3, collective: f32) -> Vec3 {
    let up = pose.up();
    // Dividing by the up vector's vertical part keeps altitude while tilted at neutral
    // collective; the clamp stops it exploding near 90 degrees of bank.
    let tilt_compensation = 1.0 / up.y.max(0.5);
    let mut thrust = GRAVITY * (1.0 + collective * model.climb) * tilt_compensation;
    if pose.pos.y > CEILING {
        thrust *= 0.6;
    }

    let drag = Vec3::new(
        vel.x * model.drag,
        vel.y * model.vertical_drag,
        vel.z * model.drag,
    );

    up * thrust - Vec3::Y * GRAVITY - drag + arcade_aids(model, up, vel)
}

/// The arcade push along the lean (`up`'s horizontal part) and the brake against motion
/// that the lean opposes.
fn arcade_aids(model: &Rotorcraft, up: Vec3, vel: Vec3) -> Vec3 {
    let lean = Vec3::new(up.x, 0.0, up.z);
    let flat = Vec3::new(vel.x, 0.0, vel.z);
    let against = -lean.normalize_or_zero().dot(flat.normalize_or_zero());
    lean * model.assist - flat * model.brake * against.max(0.0)
}

/// Keeps an aircraft above the surface (ground or sea), recording the landing and the
/// impact speed for crash damage.
fn settle_on_ground(
    pose: &mut PoseData,
    motion: &mut MotionData,
    pilot: &mut PilotData,
    terrain: &Terrain,
    clearance: f32,
) {
    let floor = terrain.surface(pose.pos.x, pose.pos.z) + clearance;
    if pose.pos.y > floor {
        pilot.landed = false;
        pilot.impact = 0.0;
        return;
    }

    pilot.impact = if pilot.landed {
        0.0
    } else {
        (-motion.vel.y).max(0.0) + motion.vel.length() * 0.3
    };
    pilot.landed = true;
    pose.pos.y = floor;
    motion.vel.y = motion.vel.y.max(0.0);
    // Skid friction.
    motion.vel.x *= 0.9;
    motion.vel.z *= 0.9;
}

/// Advances a jet: constant-energy arcade flight with banked turns.
pub fn fly_jet(
    state: (&mut PoseData, &mut MotionData, &mut PilotData),
    controls: &Controls,
    terrain: &Terrain,
    dt: f32,
) {
    let (pose, motion, pilot) = state;
    let c = controls.sanitized();
    pilot.collective += (c.collective - pilot.collective) * (1.5 * dt).min(1.0);
    let speed = 120.0 + 60.0 * pilot.collective;
    pose.roll += (-c.roll * 1.1 - pose.roll) * (2.5 * dt).min(1.0);
    pose.pitch = (pose.pitch - c.pitch * 0.9 * dt).clamp(-0.8, 0.8);
    pose.yaw += pose.roll.sin() * 0.9 * dt;
    motion.vel = pose.forward() * speed;
    pose.pos += motion.vel * dt;
    let floor = terrain.surface(pose.pos.x, pose.pos.z) + 4.0;
    pilot.landed = pose.pos.y < floor;
    pose.pos.y = pose.pos.y.clamp(floor, CEILING + 200.0);
}

/// A wrecked aircraft: no lift, a slow spin, and a fall until it hits the ground.
fn fall(pose: &mut PoseData, motion: &mut MotionData, pilot: &mut PilotData, terrain: &Terrain) {
    pilot.rotor = (pilot.rotor + DT * 10.0) % std::f32::consts::TAU;
    pose.yaw += 2.5 * DT;
    pose.roll += 0.4 * DT;
    motion.vel.y -= GRAVITY * DT;
    motion.vel *= 1.0 - 0.2 * DT;
    pose.pos += motion.vel * DT;
    settle_on_ground(pose, motion, pilot, terrain, 1.0);
}

impl ApplyFlySystem for FlySystem {
    type Error = std::convert::Infallible;

    fn apply_single(
        &mut self,
        battlefield: &BattlefieldState,
        brain: &BrainComponent,
        body: &BodyComponent,
        pose: &mut PoseComponent,
        motion: &mut MotionComponent,
        pilot: &mut PilotComponent,
    ) {
        let terrain = &battlefield.terrain;
        let state = (&mut **pose, &mut **motion, &mut **pilot);
        if brain.mode == Mode::Wrecked {
            fall(state.0, state.1, state.2, terrain);
            return;
        }

        fly(**body, brain, state, terrain);
    }
}

/// Dispatches to the flight model for the aircraft's kind.
fn fly(
    body: BodyData,
    brain: &BrainData,
    state: (&mut PoseData, &mut MotionData, &mut PilotData),
    terrain: &Terrain,
) {
    match body.kind {
        UnitKind::Fighter => fly_jet(state, &brain.controls, terrain, DT),
        UnitKind::Hind => fly_rotorcraft(&HIND, state, &brain.controls, terrain, DT),
        UnitKind::Gunship => fly_rotorcraft(&GUNSHIP, state, &brain.controls, terrain, DT),
        // Ground and sea kinds never spawn into the aircraft archetype.
        _ => {}
    }
}

impl ApplySailSystem for SailSystem {
    type Error = std::convert::Infallible;

    fn apply_single(
        &mut self,
        brain: &BrainComponent,
        hull: &HullComponent,
        pose: &mut PoseComponent,
        motion: &mut MotionComponent,
    ) {
        if brain.mode == Mode::Wrecked {
            sink(pose, motion);
            return;
        }

        sail(hull, pose, motion);
    }
}

/// Steers a ship around its patrol circle at cruise speed, bobbing on the swell.
fn sail(hull: &HullData, pose: &mut PoseData, motion: &mut MotionData) {
    let offset = pose.pos - hull.anchor;
    let radial = Vec3::new(offset.x, 0.0, offset.z);
    let dist = radial.length().max(1.0);
    // Counter-clockwise tangent, pulled back toward the circle when drifting off it.
    let tangent = Vec3::new(-radial.z, 0.0, radial.x) / dist;
    let correction = -radial / dist * ((dist - hull.radius) / hull.radius).clamp(-1.0, 1.0);
    let dir = (tangent + correction).normalize_or_zero();
    let want_yaw = (-dir.x).atan2(-dir.z);
    pose.yaw += wrap_angle(want_yaw - pose.yaw).clamp(-0.25 * DT, 0.25 * DT);
    motion.vel = pose.heading() * hull.speed;
    pose.pos += motion.vel * DT;
    pose.pos.y = 0.0;
    pose.roll = pose.roll * 0.98 + 0.02 * (pose.pos.x * 0.05).sin() * 0.05;
}

/// A sinking ship: settles by the bow and slides under.
fn sink(pose: &mut PoseData, motion: &mut MotionData) {
    motion.vel *= 1.0 - 0.5 * DT;
    motion.vel.y = -1.2;
    pose.pos += motion.vel * DT;
    pose.pitch = (pose.pitch - 0.05 * DT).max(-0.35);
    pose.roll = (pose.roll + 0.04 * DT).min(0.3);
}

/// Wraps an angle into `(-PI, PI]`.
#[must_use]
pub fn wrap_angle(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let w = (a + PI).rem_euclid(TAU) - PI;
    if w <= -PI { w + TAU } else { w }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Flies `secs` seconds of `controls` from a hover at 200 m and returns the final state.
    fn run(controls: Controls, secs: f32) -> (PoseData, MotionData) {
        let terrain = Terrain::generate(1);
        let mut pose = PoseData::at(Vec3::new(-2900.0, 200.0, -2900.0), 0.0);
        let mut motion = MotionData::default();
        let mut pilot = PilotData::default();
        let mut t = 0.0;
        while t < secs {
            let state = (&mut pose, &mut motion, &mut pilot);
            fly_rotorcraft(&GUNSHIP, state, &controls, &terrain, DT);
            t += DT;
        }
        (pose, motion)
    }

    #[test]
    fn neutral_controls_hold_a_hover() {
        let (pose, motion) = run(Controls::default(), 10.0);
        assert!(
            (pose.pos.y - 200.0).abs() < 2.0,
            "drifted to {}",
            pose.pos.y
        );
        assert!(motion.vel.length() < 0.5);
    }

    #[test]
    fn forward_cyclic_flies_north_without_sinking() {
        let forward = Controls {
            pitch: 1.0,
            ..Controls::default()
        };
        let (pose, motion) = run(forward, 20.0);
        assert!(motion.vel.z < -40.0, "too slow: {:?}", motion.vel);
        assert!(pose.pos.y > 150.0);
        assert!(pose.pos.is_finite());
    }

    #[test]
    fn full_back_cyclic_reverses_a_dash_within_two_seconds() {
        let terrain = Terrain::generate(1);
        let mut pose = PoseData::at(Vec3::new(-2900.0, 200.0, -2900.0), 0.0);
        let mut motion = MotionData::default();
        let mut pilot = PilotData::default();
        let mut fly = |pitch: f32, secs: f32| {
            let c = Controls {
                pitch,
                ..Controls::default()
            };
            let mut t = 0.0;
            while t < secs {
                fly_rotorcraft(
                    &GUNSHIP,
                    (&mut pose, &mut motion, &mut pilot),
                    &c,
                    &terrain,
                    DT,
                );
                t += DT;
            }

            motion.vel.z
        };
        assert!(fly(1.0, 15.0) < -40.0, "no dash to reverse");
        assert!(fly(-1.0, 2.0) > 0.0, "still flying forward after 2 s");
    }

    #[test]
    fn collective_climbs_and_descends() {
        let up = Controls {
            collective: 1.0,
            ..Controls::default()
        };
        assert!(run(up, 5.0).0.pos.y > 250.0);
        let down = Controls {
            collective: -1.0,
            ..Controls::default()
        };
        assert!(run(down, 5.0).0.pos.y < 150.0);
    }

    #[test]
    fn wrap_angle_stays_in_range() {
        for i in -20..20 {
            let a = wrap_angle(f32::from(i16::try_from(i).unwrap()) * 1.3);
            assert!(a > -std::f32::consts::PI - 1e-5 && a <= std::f32::consts::PI + 1e-5);
        }
    }
}
