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
        // Ground units stand on their origin; their hit sphere sits half above it.
        let lift = if body.kind.is_air() {
            0.0
        } else {
            body.radius * 0.5
        };
        battlefield.contacts.push(Contact {
            id: entity,
            pos: pose.pos + glam::Vec3::Y * lift,
            vel: motion.vel,
            team: **team,
            kind: body.kind,
            radius: body.radius,
            alive: health.alive(),
        });
    }
}
