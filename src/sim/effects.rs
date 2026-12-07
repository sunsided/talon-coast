//! The `Fade` system: ages particles and retires them.

use sillyecs::EntityId;

use crate::sim::battlefield::{BattlefieldState, DT, Event};
use crate::sim::ecs::PoseComponent;
use crate::sim::ecs::{ApplyFadeSystem, FadeSystem, MotionComponent, ParticleComponent};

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
        pose.pos += motion.vel * DT;
        particle.age += DT;
        if particle.age >= particle.life {
            battlefield.events.push(Event::Despawn(entity));
        }
    }
}
