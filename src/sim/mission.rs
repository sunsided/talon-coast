//! Missions: what the player is sent to do, and the bookkeeping of one sortie.
//!
//! A mission is a list of objectives completed in order, then a return to base. A sortie
//! tracks progress, kills and the reserve of gunships; it wins when the last objective is
//! met and fails once every gunship is lost.
//!
//! ```mermaid
//! stateDiagram-v2
//!     [*] --> Running
//!     Running --> Running: objective met / gunship lost with reserves
//!     Running --> Won: last objective met
//!     Running --> Lost: last gunship lost
//! ```

use std::sync::Arc;

use glam::Vec3;

use crate::sim::Sim;
use crate::sim::battlefield::{Contact, Event};
use crate::sim::components::{TeamData, UnitKind};
use crate::sim::ecs::EntityAccess;
use crate::sim::{TICK, garrison};
use crate::terrain::Terrain;

/// One step of a mission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Objective {
    /// Destroy every enemy unit of these kinds.
    Destroy(&'static str, &'static [UnitKind]),
    /// Land back on the base pad.
    Return,
}

impl Objective {
    /// Short HUD label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Destroy(label, _) => label,
            Self::Return => "RETURN TO BASE",
        }
    }
}

/// A mission definition.
#[derive(Debug, Clone, Copy)]
pub struct Mission {
    /// Code name shown on the title and briefing screens.
    pub name: &'static str,
    /// Briefing text, one line per entry.
    pub briefing: &'static [&'static str],
    /// Objectives, completed in order.
    pub objectives: &'static [Objective],
    /// Enemy forces deployed from the garrison; empty for the gunnery range instead.
    pub forces: &'static [UnitKind],
}

/// The campaign, in order.
pub const MISSIONS: [Mission; 6] = [
    Mission {
        name: "RANGE DAY",
        briefing: &[
            "FOUR SUPPLY DEPOTS STAND ON THE RANGE NORTH-WEST",
            "OF THE PAD. DESTROY THEM WITH GUN, ROCKETS AND",
            "MISSILES, THEN SET HER DOWN ON THE PAD AGAIN.",
        ],
        objectives: &[
            Objective::Destroy("DESTROY THE DEPOTS", &[UnitKind::Depot]),
            Objective::Return,
        ],
        forces: &[],
    },
    Mission {
        name: "BLIND THE COAST",
        briefing: &[
            "THE ENEMY HOLDS THE CITY. A RADAR ON HIGH GROUND",
            "WATCHES THE STRAIT AND CUES THEIR SAM BELT.",
            "TAKE OUT THE RADAR FIRST, THEN EVERY SAM SITE.",
            "TWO HELICOPTERS GUARD THE SITES.",
        ],
        objectives: &[
            Objective::Destroy("DESTROY THE RADAR", &[UnitKind::Radar]),
            Objective::Destroy("DESTROY THE SAM SITES", &[UnitKind::Sam]),
            Objective::Return,
        ],
        forces: &[UnitKind::Radar, UnitKind::Sam, UnitKind::Hind],
    },
    Mission {
        name: "CLEAR SKIES",
        briefing: &[
            "TWO HELICOPTERS AND A FIGHTER HOLD THE AIR OVER",
            "THE CITY, VECTORED BY THE RADAR ON THE HILL.",
            "SHOOT THEM ALL DOWN. KEEP CLEAR OF THE FLAK.",
        ],
        objectives: &[
            Objective::Destroy(
                "SHOOT DOWN THE AIR PATROL",
                &[UnitKind::Hind, UnitKind::Fighter],
            ),
            Objective::Return,
        ],
        forces: &[
            UnitKind::Radar,
            UnitKind::Flak,
            UnitKind::Hind,
            UnitKind::Fighter,
        ],
    },
    Mission {
        name: "HARBOUR STRIKE",
        briefing: &[
            "A MISSILE FRIGATE AND TWO PATROL BOATS GUARD",
            "THE APPROACHES. SINK THEM. THE FRIGATE CARRIES",
            "FLAK AND SAMS, AND A FIGHTER FLIES TOP COVER.",
            "STAY LOW AND USE YOUR MISSILES.",
        ],
        objectives: &[
            Objective::Destroy(
                "SINK THE FLOTILLA",
                &[UnitKind::Frigate, UnitKind::PatrolBoat],
            ),
            Objective::Return,
        ],
        forces: &[
            UnitKind::Radar,
            UnitKind::Frigate,
            UnitKind::PatrolBoat,
            UnitKind::Fighter,
        ],
    },
    Mission {
        name: "BUNKER LINE",
        briefing: &[
            "A LINE OF BUNKERS FACES OUR BASE, SUPPLIED FROM",
            "TWO DEPOTS IN THE CITY. CRACK THE BUNKERS, THEN",
            "CUT THEIR SUPPLY. FLAK COVERS THE CITY.",
        ],
        objectives: &[
            Objective::Destroy("DESTROY THE BUNKERS", &[UnitKind::Bunker]),
            Objective::Destroy("DESTROY THE DEPOTS", &[UnitKind::Depot]),
            Objective::Return,
        ],
        forces: &[UnitKind::Bunker, UnitKind::Depot, UnitKind::Flak],
    },
    Mission {
        name: "HAMMERFALL",
        briefing: &[
            "FINAL STRIKE ON THE CITY. SILENCE THE FLAK, THEN",
            "BREAK THE BUNKER LINE AND BURN THE DEPOTS.",
            "EVERYTHING THEY HAVE LEFT IS UP.",
        ],
        objectives: &[
            Objective::Destroy("SILENCE THE FLAK", &[UnitKind::Flak]),
            Objective::Destroy(
                "DESTROY BUNKERS AND DEPOTS",
                &[UnitKind::Bunker, UnitKind::Depot],
            ),
            Objective::Return,
        ],
        forces: garrison::ALL,
    },
];

