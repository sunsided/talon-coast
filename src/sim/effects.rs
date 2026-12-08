//! The `Fade` system: moves, ages and retires particles.
//!
//! Each particle kind has its own little physics: smoke rises and spreads, fire slows and
//! lifts, debris falls and stops on the ground, spray falls back into the sea.

use glam::Vec3;
use sillyecs::EntityId;

use crate::sim::battlefield::{BattlefieldState, DT, Event};
use crate::sim::components::{MotionData, ParticleData, ParticleKind, PoseData};
use crate::sim::ecs::PoseComponent;
use crate::sim::ecs::{ApplyFadeSystem, FadeSystem, MotionComponent, ParticleComponent};
use crate::sim::flight::GRAVITY;

impl ApplyFadeSystem for FadeSystem {
    type Error = std::convert::Infallible;

    fn apply_single(
        &mut self,
        battlefield: &mut BattlefieldState,
        entity: EntityId,
        pose: &mut PoseComponent,
        motion: &mut MotionComponent,
        particle: &mut ParticleComponent,
    ) {
        drift(particle, motion);
        pose.pos += motion.vel * DT;
        land(particle, pose, motion, battlefield);
        particle.age += DT;
        if particle.age >= particle.life {
            battlefield.events.push(Event::Despawn(entity));
        }
    }
}

/// Applies the kind-specific forces to a particle's velocity.
fn drift(particle: &ParticleData, motion: &mut MotionData) {
    let vel = &mut motion.vel;
    match particle.kind {
        ParticleKind::Smoke => {
            *vel *= 1.0 - 1.2 * DT;
            vel.y += 2.5 * DT;
        }
        ParticleKind::Fire => {
            *vel *= 1.0 - 3.0 * DT;
            vel.y += 6.0 * DT;
        }
        ParticleKind::Debris | ParticleKind::Splash => vel.y -= GRAVITY * DT,
        ParticleKind::Spark => *vel *= 1.0 - 4.0 * DT,
        ParticleKind::Flash => *vel = Vec3::ZERO,
    }
}

/// Stops falling particles at the surface: debris comes to rest, spray disappears.
fn land(
    particle: &mut ParticleData,
    pose: &mut PoseData,
    motion: &mut MotionData,
    bf: &BattlefieldState,
) {
    if !matches!(particle.kind, ParticleKind::Debris | ParticleKind::Splash) {
        return;
    }

    let floor = bf.terrain.surface(pose.pos.x, pose.pos.z);
    if pose.pos.y > floor {
        return;
    }

    pose.pos.y = floor;
    motion.vel = Vec3::ZERO;
    if particle.kind == ParticleKind::Splash {
        particle.age = particle.life;
    }
}

/// Size multiplier over a particle's life: smoke billows, fire and flashes shrink.
#[must_use]
pub fn growth(particle: &ParticleData) -> f32 {
    let t = (particle.age / particle.life).clamp(0.0, 1.0);
    match particle.kind {
        ParticleKind::Smoke => 1.0 + t * 2.5,
        ParticleKind::Fire => 1.0 - t * 0.7,
        ParticleKind::Flash => 1.0 + t * 0.6,
        ParticleKind::Splash => 1.0 + t,
        ParticleKind::Spark | ParticleKind::Debris => 1.0,
    }
}

/// Opacity over a particle's life in `[0, 1]`.
#[must_use]
pub fn opacity(particle: &ParticleData) -> f32 {
    let t = (particle.age / particle.life).clamp(0.0, 1.0);
    match particle.kind {
        ParticleKind::Smoke => 0.75 * (1.0 - t) * (t * 8.0).min(1.0),
        ParticleKind::Flash => (1.0 - t) * (1.0 - t),
        ParticleKind::Debris => 1.0,
        _ => 1.0 - t * t,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particles_fade_out_by_the_end_of_life() {
        for kind in [
            ParticleKind::Smoke,
            ParticleKind::Fire,
            ParticleKind::Flash,
            ParticleKind::Spark,
        ] {
            let p = ParticleData {
                kind,
                age: 1.0,
                life: 1.0,
                ..ParticleData::default()
            };
            assert!(opacity(&p) < 0.01, "{kind:?}");
        }
    }
}
