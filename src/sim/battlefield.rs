//! The shared world state systems read and write: contacts, the terrain, pilot input and
//! the event log.
//!
//! Systems in sillyecs only see their own entity's components. Everything that crosses
//! entities (who can see whom, what hit what, what to spawn) goes through this state:
//! `Census` snapshots every combatant into [`BattlefieldState::contacts`], later systems
//! read that snapshot and append [`Event`]s, and [`crate::sim::Sim`] applies the events
//! once the phase has finished.

use std::sync::Arc;

use glam::Vec3;
use sillyecs::EntityId;

use crate::noise::Rng;
use crate::sim::components::{ParticleKind, TeamData, UnitKind, WeaponKind};
use crate::sim::controls::Controls;
use crate::terrain::Terrain;

/// Fixed simulation step in seconds.
pub const DT: f32 = 1.0 / 60.0;

/// Snapshot of one combatant, taken at the start of a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Contact {
    /// The entity.
    pub id: EntityId,
    /// Position at the start of the tick.
    pub pos: Vec3,
    /// Velocity at the start of the tick.
    pub vel: Vec3,
    /// Side it fights for.
    pub team: TeamData,
    /// What it is.
    pub kind: UnitKind,
    /// Collision radius in metres.
    pub radius: f32,
    /// Whether it still has hit points.
    pub alive: bool,
}

/// A projectile to create after the phase.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShotSpec {
    /// Weapon that fired it.
    pub kind: WeaponKind,
    /// Side that fired it.
    pub team: TeamData,
    /// The shooter.
    pub owner: EntityId,
    /// Muzzle position.
    pub pos: Vec3,
    /// Initial velocity.
    pub vel: Vec3,
    /// Homing target for guided weapons.
    pub target: Option<EntityId>,
}

/// Something that happened during a tick and is applied afterwards.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// Spawn a projectile.
    Shot(ShotSpec),
    /// Deal `damage` to `target`; `by` fired it.
    Hit {
        /// Entity hit.
        target: EntityId,
        /// Damage dealt.
        damage: f32,
        /// Side that dealt the damage.
        by: TeamData,
    },
    /// An explosion at `pos` of radius `size` metres; spawns particles and splash damage.
    Explosion {
        /// Centre of the blast.
        pos: Vec3,
        /// Blast radius in metres; also scales the visuals.
        size: f32,
        /// Splash damage at the centre, falling off linearly to zero at `size`.
        damage: f32,
        /// Side that caused it; splash spares that side.
        by: TeamData,
    },
    /// Spawn a burst of `count` particles of `kind` at `pos`.
    Particles {
        /// What to spawn.
        kind: ParticleKind,
        /// Where.
        pos: Vec3,
        /// Base velocity the particles inherit.
        vel: Vec3,
        /// How many.
        count: u8,
        /// Base size in metres.
        size: f32,
    },
    /// Remove an entity.
    Despawn(EntityId),
    /// A unit was destroyed (raised by [`crate::sim::Sim`] when health runs out).
    Destroyed {
        /// The unit.
        id: EntityId,
        /// What it was.
        kind: UnitKind,
        /// Side it was on.
        team: TeamData,
        /// Where it died.
        pos: Vec3,
    },
    /// A weapon fired; the game turns this into a sound.
    Fired {
        /// Weapon kind.
        kind: WeaponKind,
        /// Muzzle position.
        pos: Vec3,
    },
}

/// The ECS user state shared by all systems. See the module docs.
#[derive(Debug)]
pub struct BattlefieldState {
    /// Heightfield for collision and line of sight.
    pub terrain: Arc<Terrain>,
    /// Simulated seconds since the mission started.
    pub time: f64,
    /// Every combatant, rebuilt by `Census` each tick.
    pub contacts: Vec<Contact>,
    /// Input for the player's aircraft this tick.
    pub player: Controls,
    /// Target the player has locked for guided missiles.
    pub player_lock: Option<EntityId>,
    /// Events raised this tick, drained by [`crate::sim::Sim`] after the phase.
    pub events: Vec<Event>,
    /// Randomness for systems that write this state; seeded, so runs are reproducible.
    pub rng: Rng,
    /// Whether enemy radar has spotted the player; wakes up the air defences.
    pub alarm: bool,
}

impl Default for BattlefieldState {
    /// An empty state over a flat sea, as the generated world's `Default` needs. Real games
    /// build theirs with [`BattlefieldState::new`].
    fn default() -> Self {
        Self::new(Arc::new(Terrain::flat()), 0)
    }
}

impl BattlefieldState {
    /// A fresh state over `terrain`, seeded with `seed`.
    #[must_use]
    pub fn new(terrain: Arc<Terrain>, seed: u64) -> Self {
        Self {
            terrain,
            time: 0.0,
            contacts: Vec::new(),
            player: Controls::default(),
            player_lock: None,
            events: Vec::new(),
            rng: Rng::new(seed),
            alarm: false,
        }
    }

    /// The contact for `id`, if it was alive enough to be counted this tick.
    #[must_use]
    pub fn contact(&self, id: EntityId) -> Option<&Contact> {
        self.contacts.iter().find(|c| c.id == id)
    }

    /// Living contacts of `team`.
    pub fn living(&self, team: TeamData) -> impl Iterator<Item = &Contact> {
        self.contacts
            .iter()
            .filter(move |c| c.alive && c.team == team)
    }
}
