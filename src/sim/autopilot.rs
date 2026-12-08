//! The player's autopilot: flies and fights the gunship on its own, for autonomous play
//! and demos.
//!
//! It works on a [`Task`]: patrol a route, hunt down the units a mission objective names,
//! or fly home and land. Armed enemies close by are fought first, and a chosen target is
//! kept until it dies or slips out of reach. An attack run hovers at a stand-off point
//! with the nose on the target and opens up with whatever suits the range. Incoming
//! missiles are dodged by breaking across their path down into the ground clutter.

use glam::{Quat, Vec2, Vec3};

use crate::sim::Sim;
use crate::sim::battlefield::Contact;
use crate::sim::components::{ArsenalData, HealthData, PoseData, TeamData, UnitKind, Weapon};
use crate::sim::controls::Controls;
use crate::sim::ecs::EntityAccess;
use crate::sim::spawn;
use crate::sim::steering::{Goal, fly_to};
use sillyecs::EntityId;

/// Range at which the autopilot breaks off its route to attack, in metres.
const ENGAGE_RANGE: f32 = 2200.0;

/// Distance the autopilot tries to keep from its target while attacking, in metres.
const STANDOFF: f32 = 650.0;

/// Autopilot memory: the patrol route and progress along it.
#[derive(Debug, Clone)]
pub struct Autopilot {
    /// Patrol waypoints on the ground plane.
    route: Vec<Vec2>,
    /// Index of the waypoint being flown to.
    leg: usize,
    /// What the autopilot works on.
    task: Task,
    /// The enemy currently being fought, kept until it dies or slips out of reach.
    focus: Option<EntityId>,
    /// Flying home to repair and rearm on the pad, until fully serviced.
    servicing: bool,
    /// Seconds the focus has been hidden behind terrain.
    blind: f32,
}

/// The autopilot's job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    /// Fly the patrol route, attacking whatever comes within reach.
    Patrol,
    /// Hunt down every enemy of these kinds, fending off other threats on the way.
    Destroy(&'static [UnitKind]),
    /// Fly home and land on the pad.
    Return,
}

impl Autopilot {
    /// A patrol around the main island: base, city, mountains, west coast.
    #[must_use]
    pub fn new(sim: &Sim) -> Self {
        let t = &sim.battlefield().terrain;
        let route = vec![
            t.city_center + Vec2::new(-200.0, -300.0),
            t.city_center + Vec2::new(300.0, 200.0),
            Vec2::new(900.0, -600.0),
            Vec2::new(-300.0, -1100.0),
            t.base_center + Vec2::new(-200.0, -300.0),
        ];
        Self {
            route,
            leg: 0,
            task: Task::Patrol,
            focus: None,
            servicing: false,
            blind: 0.0,
        }
    }

    /// Replaces the patrol route, e.g. with a mission's waypoints.
    pub fn set_route(&mut self, route: Vec<Vec2>) {
        if !route.is_empty() {
            self.route = route;
            self.leg = 0;
        }
    }

    /// Controls for this tick, or neutral input when the player has no aircraft.
    pub fn controls(&mut self, sim: &Sim) -> Controls {
        let Some(e) = sim
            .player
            .and_then(|id| sim.world().get_aircraft_entity(id))
        else {
            return Controls::default();
        };
        let (pose, vel) = (e.pose, e.motion.vel);
        self.servicing = needs_service(**e.health, e.arsenal, self.servicing);
        if let Some(missile) = incoming(sim, pose.pos) {
            return evade(pose, vel, missile, sim);
        }

        if self.servicing {
            self.focus = None;
            return land(pose, vel, sim);
        }

        if let Some(t) = self.choose_target(sim, pose.pos) {
            return attack(pose, vel, t, sim);
        }

        match self.task {
            Task::Patrol => self.patrol(pose, vel, sim),
            Task::Destroy(kinds) => match nearest_of(sim, pose.pos, kinds) {
                Some(objective) => transit(pose, vel, objective.pos, sim),
                None => land(pose, vel, sim),
            },
            Task::Return => land(pose, vel, sim),
        }
    }