/// Gunships available per sortie, the one flying included.
pub const GUNSHIPS: u8 = 3;

/// Seconds between losing a gunship and launching the next.
const RELAUNCH_DELAY: f32 = 4.0;

/// How a sortie stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Still flying.
    Running,
    /// Every objective met.
    Won,
    /// Every gunship lost.
    Lost,
}

/// Progress of one flight of a mission.
#[derive(Debug, Clone)]
pub struct Sortie {
    /// Index into [`MISSIONS`].
    pub index: usize,
    /// Index of the objective being worked on; equals the objective count once won.
    pub step: usize,
    /// Gunships left, the one flying included.
    pub gunships: u8,
    /// Enemy units destroyed so far.
    pub kills: u32,
    /// Seconds flown.
    pub elapsed: f32,
    /// How it stands.
    pub outcome: Outcome,
    /// Seconds since the flying gunship was lost.
    downed: f32,
}

impl Sortie {
    /// Builds the world for mission `index` (wrapped into range) and starts its sortie.
    #[must_use]
    pub fn start(terrain: Arc<Terrain>, seed: u64, index: usize) -> (Sim, Self) {
        let index = index % MISSIONS.len();
        let mut sim = Sim::new(terrain, seed);
        let forces = MISSIONS[index].forces;
        if forces.is_empty() {
            sim.spawn_range();
        } else {
            garrison::garrison(&mut sim, forces);
        }

        let sortie = Self {
            index,
            step: 0,
            gunships: GUNSHIPS,
            kills: 0,
            elapsed: 0.0,
            outcome: Outcome::Running,
            downed: 0.0,
        };
        (sim, sortie)
    }

    /// The mission being flown.
    #[must_use]
    pub fn mission(&self) -> &'static Mission {
        &MISSIONS[self.index]
    }

    /// The objective being worked on, if the mission is still running.
    #[must_use]
    pub fn objective(&self) -> Option<Objective> {
        if self.outcome != Outcome::Running {
            return None;
        }

        self.mission().objectives.get(self.step).copied()
    }

    /// Updates progress after a simulation tick: counts kills, ticks off objectives,
    /// relaunches lost gunships and decides the outcome.
    pub fn update(&mut self, sim: &mut Sim) {
        if self.outcome != Outcome::Running {
            return;
        }

        self.elapsed += TICK;
        self.kills += kills(&sim.log);
        while self.objective().is_some_and(|o| met(o, sim)) {
            self.step += 1;
        }

        if self.step >= self.mission().objectives.len() {
            self.outcome = Outcome::Won;
            return;
        }

        self.relaunch(sim);
    }

    /// Launches a new gunship a few seconds after one was lost, or fails the sortie when
    /// none are left.
    fn relaunch(&mut self, sim: &mut Sim) {
        if sim.player.is_some() {
            self.downed = 0.0;
            return;
        }

        if self.downed == 0.0 {
            self.gunships = self.gunships.saturating_sub(1);
        }

        if self.gunships == 0 {
            self.outcome = Outcome::Lost;
            return;
        }

        self.downed += TICK;
        if self.downed > RELAUNCH_DELAY {
            sim.spawn_player();
            self.downed = 0.0;
        }
    }
}

/// Living enemy units the objective `o` still needs destroyed.
pub fn remaining(o: Objective, sim: &Sim) -> impl Iterator<Item = &Contact> {
    let kinds: &[UnitKind] = match o {
        Objective::Destroy(_, kinds) => kinds,
        Objective::Return => &[],
    };
    sim.battlefield()
        .living(TeamData::Red)
        .filter(move |c| kinds.contains(&c.kind))
}

