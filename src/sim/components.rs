//! Component payloads stored in the ECS archetypes.
//!
//! Units: metres, seconds, radians. World axes: `+x` east, `+y` up, `+z` south. A model's
//! nose points along its local `-z`.

use glam::{EulerRot, Quat, Vec3};
use sillyecs::EntityId;

use crate::sim::controls::Controls;

/// Where an entity is and which way it faces.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PoseData {
    /// Position in world space.
    pub pos: Vec3,
    /// Heading around `+y`; zero faces north (`-z`), positive turns left.
    pub yaw: f32,
    /// Nose elevation; positive is nose up.
    pub pitch: f32,
    /// Bank around the nose; positive lifts the right side (banks left).
    pub roll: f32,
}

impl PoseData {
    /// A pose at `pos` facing `yaw`, level.
    #[must_use]
    pub fn at(pos: Vec3, yaw: f32) -> Self {
        Self {
            pos,
            yaw,
            pitch: 0.0,
            roll: 0.0,
        }
    }

    /// The body rotation (yaw, then pitch, then roll).
    #[must_use]
    pub fn rotation(&self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, self.roll)
    }

    /// Unit vector out of the nose.
    #[must_use]
    pub fn forward(&self) -> Vec3 {
        self.rotation() * Vec3::NEG_Z
    }

    /// Unit vector out of the right side.
    #[must_use]
    pub fn right(&self) -> Vec3 {
        self.rotation() * Vec3::X
    }

    /// Unit vector out of the top (the rotor thrust direction).
    #[must_use]
    pub fn up(&self) -> Vec3 {
        self.rotation() * Vec3::Y
    }

    /// Level heading vector (forward projected onto the ground plane).
    #[must_use]
    pub fn heading(&self) -> Vec3 {
        Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos())
    }
}

/// Linear velocity in metres per second.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MotionData {
    /// World-space velocity.
    pub vel: Vec3,
}

/// Hit points. An entity is destroyed once `hp` reaches zero.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HealthData {
    /// Current hit points, never below zero.
    pub hp: f32,
    /// Hit points when undamaged.
    pub max: f32,
}

impl HealthData {
    /// Full health of `max` points.
    #[must_use]
    pub fn full(max: f32) -> Self {
        Self { hp: max, max }
    }

    /// Whether the entity still fights.
    #[must_use]
    pub fn alive(&self) -> bool {
        self.hp > 0.0
    }

    /// Remaining health as a fraction in `[0, 1]`.
    #[must_use]
    pub fn fraction(&self) -> f32 {
        if self.max > 0.0 {
            (self.hp / self.max).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// Which side an entity fights for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TeamData {
    /// The player and their allies.
    #[default]
    Blue,
    /// The occupying force.
    Red,
}

impl TeamData {
    /// The opposing side.
    #[must_use]
    pub fn enemy(self) -> Self {
        match self {
            Self::Blue => Self::Red,
            Self::Red => Self::Blue,
        }
    }
}

/// Every kind of unit, which picks its model, flight model, weapons and behaviour.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UnitKind {
    /// The player's attack helicopter.
    #[default]
    Gunship,
    /// Enemy assault helicopter.
    Hind,
    /// Enemy jet fighter.
    Fighter,
    /// Early-warning radar dish; alerts nearby defences.
    Radar,
    /// Surface-to-air missile launcher.
    Sam,
    /// Anti-aircraft gun emplacement.
    Flak,
    /// Hardened concrete bunker with a machine gun.
    Bunker,
    /// Fuel and ammunition depot; a soft, explosive target.
    Depot,
    /// Missile frigate.
    Frigate,
    /// Fast patrol boat with a deck gun.
    PatrolBoat,
}

impl UnitKind {
    /// Whether this unit flies.
    #[must_use]
    pub fn is_air(self) -> bool {
        matches!(self, Self::Gunship | Self::Hind | Self::Fighter)
    }

    /// Short display name for the HUD and target readouts.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Gunship => "GUNSHIP",
            Self::Hind => "HELO",
            Self::Fighter => "FIGHTER",
            Self::Radar => "RADAR",
            Self::Sam => "SAM",
            Self::Flak => "AAA",
            Self::Bunker => "BUNKER",
            Self::Depot => "DEPOT",
            Self::Frigate => "FRIGATE",
            Self::PatrolBoat => "BOAT",
        }
    }
}

/// Physical description shared by all combatants.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BodyData {
    /// What the entity is.
    pub kind: UnitKind,
    /// Collision sphere radius in metres.
    pub radius: f32,
}

/// Per-aircraft flight state the flight model integrates.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PilotData {
    /// Main rotor angle in radians, for drawing the blades. Jets ignore it.
    pub rotor: f32,
    /// Smoothed collective (helicopters) or throttle (jets) in `[-1, 1]`.
    pub collective: f32,
    /// Whether the aircraft is resting on the ground or a ship deck.
    pub landed: bool,
    /// Downward speed at the last ground contact, for crash damage. Zero in the air.
    pub impact: f32,
}

