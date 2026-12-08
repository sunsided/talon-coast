//! The deterministic simulation: an ECS world stepped at a fixed rate.
//!
//! [`Sim::step`] runs one tick of [`DT`] seconds:
//!
//! ```mermaid
//! flowchart LR
//!     I[player controls] --> B[begin tick]
//!     B --> C[Census] --> T[Think] --> F[Fly / Sail] --> W[Fire] --> P[Ballistics]
//!     B --> X[Fade]
//!     P --> E[resolve events]
//!     X --> E
//!     E --> L[event log for game, audio, missions]
//! ```
//!
//! Nothing here touches the GPU, the window or the wall clock, so tests can fly whole
//! missions headless and get the same result for the same seed.

pub mod ai;
pub mod autopilot;
pub mod battlefield;
pub mod census;
pub mod components;
pub mod controls;
pub mod ecs_types;
pub mod effects;
pub mod flight;
pub mod garrison;
pub mod mission;
pub mod spawn;
pub mod steering;
pub mod weapons;

sillyecs::include_ecs!(
    /// The sillyecs-generated world, archetypes and system traits (from `ecs.yaml`).
    #[expect(
        clippy::too_many_arguments,
        reason = "sillyecs generates one parameter per component and state"
    )]
    pub mod ecs
);

use std::sync::Arc;

use game_toolkit::prelude::game_toolkit_ecs::ChannelQueue;
use glam::{Vec2, Vec3};
use sillyecs::EntityId;

use crate::sim::battlefield::{BattlefieldState, Contact, DT, Event, ShotSpec};
use crate::sim::components::{
    BrainData, Mode, ParticleData, ParticleKind, ProjectileData, TeamData, UnitKind,
};
use crate::sim::controls::Controls;
use crate::sim::ecs::{
    ComponentAccess, ComponentAccessMut, CreateSystem, EntityAccess, MainWorld, MainWorldStates,
    MotionComponent, NoOpPhaseEvents, ParticleComponent, PoseComponent, ProjectileComponent,
    WorldCommand, WorldUserCommand, WorldUserCommandHandler,
};
use crate::terrain::Terrain;

/// Game-specific world commands: none, everything goes through [`Event`]s.
type UserCommand = std::convert::Infallible;

/// The concrete generated world type.
pub type World = MainWorld<NoOpPhaseEvents, ChannelQueue<WorldCommand<UserCommand>>>;

impl<E, Q> WorldUserCommandHandler for MainWorld<E, Q>
where
    Q: WorldUserCommand<UserCommand = UserCommand>,
{
    fn handle_user_command(&mut self, command: UserCommand) {
        match command {}
    }
}

/// Builds the stateful systems for [`MainWorld::new`].
struct Systems;

/// Implements [`CreateSystem`] for systems whose data is a unit struct.
macro_rules! default_systems {
    ($($system:ident => $data:ident),* $(,)?) => {
        $(
            impl CreateSystem<ecs::$system> for Systems {
                fn create(&self) -> ecs::$system {
                    ecs::$system::from(ecs_types::$data)
                }
            }
        )*
    };
}

default_systems!(
    CensusSystem => CensusSystemData,
    ThinkSystem => ThinkSystemData,
    FlySystem => FlySystemData,
    FireSystem => FireSystemData,
    BallisticsSystem => BallisticsSystemData,
    FadeSystem => FadeSystemData,
);

/// The whole simulation: world, entity bookkeeping and the last tick's events.
pub struct Sim {
    /// The ECS world.
    world: World,
    /// The player's gunship, `None` once it has been destroyed and removed.
    pub player: Option<EntityId>,
    /// Aircraft, ships and structures, in spawn order.
    units: Vec<EntityId>,
    /// Projectiles in flight.
    shots: Vec<EntityId>,
    /// Particles alive.
    effects: Vec<EntityId>,
    /// Ticks simulated so far.
    pub tick: u64,
    /// Events raised during the last [`Self::step`], for missions, audio and the HUD.
    pub log: Vec<Event>,
}

/// Soft cap on live particles; bursts are thinned beyond it to protect slow machines.
const MAX_EFFECTS: usize = 1500;

