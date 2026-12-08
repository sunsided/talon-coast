//! Unit templates: what each [`UnitKind`] spawns with.

use glam::Vec3;
use sillyecs::EntityId;

use crate::sim::World;
use crate::sim::components::{
    ArsenalData, BodyData, BrainData, HealthData, HullData, Mode, MotionData, PilotData, PoseData,
    TeamData, UnitKind, Weapon, WeaponKind,
};
use crate::sim::ecs::{
    ArsenalComponent, BodyComponent, BrainComponent, HealthComponent, HullComponent,
    MotionComponent, PilotComponent, PoseComponent, TeamComponent,
};

/// Hit points of each unit kind.
#[must_use]
pub fn max_health(kind: UnitKind) -> f32 {
    match kind {
        UnitKind::Gunship => 160.0,
        UnitKind::Hind => 120.0,
        UnitKind::Fighter => 60.0,
        UnitKind::Radar | UnitKind::Sam | UnitKind::Flak => 80.0,
        UnitKind::Bunker => 260.0,
        UnitKind::Depot => 70.0,
        UnitKind::Frigate => 520.0,
        UnitKind::PatrolBoat => 90.0,
    }
}

/// Collision radius of each unit kind in metres.
#[must_use]
pub fn radius(kind: UnitKind) -> f32 {
    match kind {
        UnitKind::Gunship | UnitKind::Hind => 6.0,
        UnitKind::Fighter | UnitKind::Radar => 7.0,
        UnitKind::Sam | UnitKind::Flak => 5.0,
        UnitKind::Bunker => 9.0,
        UnitKind::Depot | UnitKind::PatrolBoat => 8.0,
        UnitKind::Frigate => 22.0,
    }
}

/// Weapons each unit kind carries.
#[must_use]
pub fn arsenal(kind: UnitKind) -> ArsenalData {
    let w = |k, ammo| Some(Weapon::new(k, ammo));
    match kind {
        UnitKind::Gunship => ArsenalData {
            gun: w(WeaponKind::Gatling, 1200),
            rockets: w(WeaponKind::Rockets, 38),
            missiles: w(WeaponKind::Missile, 8),
        },
        UnitKind::Hind => ArsenalData {
            gun: w(WeaponKind::Gatling, u32::MAX),
            rockets: w(WeaponKind::Rockets, 24),
            missiles: None,
        },
        UnitKind::Fighter => ArsenalData {
            gun: w(WeaponKind::Gatling, u32::MAX),
            rockets: None,
            missiles: w(WeaponKind::AirMissile, 2),
        },
        UnitKind::Sam => ArsenalData {
            missiles: w(WeaponKind::SamMissile, 6),
            ..ArsenalData::default()
        },
        UnitKind::Flak => ArsenalData {
            gun: w(WeaponKind::Flak, u32::MAX),
            ..ArsenalData::default()
        },
        UnitKind::Bunker | UnitKind::PatrolBoat => ArsenalData {
            gun: w(WeaponKind::Gatling, u32::MAX),
            ..ArsenalData::default()
        },
        UnitKind::Frigate => ArsenalData {
            gun: w(WeaponKind::Flak, u32::MAX),
            missiles: w(WeaponKind::SamMissile, 12),
            ..ArsenalData::default()
        },
        UnitKind::Radar | UnitKind::Depot => ArsenalData::default(),
    }
}

/// The parts every combatant shares, built from its kind.
struct Common {
    /// Initial pose.
    pose: PoseComponent,
    /// Initial velocity (zero).
    motion: MotionComponent,
    /// Full health.
    health: HealthComponent,
    /// Side.
    team: TeamComponent,
    /// Kind and radius.
    body: BodyComponent,
    /// Initial brain.
    brain: BrainComponent,
    /// Full weapon load.
    arsenal: ArsenalComponent,
}

impl Common {
    /// Components for a fresh `kind` of `team` at `pos` facing `yaw`.
    fn new(kind: UnitKind, team: TeamData, pos: Vec3, yaw: f32, mode: Mode) -> Self {
        Self {
            pose: PoseComponent::new(PoseData::at(pos, yaw)),
            motion: MotionComponent::new(MotionData::default()),
            health: HealthComponent::new(HealthData::full(max_health(kind))),
            team: TeamComponent::new(team),
            body: BodyComponent::new(BodyData {
                kind,
                radius: radius(kind),
            }),
            brain: BrainComponent::new(BrainData {
                mode,
                goal: pos,
                ..BrainData::default()
            }),
            arsenal: ArsenalComponent::new(arsenal(kind)),
        }
    }
}

/// Spawns an aircraft. `mode` is [`Mode::Player`] for the player's gunship.
pub fn aircraft(
    world: &mut World,
    kind: UnitKind,
    team: TeamData,
    pos: Vec3,
    yaw: f32,
    mode: Mode,
) -> EntityId {
    let c = Common::new(kind, team, pos, yaw, mode);
    let pilot = PilotComponent::new(PilotData::default());
    world.spawn_aircraft_with(
        c.pose, c.motion, c.health, c.team, c.body, pilot, c.brain, c.arsenal,
    )
}

/// Spawns a static ground installation.
pub fn structure(
    world: &mut World,
    kind: UnitKind,
    team: TeamData,
    pos: Vec3,
    yaw: f32,
) -> EntityId {
    let c = Common::new(kind, team, pos, yaw, Mode::Patrol);
    world.spawn_structure_with(
        c.pose, c.motion, c.health, c.team, c.body, c.brain, c.arsenal,
    )
}

/// Spawns a ship patrolling a circle of `radius` metres around its spawn point.
pub fn ship(world: &mut World, kind: UnitKind, team: TeamData, pos: Vec3, radius: f32) -> EntityId {
    let c = Common::new(kind, team, pos, 0.0, Mode::Patrol);
    let speed = if kind == UnitKind::Frigate { 7.0 } else { 14.0 };
    let anchor = pos - Vec3::new(radius, 0.0, 0.0);
    let hull = HullComponent::new(HullData {
        speed,
        anchor,
        radius,
    });
    world.spawn_ship_with(
        c.pose, c.motion, c.health, c.team, c.body, c.brain, c.arsenal, hull,
    )
}
