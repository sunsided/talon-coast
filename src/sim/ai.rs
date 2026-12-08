//! The `Think` system: turns each brain's situation into [`Controls`](crate::sim::controls::Controls).

use sillyecs::EntityId;

use crate::sim::battlefield::BattlefieldState;
use crate::sim::components::Mode;
use crate::sim::ecs::{ApplyThinkSystem, ArsenalComponent, BodyComponent, BrainComponent};
use crate::sim::ecs::{PoseComponent, TeamComponent, ThinkSystem};

impl ApplyThinkSystem for ThinkSystem {
    type Error = std::convert::Infallible;

    fn apply_single(
        &mut self,
        battlefield: &BattlefieldState,
        _entity: EntityId,
        _pose: &PoseComponent,
        _team: &TeamComponent,
        _body: &BodyComponent,
        _arsenal: &ArsenalComponent,
        brain: &mut BrainComponent,
    ) {
        if brain.mode == Mode::Player {
            brain.controls = battlefield.player;
            brain.target = battlefield.player_lock;
        }
    }
}
