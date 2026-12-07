//! The `Fire` and `Ballistics` systems: weapon triggers and projectile flight.

use sillyecs::EntityId;

use crate::sim::battlefield::{BattlefieldState, DT, Event};
use crate::sim::components::ArsenalData;
use crate::sim::ecs::{ApplyBallisticsSystem, ApplyFireSystem, ArsenalComponent, BallisticsSystem};
use crate::sim::ecs::{BodyComponent, BrainComponent, FireSystem, MotionComponent, PoseComponent};
use crate::sim::ecs::{ProjectileComponent, TeamComponent};

impl ApplyFireSystem for FireSystem {
    type Error = std::convert::Infallible;

    fn apply_single(
        &mut self,
        _battlefield: &mut BattlefieldState,
        _entity: EntityId,
        _pose: &PoseComponent,
        _team: &TeamComponent,
        _brain: &BrainComponent,
        _body: &BodyComponent,
        arsenal: &mut ArsenalComponent,
    ) {
        let a: &mut ArsenalData = arsenal;
        for weapon in [&mut a.gun, &mut a.rockets, &mut a.missiles]
            .into_iter()
            .flatten()
        {
            weapon.cooldown = (weapon.cooldown - DT).max(0.0);
        }
    }
}

impl ApplyBallisticsSystem for BallisticsSystem {
    type Error = std::convert::Infallible;

    fn apply_single(
        &mut self,
        battlefield: &mut BattlefieldState,
        entity: EntityId,
        pose: &mut PoseComponent,
        motion: &mut MotionComponent,
        projectile: &mut ProjectileComponent,
    ) {
        pose.pos += motion.vel * DT;
        projectile.life -= DT;
        if projectile.life <= 0.0 {
            battlefield.events.push(Event::Despawn(entity));
        }
    }
}
