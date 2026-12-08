//! Shared helicopter steering: turns "fly to this point at this height" into
//! [`Controls`]. Used by the player's autopilot and by enemy helicopters.

use glam::Vec3;

use crate::sim::components::PoseData;
use crate::sim::controls::Controls;
use crate::sim::flight::wrap_angle;
use crate::terrain::Terrain;

/// A steering request.
#[derive(Debug, Clone, Copy)]
pub struct Goal {
    /// Point to fly toward (its height is ignored; see [`Self::altitude`]).
    pub target: Vec3,
    /// Desired height above the terrain in metres.
    pub altitude: f32,
    /// Cruise ground speed in metres per second.
    pub speed: f32,
    /// Distance at which to start slowing down, in metres.
    pub arrive: f32,
    /// Point to keep the nose on instead of the direction of travel, e.g. a target to
    /// shoot while strafing past it.
    pub face: Option<Vec3>,
}

/// Yaw that points the nose along `dir` (only its horizontal part matters).
#[must_use]
pub fn yaw_toward(dir: Vec3) -> f32 {
    (-dir.x).atan2(-dir.z)
}

/// Computes controls that fly `pose` with velocity `vel` toward `goal` over `terrain`.
#[must_use]
pub fn fly_to(pose: &PoseData, vel: Vec3, goal: &Goal, terrain: &Terrain) -> Controls {
    let to = goal.target - pose.pos;
    let flat = Vec3::new(to.x, 0.0, to.z);
    let dist = flat.length();
    let face = goal.face.map_or(flat, |f| f - pose.pos);
    let yaw_err = wrap_angle(yaw_toward(face) - pose.yaw);
    // Slow down for sharp turns and on arrival.
    let turn_factor = (1.0 - yaw_err.abs() / 1.5).clamp(0.15, 1.0);
    let arrive_factor = (dist / goal.arrive.max(1.0)).clamp(0.0, 1.0);
    let ahead = vel + flat.normalize_or_zero() * 15.0;
    let want_height = ground_ahead(pose.pos, ahead, terrain) + goal.altitude;
    // Hold back while short of the height the ground ahead needs, instead of flying into
    // the slope.
    let climb_factor = (1.0 - (want_height - pose.pos.y - 6.0) / 20.0).clamp(0.15, 1.0);
    let want_speed = goal.speed * arrive_factor * turn_factor * climb_factor;
    let want_vel = flat.normalize_or_zero() * want_speed;

    // Velocity error in the body's level frame.
    let fwd = pose.heading();
    let right = Vec3::new(-fwd.z, 0.0, fwd.x);
    let err = want_vel - Vec3::new(vel.x, 0.0, vel.z);
    let pitch = (err.dot(fwd) * 0.06).clamp(-1.0, 1.0);
    let roll = (err.dot(right) * 0.08).clamp(-1.0, 1.0);

    Controls {
        collective: ((want_height - pose.pos.y) * 0.05 - vel.y * 0.25).clamp(-1.0, 1.0),
        pitch,
        roll,
        yaw: (-yaw_err * 2.0).clamp(-1.0, 1.0),
        ..Controls::default()
    }
}

/// The highest surface under the next few seconds of flight from `pos` at velocity
/// `ahead`.
fn ground_ahead(pos: Vec3, ahead: Vec3, terrain: &Terrain) -> f32 {
    [0.0_f32, 1.5, 3.0, 5.0]
        .iter()
        .map(|t| {
            let p = pos + ahead * *t;
            terrain.surface(p.x, p.z)
        })
        .fold(f32::MIN, f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::battlefield::DT;
    use crate::sim::components::{MotionData, PilotData};
    use crate::sim::flight::{GUNSHIP, fly_rotorcraft};

    #[test]
    fn fly_to_reaches_a_waypoint_over_terrain() {
        let terrain = Terrain::generate(1);
        let base = terrain.base_center;
        let mut pose = PoseData::at(Vec3::new(base.x, 20.0, base.y), 0.0);
        let mut motion = MotionData::default();
        let mut pilot = PilotData::default();
        let target = Vec3::new(terrain.city_center.x, 0.0, terrain.city_center.y);
        let goal = Goal {
            target,
            altitude: 60.0,
            speed: 50.0,
            arrive: 150.0,
            face: None,
        };
        for _ in 0..(60 * 90) {
            let c = fly_to(&pose, motion.vel, &goal, &terrain);
            fly_rotorcraft(
                &GUNSHIP,
                (&mut pose, &mut motion, &mut pilot),
                &c,
                &terrain,
                DT,
            );
            let clearance = pose.pos.y - terrain.surface(pose.pos.x, pose.pos.z);
            assert!(clearance > 1.0, "hit the ground at {}", pose.pos);
        }
        let flat = Vec3::new(pose.pos.x - target.x, 0.0, pose.pos.z - target.z);
        assert!(flat.length() < 60.0, "ended {} m away", flat.length());
    }
}
