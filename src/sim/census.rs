//! The `Census` system: snapshots every combatant into [`BattlefieldState::contacts`].

use sillyecs::EntityId;

use crate::sim::battlefield::{BattlefieldState, Contact};
use crate::sim::ecs::{ApplyCensusSystem, BodyComponent, CensusSystem, HealthComponent};
use crate::sim::ecs::{MotionComponent, PoseComponent, TeamComponent};

impl ApplyCensusSystem for CensusSystem {
    type Error = std::convert::Infallible;

    fn apply_single(
        &mut self,
        battlefield: &mut BattlefieldState,
        entity: EntityId,
        pose: &PoseComponent,
        motion: &MotionComponent,
        health: &HealthComponent,
        team: &TeamComponent,
        body: &BodyComponent,
    ) {
        battlefield.contacts.push(Contact {
            id: entity,
            pos: pose.pos,
            vel: motion.vel,
            team: **team,
            kind: body.kind,
            radius: body.radius,
            alive: health.alive(),
        });
    }
}