impl Sim {
    /// A world over `terrain` seeded with `seed`, with the player's gunship on its pad.
    #[must_use]
    pub fn new(terrain: Arc<Terrain>, seed: u64) -> Self {
        let states = MainWorldStates {
            battlefield: BattlefieldState::new(terrain, seed),
        };
        let mut sim = Self {
            world: World::new(&Systems, states, ChannelQueue::new()),
            player: None,
            units: Vec::new(),
            shots: Vec::new(),
            effects: Vec::new(),
            tick: 0,
            log: Vec::new(),
        };
        sim.spawn_player();
        sim
    }

    /// The shared state: terrain, contacts, alarm.
    #[must_use]
    pub fn battlefield(&self) -> &BattlefieldState {
        &self.world.states.battlefield
    }

    /// Read access to entities for rendering and missions.
    #[must_use]
    pub fn world(&self) -> &World {
        &self.world
    }

    /// Aircraft, ships and structures, alive or wrecked.
    #[must_use]
    pub fn units(&self) -> &[EntityId] {
        &self.units
    }

    /// Projectiles in flight.
    #[must_use]
    pub fn shots(&self) -> &[EntityId] {
        &self.shots
    }

    /// Whether an enemy guided missile is homing on the player's gunship. Every shot
    /// records its shooter's target, so unguided rounds are filtered out by kind.
    #[must_use]
    pub fn incoming_missile(&self) -> bool {
        let Some(player) = self.player else {
            return false;
        };

        self.shots.iter().any(|&id| {
            self.world.get_shot_entity(id).is_some_and(|s| {
                let p = s.projectile;
                p.team == TeamData::Red
                    && p.target == Some(player)
                    && weapons::spec(p.kind).turn > 0.0
            })
        })
    }

    /// Whether an enemy unit is tracking the player's gunship, the warning that it may
    /// open fire or launch.
    #[must_use]
    pub fn locked_on(&self) -> bool {
        let Some(player) = self.player else {
            return false;
        };

        let tracking = |b: &BrainData| b.mode != Mode::Wrecked && b.target == Some(player);
        let w = &self.world;
        self.units.iter().any(|&id| {
            w.get_aircraft_entity(id).is_some_and(|e| tracking(e.brain))
                || w.get_structure_entity(id)
                    .is_some_and(|e| tracking(e.brain))
                || w.get_ship_entity(id).is_some_and(|e| tracking(e.brain))
        })
    }

    /// Live particles.
    #[must_use]
    pub fn effects(&self) -> &[EntityId] {
        &self.effects
    }

    /// Simulated seconds so far.
    #[must_use]
    pub fn time(&self) -> f64 {
        self.battlefield().time
    }

    /// Puts a fresh player gunship on the base pad, unless one is still flying.
    pub fn spawn_player(&mut self) {
        if self.player.is_some() {
            return;
        }

        let terrain = Arc::clone(&self.world.states.battlefield.terrain);
        let base = terrain.base_center;
        let ground = terrain.surface(base.x, base.y);
        let pad = Vec3::new(base.x, ground + flight::SKID_HEIGHT, base.y);
        let kind = UnitKind::Gunship;
        let id = spawn::aircraft(
            &mut self.world,
            kind,
            TeamData::Blue,
            pad,
            0.6,
            Mode::Player,
        );
        self.units.push(id);
        self.player = Some(id);
    }

    /// Lays out a gunnery range of four depots in front of the base pad, for practice
    /// before the real missions.
    pub fn spawn_range(&mut self) {
        let base = self.battlefield().terrain.base_center;
        for (i, p) in (0_u8..).zip(range_sites(base)) {
            let pos = Vec3::new(p.x, 0.0, p.y);
            self.spawn_unit(UnitKind::Depot, TeamData::Red, pos, f32::from(i));
        }
    }

    /// Spawns a unit of `kind` for `team` at `pos` (ground units snap to the surface).
    pub fn spawn_unit(&mut self, kind: UnitKind, team: TeamData, pos: Vec3, yaw: f32) -> EntityId {
        let terrain = Arc::clone(&self.world.states.battlefield.terrain);
        let ground = terrain.surface(pos.x, pos.z);
        let world = &mut self.world;
        let id = match kind {
            UnitKind::Gunship | UnitKind::Hind | UnitKind::Fighter => {
                let p = Vec3::new(pos.x, pos.y.max(ground + 30.0), pos.z);
                spawn::aircraft(world, kind, team, p, yaw, Mode::Patrol)
            }
            UnitKind::Frigate | UnitKind::PatrolBoat => {
                let r = if kind == UnitKind::Frigate {
                    420.0
                } else {
                    260.0
                };
                spawn::ship(world, kind, team, Vec3::new(pos.x, 0.0, pos.z), r)
            }
            _ => spawn::structure(world, kind, team, Vec3::new(pos.x, ground, pos.z), yaw),
        };
        self.units.push(id);
        id
    }