/// What a combatant is doing and what it asks its body to do this tick.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BrainData {
    /// Stick, collective and triggers for this tick.
    pub controls: Controls,
    /// Behaviour state.
    pub mode: Mode,
    /// Current target, if any.
    pub target: Option<EntityId>,
    /// Point the brain is heading for or aiming at.
    pub goal: Vec3,
    /// Seconds left in the current mode before it is reconsidered.
    pub timer: f32,
    /// Seconds the unit has had a target in view; weapons fire once it is locked.
    pub lock: f32,
}

/// Behaviour states of the AI.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    /// Controlled by the player (or the player's autopilot).
    Player,
    /// Holding position or patrolling.
    #[default]
    Patrol,
    /// Closing in on and shooting the target.
    Attack,
    /// Breaking away after an attack run.
    Evade,
    /// Destroyed; going down.
    Wrecked,
}

/// A weapon kind, which fixes its projectile, rate of fire and damage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WeaponKind {
    /// Rapid-fire cannon: many small, fast rounds.
    Gatling,
    /// Unguided rocket salvoes.
    Rockets,
    /// Guided anti-tank / anti-ship missile (fire and forget).
    Missile,
    /// Radar-guided surface-to-air missile.
    SamMissile,
    /// Heat-seeking air-to-air missile.
    AirMissile,
    /// Flak shells that burst near aircraft.
    Flak,
}

/// One weapon station: kind, ammunition and cooldown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weapon {
    /// What it fires.
    pub kind: WeaponKind,
    /// Rounds left; `u32::MAX` means unlimited.
    pub ammo: u32,
    /// Seconds until it can fire again.
    pub cooldown: f32,
}

impl Weapon {
    /// A weapon of `kind` with `ammo` rounds, ready to fire.
    #[must_use]
    pub fn new(kind: WeaponKind, ammo: u32) -> Self {
        Self {
            kind,
            ammo,
            cooldown: 0.0,
        }
    }

    /// Whether it can fire this tick.
    #[must_use]
    pub fn ready(&self) -> bool {
        self.ammo > 0 && self.cooldown <= 0.0
    }
}

/// Up to three weapon stations. Indexes match the triggers in [`Controls`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ArsenalData {
    /// Primary trigger: the gun.
    pub gun: Option<Weapon>,
    /// Secondary trigger: rockets.
    pub rockets: Option<Weapon>,
    /// Tertiary trigger: guided missiles.
    pub missiles: Option<Weapon>,
}

/// A projectile in flight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectileData {
    /// What fired it, which fixes its look, damage and guidance.
    pub kind: WeaponKind,
    /// Side that fired it; it ignores its own side.
    pub team: TeamData,
    /// Entity that fired it; never hits its shooter.
    pub owner: Option<EntityId>,
    /// Entity it homes on, for guided kinds.
    pub target: Option<EntityId>,
    /// Damage dealt on a direct hit.
    pub damage: f32,
    /// Seconds before it self-destructs.
    pub life: f32,
}

/// Look and behaviour of a particle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParticleKind {
    /// Grey smoke that rises and grows.
    Smoke,
    /// Bright fire ball that cools to smoke colour.
    Fire,
    /// Short-lived bright spark or tracer glint.
    Spark,
    /// Tumbling chunk of wreckage pulled by gravity.
    Debris,
    /// White water spray.
    Splash,
    /// Muzzle or explosion flash.
    Flash,
}

/// A visual particle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticleData {
    /// Look and behaviour.
    pub kind: ParticleKind,
    /// Seconds since spawning.
    pub age: f32,
    /// Seconds it lives.
    pub life: f32,
    /// Edge length in metres at spawn.
    pub size: f32,
    /// Random spin seed in `[0, 1)`, for tumbling and size jitter.
    pub spin: f32,
}

impl Default for ParticleData {
    fn default() -> Self {
        Self {
            kind: ParticleKind::Smoke,
            age: 0.0,
            life: 1.0,
            size: 1.0,
            spin: 0.0,
        }
    }
}

impl Default for ProjectileData {
    fn default() -> Self {
        Self {
            kind: WeaponKind::Gatling,
            team: TeamData::Blue,
            owner: None,
            target: None,
            damage: 0.0,
            life: 0.0,
        }
    }
}

/// Surface-vessel state: cruise speed and patrol circle.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HullData {
    /// Cruise speed in metres per second.
    pub speed: f32,
    /// Centre of the patrol loop.
    pub anchor: Vec3,
    /// Radius of the patrol loop in metres.
    pub radius: f32,
}