    /// The enemy to fight now. Threats come first (aircraft close by, then defences that
    /// can reach the gunship); the current focus is kept unless a more urgent threat
    /// appears or it has been hidden behind terrain for a few seconds. Without threats,
    /// the nearest objective target (or, on patrol, any enemy) within engagement range.
    fn choose_target<'s>(&mut self, sim: &'s Sim, pos: Vec3) -> Option<&'s Contact> {
        let bf = sim.battlefield();
        let threat = most_urgent_threat(sim, pos);
        let kept = self
            .focus
            .and_then(|id| bf.contact(id))
            .filter(|c| c.alive && c.pos.distance(pos) < ENGAGE_RANGE * 1.2)
            .filter(|_| self.blind < BLIND_LIMIT)
            .filter(|c| urgency(c, pos, bf) <= threat.map_or(u8::MAX, |t| urgency(t, pos, bf)));
        let chosen = kept.or(threat).or_else(|| {
            let kinds = match self.task {
                Task::Patrol => &[][..],
                Task::Destroy(kinds) => kinds,
                Task::Return => return None,
            };
            nearest_of(sim, pos, kinds).filter(|c| c.pos.distance(pos) < ENGAGE_RANGE)
        });
        if chosen.map(|c| c.id) != self.focus {
            self.blind = 0.0;
        }

        let visible = chosen.is_some_and(|c| bf.terrain.line_of_sight(pos, c.pos));
        self.blind = if visible {
            0.0
        } else {
            self.blind + crate::sim::TICK
        };
        self.focus = chosen.map(|c| c.id);
        chosen
    }

    /// Sets what the autopilot works on.
    pub fn set_task(&mut self, task: Task) {
        self.task = task;
    }

    /// Follows the route, advancing to the next waypoint on arrival.
    fn patrol(&mut self, pose: &PoseData, vel: Vec3, sim: &Sim) -> Controls {
        let pos = pose.pos;
        if Vec2::new(pos.x, pos.z).distance(self.route[self.leg]) < 120.0 {
            self.leg = (self.leg + 1) % self.route.len();
        }

        let wp = self.route[self.leg];
        let goal = Goal {
            target: Vec3::new(wp.x, 0.0, wp.y),
            altitude: 70.0,
            speed: 55.0,
            arrive: 60.0,
            face: None,
        };
        fly_to(pose, vel, &goal, &sim.battlefield().terrain)
    }
}

/// Whether the gunship should go home (or stay on the pad) for repairs and ammunition:
/// it leaves when badly hurt or out of heavy ordnance and stays until whole again.
fn needs_service(health: HealthData, arsenal: &ArsenalData, servicing: bool) -> bool {
    let full = spawn::arsenal(UnitKind::Gunship);
    let ammo = |w: Option<Weapon>| w.map_or(0, |w| w.ammo);
    let topped_up = ammo(arsenal.rockets) >= ammo(full.rockets)
        && ammo(arsenal.missiles) >= ammo(full.missiles)
        && ammo(arsenal.gun) >= ammo(full.gun);
    if servicing {
        return health.fraction() < 0.98 || !topped_up;
    }

    let dry = ammo(arsenal.rockets) == 0 && ammo(arsenal.missiles) == 0;
    health.fraction() < 0.35 || dry || ammo(arsenal.gun) < 100
}

/// The nearest living enemy of one of `kinds` (any kind when empty).
fn nearest_of<'s>(sim: &'s Sim, pos: Vec3, kinds: &[UnitKind]) -> Option<&'s Contact> {
    sim.battlefield()
        .living(TeamData::Red)
        .filter(|c| kinds.is_empty() || kinds.contains(&c.kind))
        .min_by(|a, b| a.pos.distance(pos).total_cmp(&b.pos.distance(pos)))
}

/// Cruises toward `to` at nap-of-the-earth height, under the air-defence radars.
fn transit(pose: &PoseData, vel: Vec3, to: Vec3, sim: &Sim) -> Controls {
    let goal = Goal {
        target: to,
        altitude: 9.0,
        speed: 60.0,
        arrive: 300.0,
        face: None,
    };
    fly_to(pose, vel, &goal, &sim.battlefield().terrain)
}

/// Seconds a focus may stay hidden behind terrain before the autopilot gives up on it.
const BLIND_LIMIT: f32 = 4.0;

/// How urgently `c` must be fought, lower first: 0 for aircraft within 1.5 km, 1 for
/// defences that can reach the gunship and see it, [`u8::MAX`] for everything else.
fn urgency(c: &Contact, pos: Vec3, bf: &crate::sim::battlefield::BattlefieldState) -> u8 {
    let dist = c.pos.distance(pos);
    if c.kind.is_air() {
        return if dist < 1500.0 { 0 } else { u8::MAX };
    }

    let reach = match c.kind {
        UnitKind::Bunker | UnitKind::PatrolBoat => 950.0,
        UnitKind::Flak => 1500.0,
        UnitKind::Sam | UnitKind::Frigate => 2400.0,
        _ => 0.0,
    };
    if dist < reach && bf.terrain.line_of_sight(pos, c.pos) {
        1
    } else {
        u8::MAX
    }
}

/// The most urgent threat to the gunship, nearest first within the same urgency.
fn most_urgent_threat(sim: &Sim, pos: Vec3) -> Option<&Contact> {
    let bf = sim.battlefield();
    bf.living(TeamData::Red)
        .map(|c| (urgency(c, pos, bf), c))
        .filter(|(u, _)| *u < u8::MAX)
        .min_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1.pos.distance(pos).total_cmp(&b.1.pos.distance(pos)))
        })
        .map(|(_, c)| c)
}