    /// Advances the world by one fixed tick of [`DT`] seconds under the player's `controls`.
    pub fn step(&mut self, controls: Controls) {
        self.begin_tick(controls);
        self.world.apply_system_phase_sim();
        self.resolve_events();
        self.update_player_lock();
        self.update_alarm();
        self.service_player();
        self.tick += 1;
    }

    /// Resets per-tick state: clears contacts and events, feeds the player's input.
    fn begin_tick(&mut self, controls: Controls) {
        let bf = &mut self.world.states.battlefield;
        bf.contacts.clear();
        bf.events.clear();
        bf.player = controls.sanitized();
        bf.time += f64::from(DT);
    }

    /// Applies every event systems raised this tick, plus the events those cause
    /// (a hit that destroys a unit raises an explosion, ...), then publishes them in
    /// [`Self::log`].
    fn resolve_events(&mut self) {
        self.log.clear();
        let mut queue = std::mem::take(&mut self.world.states.battlefield.events);
        self.check_crashes(&mut queue);
        let mut i = 0;
        // Resolving can append follow-up events; the cap guards against feedback loops.
        while i < queue.len() && i < 4096 {
            let event = queue[i];
            self.apply_event(event, &mut queue);
            i += 1;
        }

        // Publish only what was applied, so listeners never react to dropped events.
        queue.truncate(i);
        self.log = queue;
    }

    /// Applies one event, appending any consequences to `queue`.
    fn apply_event(&mut self, event: Event, queue: &mut Vec<Event>) {
        match event {
            Event::Despawn(id) => self.despawn(id),
            Event::Hit { target, damage, by } => self.damage(target, damage, by, queue),
            Event::Explosion {
                pos,
                size,
                damage,
                by,
            } => {
                self.explode(pos, size, damage, by, queue);
            }
            Event::Particles {
                kind,
                pos,
                vel,
                count,
                size,
            } => self.emit(kind, pos, vel, count, size),
            Event::Destroyed { id, pos, .. } => self.wreck(id, pos, queue),
            Event::Shot(spec) => self.spawn_shot(&spec),
            Event::Fired { .. } => {}
        }
    }

    /// Creates a projectile entity for a fired shot.
    fn spawn_shot(&mut self, shot: &ShotSpec) {
        let s = weapons::spec(shot.kind);
        let pose = PoseComponent::new(components::PoseData::at(
            shot.pos,
            steering::yaw_toward(shot.vel),
        ));
        let motion = MotionComponent::new(components::MotionData { vel: shot.vel });
        let projectile = ProjectileComponent::new(ProjectileData {
            kind: shot.kind,
            team: shot.team,
            owner: Some(shot.owner),
            target: shot.target,
            damage: s.damage,
            life: s.life,
        });
        let id = self.world.spawn_shot_with(pose, motion, projectile);
        self.shots.push(id);
    }

