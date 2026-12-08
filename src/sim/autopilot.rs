//! The player's autopilot: flies and fights the gunship on its own, for autonomous play
//! and demos.
//!
//! It patrols a route; whenever the fire-control system has a locked target in reach it
//! turns into an attack run: hover-taxi toward a stand-off point, keep the nose on the
//! target, and open up with missiles first, then rockets and gun as the range closes.

use glam::{Vec2, Vec3};

use crate::sim::Sim;
use crate::sim::battlefield::Contact;
use crate::sim::components::{PoseData, TeamData};
use crate::sim::controls::Controls;
use crate::sim::ecs::EntityAccess;
use crate::sim::steering::{Goal, fly_to};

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
        Self { route, leg: 0 }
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
        let target = pick_target(sim, e.pose.pos);
        match target {
            Some(t) => attack(e.pose, e.motion.vel, t, sim),
            None => self.patrol(e.pose, e.motion.vel, sim),
        }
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

/// The locked target if any, else the nearest living enemy within engagement range (the
/// autopilot turns toward it, and the fire-control system then locks it).
fn pick_target(sim: &Sim, pos: Vec3) -> Option<&Contact> {
    let bf = sim.battlefield();
    let in_reach = |c: &&Contact| c.alive && c.pos.distance(pos) < ENGAGE_RANGE;
    bf.player_lock
        .and_then(|id| bf.contact(id))
        .filter(in_reach)
        .or_else(|| {
            bf.living(TeamData::Red)
                .filter(in_reach)
                .min_by(|a, b| a.pos.distance(pos).total_cmp(&b.pos.distance(pos)))
        })
}

/// An attack run on `t`: hold a stand-off point with the nose on the target and fire
/// whatever suits the range once aligned.
fn attack(pose: &PoseData, vel: Vec3, t: &Contact, sim: &Sim) -> Controls {
    let to = t.pos - pose.pos;
    let flat = Vec3::new(to.x, 0.0, to.z);
    let dist = flat.length();
    let standoff = t.pos - flat.normalize_or(Vec3::Z) * STANDOFF;
    let goal = Goal {
        target: standoff,
        altitude: 45.0,
        speed: 40.0,
        arrive: 200.0,
        face: Some(t.pos),
    };
    let mut c = fly_to(pose, vel, &goal, &sim.battlefield().terrain);
    let aligned = to.normalize_or_zero().dot(pose.forward()) > 0.985;
    let level = pose.roll.abs() < 0.25;
    c.missile = aligned && dist > 700.0 && sim.tick.is_multiple_of(90);
    // Rockets in short ripples, not one long stream.
    c.rockets = aligned && level && dist < 1000.0 && sim.tick % 120 < 12;
    c.gun = aligned && dist < 850.0;
    c
}