/// Whether objective `o` is met.
fn met(o: Objective, sim: &Sim) -> bool {
    match o {
        Objective::Destroy(..) => remaining(o, sim).next().is_none(),
        Objective::Return => on_pad(sim),
    }
}

/// Whether the player's gunship has landed on the base pad.
#[must_use]
pub fn on_pad(sim: &Sim) -> bool {
    let base = sim.battlefield().terrain.base_center;
    sim.player
        .and_then(|id| sim.world().get_aircraft_entity(id))
        .is_some_and(|e| {
            let at = Vec3::new(base.x, e.pose.pos.y, base.y);
            e.pilot.landed && e.pose.pos.distance(at) < 60.0
        })
}

/// Enemy units destroyed in the last tick.
fn kills(log: &[Event]) -> u32 {
    let n = log
        .iter()
        .filter(|e| {
            matches!(
                e,
                Event::Destroyed {
                    team: TeamData::Red,
                    ..
                }
            )
        })
        .count();
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mission_ends_with_a_return_and_has_targets_on_the_map() {
        let terrain = Arc::new(Terrain::generate(1));
        for (i, m) in MISSIONS.iter().enumerate() {
            assert_eq!(m.objectives.last(), Some(&Objective::Return), "{}", m.name);
            let (mut sim, _) = Sortie::start(Arc::clone(&terrain), 1, i);
            sim.step(crate::sim::controls::Controls::default());
            for &o in m.objectives {
                if let Objective::Destroy(label, _) = o {
                    assert!(
                        remaining(o, &sim).next().is_some(),
                        "{label}: nothing to destroy"
                    );
                }
            }
        }
    }

    #[test]
    fn losing_every_gunship_fails_the_sortie() {
        let terrain = Arc::new(Terrain::generate(1));
        let (mut sim, mut sortie) = Sortie::start(terrain, 1, 0);
        for _ in 0..(60 * 30) {
            if let Some(id) = sim.player {
                sim.world.despawn_by_id(id).ok();
                sim.units.retain(|&u| u != id);
                sim.player = None;
            }
            sim.step(crate::sim::controls::Controls::default());
            sortie.update(&mut sim);
        }
        assert_eq!(sortie.outcome, Outcome::Lost);
        assert_eq!(sortie.gunships, 0);
    }

    /// Flies mission `index` on autopilot for up to `seconds` and returns the sortie.
    fn fly_on_autopilot(index: usize, seconds: u32) -> Sortie {
        use crate::sim::autopilot::{Autopilot, Task};

        let (mut sim, mut sortie) = Sortie::start(Arc::new(Terrain::generate(1)), 1, index);
        let mut ap = Autopilot::new(&sim);
        for _ in 0..(60 * seconds) {
            ap.set_task(match sortie.objective() {
                Some(Objective::Destroy(_, kinds)) => Task::Destroy(kinds),
                Some(Objective::Return) => Task::Return,
                None => Task::Patrol,
            });
            let c = ap.controls(&sim);
            sim.step(c);
            sortie.update(&mut sim);
            if sortie.outcome != Outcome::Running {
                break;
            }
        }
        sortie
    }

    #[test]
    fn autopilot_never_scrapes_the_ground_away_from_the_pad() {
        use crate::sim::autopilot::{Autopilot, Task};

        let (mut sim, mut sortie) = Sortie::start(Arc::new(Terrain::generate(1)), 1, 0);
        let base = sim.battlefield().terrain.base_center;
        let mut ap = Autopilot::new(&sim);
        ap.set_task(Task::Destroy(&[UnitKind::Depot]));
        // One minute at 60 ticks a second: long enough to cross the ridge to the range.
        for _ in 0..(60 * 60) {
            let c = ap.controls(&sim);
            sim.step(c);
            sortie.update(&mut sim);
            let e = sim
                .world()
                .get_aircraft_entity(sim.player.unwrap())
                .unwrap();
            let p = e.pose.pos;
            let away = glam::Vec2::new(p.x, p.z).distance(base) > 60.0;
            assert!(!(away && e.pilot.landed), "scraped the ground at {p:?}");
        }
    }

    #[test]
    fn autopilot_wins_the_lighter_missions() {
        for index in [0, 1, 2, 4] {
            let sortie = fly_on_autopilot(index, 900);
            assert_eq!(
                sortie.outcome,
                Outcome::Won,
                "{}: {sortie:?}",
                MISSIONS[index].name
            );
        }
    }
}
