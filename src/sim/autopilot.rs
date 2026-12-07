//! The player's autopilot: flies the gunship on its own for autonomous play and demos.

use glam::{Vec2, Vec3};

use crate::sim::Sim;
use crate::sim::controls::Controls;
use crate::sim::ecs::EntityAccess;
use crate::sim::steering::{Goal, fly_to};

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

    /// Controls for this tick, or neutral input when the player has no aircraft.
    pub fn controls(&mut self, sim: &Sim) -> Controls {
        let Some(e) = sim
            .player
            .and_then(|id| sim.world().get_aircraft_entity(id))
        else {
            return Controls::default();
        };
        let pos = e.pose.pos;
        let wp = self.route[self.leg];
        if Vec2::new(pos.x, pos.z).distance(wp) < 120.0 {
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
        fly_to(e.pose, e.motion.vel, &goal, &sim.battlefield().terrain)
    }
}