    /// Picks the enemy the player's guided missiles will lock on to: the nearest living
    /// enemy within 20 degrees of the nose and 2.6 km, in line of sight. With none there,
    /// the previous lock is kept while it stays within 35 degrees.
    fn update_player_lock(&mut self) {
        let Some(e) = self
            .player
            .and_then(|id| self.world.get_aircraft_entity(id))
        else {
            self.world.states.battlefield.player_lock = None;
            return;
        };
        let (pos, fwd) = (e.pose.pos, e.pose.forward());
        let bf = &self.world.states.battlefield;
        // Candidates: living enemies in line of sight within 2.6 km and `cone` of the nose.
        let in_cone = |c: &Contact, cone: f32| {
            let to = c.pos - pos;
            let dist = to.length();
            let cos = to.dot(fwd) / dist.max(1.0);
            (c.alive && c.team == TeamData::Red && dist < 2600.0 && cos > cone)
                .then_some(dist)
                .filter(|_| bf.terrain.line_of_sight(pos, c.pos + Vec3::Y * 2.0))
        };
        let nearest = bf
            .contacts
            .iter()
            .filter_map(|c| in_cone(c, 20f32.to_radians().cos()).map(|d| (d, c.id)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id);
        let kept = bf.player_lock.filter(|&id| {
            bf.contact(id)
                .and_then(|c| in_cone(c, 35f32.to_radians().cos()))
                .is_some()
        });
        let best = nearest.or(kept);
        self.world.states.battlefield.player_lock = best;
    }

    /// Repairs and rearms the player's gunship while it sits on the base pad.
    fn service_player(&mut self) {
        if !mission::on_pad(self) {
            return;
        }

        let Some(id) = self.player else {
            return;
        };
        if let Some(health) = self.world.get_health_component_mut(id) {
            health.hp = (health.hp + 40.0 * DT).min(health.max);
        }

        if let Some(arsenal) = self.world.get_arsenal_component_mut(id) {
            let full = spawn::arsenal(UnitKind::Gunship);
            let a: &mut components::ArsenalData = arsenal;
            for (slot, max, rate) in [
                (&mut a.gun, full.gun, 150.0),
                (&mut a.rockets, full.rockets, 6.0),
                (&mut a.missiles, full.missiles, 1.0),
            ] {
                if let (Some(w), Some(max)) = (slot.as_mut(), max) {
                    reload(w, max.ammo, rate, self.tick);
                }
            }
        }
    }

    /// Raises the enemy alarm once a living radar sees a blue aircraft within 3.5 km.
    /// Alerted defences search farther; the alarm holds until the last radar is destroyed.
    fn update_alarm(&mut self) {
        let bf = &self.world.states.battlefield;
        let mut radars = bf
            .contacts
            .iter()
            .filter(|c| c.alive && c.team == TeamData::Red && c.kind == UnitKind::Radar)
            .peekable();
        if radars.peek().is_none() {
            // Without a radar the defences fall back to their own short-range sensors.
            self.world.states.battlefield.alarm = false;
            return;
        }

        if bf.alarm {
            return;
        }

        let spotted = radars.any(|r| {
            let eye = r.pos + Vec3::Y * 14.0;
            bf.living(TeamData::Blue).any(|b| {
                b.kind.is_air()
                    && b.pos.distance(eye) < 3500.0
                    && bf.terrain.line_of_sight(eye, b.pos)
            })
        });
        if spotted {
            self.world.states.battlefield.alarm = true;
        }
    }

    /// Removes `id` from the world and from the bookkeeping lists.
    fn despawn(&mut self, id: EntityId) {
        if self.world.despawn_by_id(id).is_err() {
            return;
        }

        for list in [&mut self.units, &mut self.shots, &mut self.effects] {
            if let Some(i) = list.iter().position(|&e| e == id) {
                list.remove(i);
                break;
            }
        }

        if self.player == Some(id) {
            self.player = None;
        }
    }

    /// Subtracts `damage` from `target`'s health; raises [`Event::Destroyed`] when it drops
    /// to zero.
    fn damage(&mut self, target: EntityId, damage: f32, by: TeamData, queue: &mut Vec<Event>) {
        let contact = self.contact_now(target);
        let Some(health) = self.world.get_health_component_mut(target) else {
            return;
        };
        if !health.alive() {
            return;
        }

        // Arcade balance: the player's side shrugs off part of all damage it takes.
        let damage = if contact.is_some_and(|c| c.team == TeamData::Blue) {
            damage * ENEMY_DAMAGE
        } else {
            damage
        };
        health.hp = (health.hp - damage).max(0.0);
        if health.alive() {
            return;
        }

        if let Some(c) = contact {
            let _ = by;
            queue.push(Event::Destroyed {
                id: target,
                kind: c.kind,
                team: c.team,
                pos: c.pos,
            });
        }
    }

    /// The contact record for `id` from the live components (not the tick's snapshot).
    fn contact_now(&self, id: EntityId) -> Option<Contact> {
        let team = **self.world.get_team_component(id)?;
        let body = **self.world.get_body_component(id)?;
        let pos = self.world.get_pose_component(id)?.pos;
        let vel = self
            .world
            .get_motion_component(id)
            .map_or(Vec3::ZERO, |m| m.vel);
        let alive = self.world.get_health_component(id)?.alive();
        Some(Contact {
            id,
            pos,
            vel,
            team,
            kind: body.kind,
            radius: body.radius,
            alive,
        })
    }

    /// Splash damage to every living unit of the other side within `size` metres, plus the
    /// fireball and smoke.
    fn explode(&mut self, pos: Vec3, size: f32, damage: f32, by: TeamData, queue: &mut Vec<Event>) {
        let count = burst_count(size);
        self.emit(ParticleKind::Flash, pos, Vec3::ZERO, 1, size * 1.6);
        self.emit(ParticleKind::Fire, pos, Vec3::Y * 4.0, count, size * 0.5);
        self.emit(
            ParticleKind::Smoke,
            pos,
            Vec3::Y * 3.0,
            count / 2,
            size * 0.6,
        );
        if damage <= 0.0 {
            return;
        }

        let victims: Vec<(EntityId, f32)> = self
            .battlefield()
            .contacts
            .iter()
            .filter(|c| c.alive && c.team != by)
            .filter_map(|c| {
                let d = (c.pos.distance(pos) - c.radius).max(0.0);
                (d < size).then(|| (c.id, damage * (1.0 - d / size)))
            })
            .collect();
        for (id, dmg) in victims {
            self.damage(id, dmg, by, queue);
        }
    }

    /// Turns a destroyed unit into a wreck: aircraft fall, ships sink, structures burn.
    fn wreck(&mut self, id: EntityId, pos: Vec3, queue: &mut Vec<Event>) {
        if let Some(brain) = self.world.get_brain_component_mut(id) {
            brain.mode = Mode::Wrecked;
            brain.controls = Controls::default();
        }

        queue.push(Event::Explosion {
            pos,
            size: 14.0,
            damage: 0.0,
            by: TeamData::Blue,
        });
        self.emit(ParticleKind::Debris, pos, Vec3::Y * 12.0, 14, 1.4);
    }

    /// Damages aircraft that hit the ground too hard and finishes off falling wrecks.
    fn check_crashes(&mut self, queue: &mut Vec<Event>) {
        for &id in &self.units {
            let sunk = self
                .world
                .get_ship_entity(id)
                .is_some_and(|e| e.brain.mode == Mode::Wrecked && e.pose.pos.y < -14.0);
            if sunk {
                queue.push(Event::Despawn(id));
            }

            let Some(e) = self.world.get_aircraft_entity(id) else {
                continue;
            };
            let impact = e.pilot.impact;
            if e.brain.mode == Mode::Wrecked && e.pilot.landed {
                queue.push(Event::Explosion {
                    pos: e.pose.pos,
                    size: 18.0,
                    damage: 0.0,
                    by: TeamData::Blue,
                });
                queue.push(Event::Despawn(id));
            } else if impact > 9.0 {
                queue.push(Event::Hit {
                    target: id,
                    damage: (impact - 9.0) * 12.0,
                    by: e.team.enemy(),
                });
            }
        }
    }

    /// Spawns `count` particles of `kind` around `pos`, inheriting `vel` plus random spread.
    fn emit(&mut self, kind: ParticleKind, pos: Vec3, vel: Vec3, count: u8, size: f32) {
        let budget = MAX_EFFECTS.saturating_sub(self.effects.len());
        for _ in 0..usize::from(count).min(budget) {
            let id = self.spawn_particle(kind, pos, vel, size);
            self.effects.push(id);
        }
    }

    /// Spawns one particle with randomised spread, life and spin.
    fn spawn_particle(&mut self, kind: ParticleKind, pos: Vec3, vel: Vec3, size: f32) -> EntityId {
        let rng = &mut self.world.states.battlefield.rng;
        let spread = Vec3::new(rng.signed(), rng.signed(), rng.signed());
        let (speed, life) = match kind {
            ParticleKind::Smoke => (3.0, rng.range(2.0, 4.5)),
            ParticleKind::Fire => (size * 1.2 + 4.0, rng.range(0.5, 1.2)),
            ParticleKind::Spark => (18.0, rng.range(0.15, 0.4)),
            ParticleKind::Debris => (14.0, rng.range(1.2, 2.5)),
            ParticleKind::Splash => (6.0, rng.range(0.6, 1.2)),
            ParticleKind::Flash => (0.0, 0.18),
        };
        let particle = ParticleData {
            kind,
            age: 0.0,
            life,
            size: size * rng.range(0.7, 1.3),
            spin: rng.f32(),
        };
        let p = pos + spread * size * 0.3;
        let pose = PoseComponent::new(components::PoseData::at(p, 0.0));
        let motion = MotionComponent::new(components::MotionData {
            vel: vel + spread * speed,
        });

        self.world
            .spawn_effect_with(pose, motion, ParticleComponent::new(particle))
    }
}

/// Number of fire particles for an explosion of `size` metres: two per metre, 4 to 40.
fn burst_count(size: f32) -> u8 {
    let mut count = 4;
    while count < 40 && f32::from(count) < size * 2.0 {
        count += 2;
    }

    count
}

/// Seconds in one tick, re-exported for the game loop.
pub const TICK: f32 = DT;

/// Share of their nominal damage enemy weapons deal to the player's side.
const ENEMY_DAMAGE: f32 = 0.6;

/// Adds rounds to `w` at `per_second` toward `max`, one tick at a time (fractional rates
/// add a round every few ticks).
fn reload(w: &mut components::Weapon, max: u32, per_second: f32, tick: u64) {
    let per_tick = per_second * DT;
    let add = if per_tick >= 1.0 {
        per_tick.round()
    } else {
        let every = (1.0 / per_tick).round().max(1.0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the interval is a small positive whole number of ticks"
        )]
        let every = every as u64;
        if tick.is_multiple_of(every) { 1.0 } else { 0.0 }
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a small positive whole number of rounds"
    )]
    let add = add as u32;
    w.ammo = w.ammo.saturating_add(add).min(max);
}

