//! Component, state and system data types the generated ECS refers to.
//!
//! `ecs.yaml` points its `paths` here, so every `<Name>Data`, `<Name>State` and
//! `<Name>SystemData` the generator mentions must be nameable from this module. The data
//! types are defined next to the code that owns them and re-exported here.

pub use crate::sim::battlefield::BattlefieldState;
pub use crate::sim::components::{
    ArsenalData, BodyData, BrainData, HealthData, HullData, MotionData, ParticleData, PilotData,
    PoseData, ProjectileData, TeamData,
};

/// State of the [`Census`](super::ecs::CensusSystem) system: none, it only writes contacts.
#[derive(Debug, Default)]
pub struct CensusSystemData;

/// State of the [`Think`](super::ecs::ThinkSystem) system: none, AI memory lives in
/// [`BrainData`].
#[derive(Debug, Default)]
pub struct ThinkSystemData;

/// State of the [`Fly`](super::ecs::FlySystem) system: none.
#[derive(Debug, Default)]
pub struct FlySystemData;

/// State of the [`Fire`](super::ecs::FireSystem) system: none, cooldowns live in
/// [`ArsenalData`].
#[derive(Debug, Default)]
pub struct FireSystemData;

/// State of the [`Ballistics`](super::ecs::BallisticsSystem) system: none.
#[derive(Debug, Default)]
pub struct BallisticsSystemData;

/// State of the [`Fade`](super::ecs::FadeSystem) system: none.
#[derive(Debug, Default)]
pub struct FadeSystemData;