/// Flies to the base pad and sets down, descending as the pad gets close.
fn land(pose: &PoseData, vel: Vec3, sim: &Sim) -> Controls {
    let base = sim.battlefield().terrain.base_center;
    let pad = Vec3::new(base.x, 0.0, base.y);
    let dist = Vec2::new(pose.pos.x - pad.x, pose.pos.z - pad.z).length();
    let goal = Goal {
        target: pad,
        altitude: ((dist - 25.0) * 0.12).clamp(-4.0, 60.0),
        speed: 55.0,
        arrive: 400.0,
        face: None,
    };
    fly_to(pose, vel, &goal, &sim.battlefield().terrain)
}

/// The nearest enemy guided missile within 900 m still closing on the player, if any
/// (one that lost track flies off and is ignored).
fn incoming(sim: &Sim, pos: Vec3) -> Option<(Vec3, Vec3)> {
    let world = sim.world();
    sim.shots()
        .iter()
        .filter_map(|&id| world.get_shot_entity(id))
        .filter(|s| s.projectile.team == TeamData::Red && s.projectile.target == sim.player)
        .map(|s| (s.pose.pos, s.motion.vel))
        .filter(|(p, v)| {
            p.distance(pos) < 900.0
                && (pos - *p).normalize_or_zero().dot(v.normalize_or_zero()) > 0.8
        })
        .min_by(|a, b| a.0.distance(pos).total_cmp(&b.0.distance(pos)))
}

/// Breaks away from an incoming missile: hard turn across its path, down into the
/// ground clutter where it loses track more easily.
fn evade(pose: &PoseData, vel: Vec3, missile: (Vec3, Vec3), sim: &Sim) -> Controls {
    let (at, mv) = missile;
    let across = mv.cross(Vec3::Y).normalize_or(Vec3::X);
    let side = if across.dot(pose.pos - at) >= 0.0 {
        across
    } else {
        -across
    };
    let goal = Goal {
        target: pose.pos + side * 600.0,
        altitude: 6.0,
        speed: 70.0,
        arrive: 50.0,
        face: None,
    };
    fly_to(pose, vel, &goal, &sim.battlefield().terrain)
}

/// The lowest hover height above the ground (from a few candidates) at which the
/// stand-off point has a clear line of sight to the target; failing all, a height that
/// looks down on it.
fn firing_height(standoff: Vec3, target: Vec3, sim: &Sim) -> f32 {
    let terrain = &sim.battlefield().terrain;
    let ground = terrain.surface(standoff.x, standoff.z);
    // The last candidate looks down on the target, for radars on mountain tops.
    let above = (target.y + 40.0 - ground).max(150.0);
    [30.0, 60.0, 100.0, 150.0, above]
        .into_iter()
        .find(|h| terrain.line_of_sight(Vec3::new(standoff.x, ground + h, standoff.z), target))
        .unwrap_or(above)
}

/// An attack run on `t`: hold a stand-off point with the nose on the target and fire
/// whatever suits the range once aligned.
fn attack(pose: &PoseData, vel: Vec3, t: &Contact, sim: &Sim) -> Controls {
    let to = t.pos - pose.pos;
    let flat = Vec3::new(to.x, 0.0, to.z);
    // Sidestep slowly around the target so return fire has to lead a moving target.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a sway angle needs no f64 precision"
    )]
    let sway = Quat::from_rotation_y(0.3 * (sim.time() * 0.2).sin() as f32);
    let standoff = t.pos - sway * flat.normalize_or(Vec3::Z) * STANDOFF;
    // Point the nose at whatever the fire-control system has locked: usually the focus,
    // sometimes a nearer enemy in the way, which is worth hitting too.
    let locked = sim
        .battlefield()
        .player_lock
        .and_then(|id| sim.battlefield().contact(id));
    let goal = Goal {
        target: standoff,
        altitude: firing_height(standoff, t.pos, sim),
        speed: 40.0,
        arrive: 200.0,
        face: Some(locked.map_or(t.pos, |l| l.pos)),
    };
    let mut c = fly_to(pose, vel, &goal, &sim.battlefield().terrain);
    let Some(locked) = locked else {
        return c;
    };
    let aim = locked.pos - pose.pos;
    let dist = aim.length();
    // Cosine of the angle between the nose and the locked enemy; each weapon needs it
    // within its aim assist cone (missiles steer themselves).
    let on_nose = aim.normalize_or_zero().dot(pose.forward());
    let level = pose.roll.abs() < 0.25;
    // Missiles for distant ground targets and for aircraft at any range.
    let worth_a_missile = dist > 600.0 || locked.kind.is_air();
    c.missile = on_nose > 0.985 && worth_a_missile && sim.tick.is_multiple_of(90);
    // Rockets in short ripples, not one long stream.
    c.rockets = on_nose > 0.997 && level && dist < 1000.0 && sim.tick % 90 < 24;
    c.gun = on_nose > 0.9905 && dist < 850.0;
    c
}