/// Map-plane positions of the gunnery-range depots, staggered down range from the pad
/// along the gunship's spawn heading.
#[must_use]
pub fn range_sites(base: Vec2) -> [Vec2; 4] {
    let heading = Vec2::new(-0.6_f32.sin(), -0.6_f32.cos());
    let side = Vec2::new(-heading.y, heading.x);
    std::array::from_fn(|i| {
        let across = if i % 2 == 0 { -40.0 } else { 40.0 };
        let down = 900.0 + 90.0 * f32::from(u8::try_from(i).unwrap_or(0));
        base + heading * down + side * across
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_spawns_on_the_pad_and_hovers_up() {
        let terrain = Arc::new(Terrain::generate(1));
        let mut sim = Sim::new(terrain, 7);
        let id = sim.player.expect("player");
        let start = sim.world().get_pose_component(id).expect("pose").pos;
        let up = Controls {
            collective: 1.0,
            ..Controls::default()
        };
        for _ in 0..180 {
            sim.step(up);
        }
        let end = sim.world().get_pose_component(id).expect("pose").pos;
        assert!(end.y > start.y + 20.0, "{start} -> {end}");
        assert_eq!(sim.battlefield().contacts.len(), 1);
    }

    #[test]
    fn explosions_spawn_particles_that_expire() {
        let terrain = Arc::new(Terrain::generate(1));
        let mut sim = Sim::new(terrain, 7);
        sim.world.states.battlefield.events.push(Event::Explosion {
            pos: Vec3::new(0.0, 50.0, 0.0),
            size: 10.0,
            damage: 0.0,
            by: TeamData::Blue,
        });
        sim.resolve_events();
        assert_ne!(sim.effects().len(), 0);
        for _ in 0..600 {
            sim.step(Controls::default());
        }
        assert_eq!(sim.effects().len(), 0);
    }

    #[test]
    fn autopilot_destroys_the_practice_range() {
        let terrain = Arc::new(Terrain::generate(1));
        let mut sim = Sim::new(terrain, 3);
        sim.spawn_range();
        let mut ap = autopilot::Autopilot::new(&sim);
        let mut destroyed = 0;
        let mut fired = std::collections::HashSet::new();
        for _ in 0..(60 * 120) {
            let c = ap.controls(&sim);
            sim.step(c);
            for e in &sim.log {
                match e {
                    Event::Destroyed {
                        team: TeamData::Red,
                        ..
                    } => destroyed += 1,
                    Event::Fired { kind, .. } => {
                        fired.insert(format!("{kind:?}"));
                    }
                    _ => {}
                }
            }
            assert!(sim.player.is_some(), "player died at tick {}", sim.tick);
        }
        assert_eq!(destroyed, 4, "fired {fired:?}");
        assert!(fired.len() >= 2, "only fired {fired:?}");
    }

    /// Hovers the player 120 m over the pad for `seconds` next to an enemy `kind` placed
    /// `dist` metres away, and returns the player's remaining hull fraction.
    fn hull_after_exposure(kind: UnitKind, dist: f32, seconds: u32) -> f32 {
        let terrain = Arc::new(Terrain::generate(1));
        let mut sim = Sim::new(Arc::clone(&terrain), 5);
        let base = terrain.base_center;
        let pad = Vec3::new(base.x, 0.0, base.y);
        let above = pad + Vec3::Y * (terrain.surface(pad.x, pad.z) + 120.0);
        let at = (0..32_u8)
            .map(|i| {
                let a = f32::from(i) * 0.196;
                pad + Vec3::new(a.sin(), 0.0, a.cos()) * dist
            })
            .find(|p| {
                let eye = Vec3::new(p.x, terrain.surface(p.x, p.z) + 4.0, p.z);
                terrain.height(p.x, p.z) > 3.0 && terrain.line_of_sight(eye, above)
            })
            .expect("a site with a clear view of the pad");
        sim.spawn_unit(kind, TeamData::Red, at + Vec3::Y * 60.0, 0.0);
        let hold = steering::Goal {
            target: pad,
            altitude: 120.0,
            speed: 10.0,
            arrive: 50.0,
            face: Some(at),
        };
        for _ in 0..(60 * seconds) {
            let Some(e) = sim
                .player
                .and_then(|id| sim.world().get_aircraft_entity(id))
            else {
                return 0.0;
            };
            let c = steering::fly_to(e.pose, e.motion.vel, &hold, &terrain);
            sim.step(c);
        }
        sim.player
            .and_then(|id| sim.world().get_aircraft_entity(id))
            .map_or(0.0, |e| e.health.fraction())
    }

    #[test]
    fn every_armed_enemy_hurts_a_hovering_player() {
        for (kind, dist) in [
            (UnitKind::Sam, 900.0),
            (UnitKind::Flak, 900.0),
            (UnitKind::Bunker, 500.0),
            (UnitKind::Hind, 1200.0),
            (UnitKind::Fighter, 2000.0),
        ] {
            let hull = hull_after_exposure(kind, dist, 40);
            assert!(hull < 0.95, "{kind:?} left the player at {hull}");
        }
    }

    #[test]
    fn same_seed_plays_out_the_same() {
        let run = || {
            let mut sim = Sim::new(Arc::new(Terrain::generate(2)), 9);
            garrison::garrison(&mut sim, garrison::ALL);
            let mut ap = autopilot::Autopilot::new(&sim);
            let mut log = Vec::new();
            for _ in 0..(60 * 30) {
                let c = ap.controls(&sim);
                sim.step(c);
                log.extend(sim.log.iter().filter_map(|e| match e {
                    Event::Destroyed { kind, pos, .. } => Some(format!("{kind:?}{pos}")),
                    Event::Fired { kind, .. } => Some(format!("{kind:?}")),
                    _ => None,
                }));
            }
            log
        };
        let a = run();
        assert!(!a.is_empty(), "nothing happened");
        assert_eq!(a, run());
    }

    #[test]
    fn a_destroyed_ship_sinks_and_is_removed() {
        let terrain = Arc::new(Terrain::generate(1));
        let mut sim = Sim::new(Arc::clone(&terrain), 1);
        garrison::garrison(&mut sim, garrison::ALL);
        sim.step(Controls::default());
        let ship = sim
            .battlefield()
            .contacts
            .iter()
            .find(|c| c.kind == UnitKind::Frigate)
            .expect("frigate")
            .id;
        let mut queue = Vec::new();
        sim.damage(ship, 1.0e6, TeamData::Blue, &mut queue);
        for event in queue.clone() {
            sim.apply_event(event, &mut queue);
        }

        for _ in 0..(60 * 30) {
            sim.step(Controls::default());
        }

        assert!(
            sim.world().get_ship_entity(ship).is_none(),
            "wreck still afloat"
        );
    }

    #[test]
    fn enemies_lock_on_to_a_gunship_that_attacks_them() {
        use crate::sim::autopilot::{Autopilot, Task};
        use crate::sim::mission::Sortie;

        let (mut sim, _) = Sortie::start(Arc::new(Terrain::generate(1)), 1, 1);
        assert!(!sim.locked_on() && !sim.incoming_missile());
        let mut ap = Autopilot::new(&sim);
        ap.set_task(Task::Destroy(&[UnitKind::Radar]));
        let locked = (0..60 * 180).any(|_| {
            let c = ap.controls(&sim);
            sim.step(c);
            sim.locked_on()
        });
        assert!(locked, "nothing ever tracked the gunship");
    }
}
