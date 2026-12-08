//! The `Think` system: turns each brain's situation into [`Controls`].
//!
//! Every armed unit runs the same loop: *sense* (pick the nearest visible enemy in
//! range), *lock* (keep it in view long enough), *act* (fire the weapons that reach it).
//! Aircraft also steer: helicopters hover at a stand-off point with the nose on the
//! target, fighters make high-speed gun and missile passes and break away.
//!
//! ```mermaid
//! stateDiagram-v2
//!     Patrol --> Attack: enemy sensed
//!     Attack --> Patrol: enemy lost
//!     Attack --> Evade: fighter overshoots
//!     Evade --> Patrol: timer expired
//! ```

use glam::Vec3;
use sillyecs::EntityId;

use crate::sim::battlefield::{BattlefieldState, Contact, DT};
use crate::sim::components::{
    ArsenalData, BodyData, BrainData, Mode, PoseData, TeamData, UnitKind, WeaponKind,
};
use crate::sim::controls::Controls;
use crate::sim::ecs::{ApplyThinkSystem, ArsenalComponent, BodyComponent, BrainComponent};
use crate::sim::ecs::{PoseComponent, TeamComponent, ThinkSystem};
use crate::sim::flight::wrap_angle;
use crate::sim::steering::{Goal, fly_to, yaw_toward};
use crate::sim::weapons::spec;

/// Seconds a target must stay in view before guns open fire.
const GUN_LOCK: f32 = 0.8;

/// Seconds a target must stay in view before a guided missile launches.
const MISSILE_LOCK: f32 = 2.5;

/// Height above the ground below which anti-aircraft sensors cannot track an aircraft.
const RADAR_FLOOR: f32 = 12.0;

impl ApplyThinkSystem for ThinkSystem {
    type Error = std::convert::Infallible;

    fn apply_single(
        &mut self,
        battlefield: &mut BattlefieldState,
        entity: EntityId,
        pose: &PoseComponent,
        team: &TeamComponent,
        body: &BodyComponent,
        arsenal: &ArsenalComponent,
        brain: &mut BrainComponent,
    ) {
        let b: &mut BrainData = brain;
        match b.mode {
            Mode::Player => {
                b.controls = battlefield.player;
                b.target = battlefield.player_lock;
            }
            Mode::Wrecked => b.controls = Controls::default(),
            Mode::Patrol | Mode::Attack | Mode::Evade => {
                let me = Me {
                    id: entity,
                    pose,
                    team: **team,
                    body: **body,
                    arsenal,
                };
                think(&me, b, battlefield);
            }
        }
    }
}

/// The thinking unit's own situation.
struct Me<'a> {
    /// Its entity.
    id: EntityId,
    /// Where it is.
    pose: &'a PoseData,
    /// Its side.
    team: TeamData,
    /// What it is.
    body: BodyData,
    /// Its weapons.
    arsenal: &'a ArsenalData,
}

/// Senses, locks and picks this tick's controls for an AI unit.
fn think(me: &Me<'_>, brain: &mut BrainData, bf: &BattlefieldState) {
    let target = acquire(me, brain, bf);
    brain.target = target.map(|t| t.id);
    brain.lock = if target.is_some() {
        brain.lock + DT
    } else {
        0.0
    };
    brain.timer = (brain.timer - DT).max(0.0);
    if brain.mode != Mode::Evade || brain.timer <= 0.0 {
        brain.mode = if target.is_some() {
            Mode::Attack
        } else {
            Mode::Patrol
        };
    }

    let vel = bf.contact(me.id).map_or(Vec3::ZERO, |c| c.vel);
    brain.controls = match me.body.kind {
        UnitKind::Hind => helicopter(me, vel, brain, target, bf),
        UnitKind::Fighter => fighter(me, brain, target, bf),
        _ => Controls::default(),
    };
    if let Some(t) = target {
        triggers(me, brain, t, bf.time);
    }
}

/// Detection range of a unit kind in metres; radar alarm extends it.
fn detection(kind: UnitKind, alarm: bool) -> f32 {
    let (quiet, alerted) = match kind {
        UnitKind::Sam => (1000.0, 2600.0),
        UnitKind::Flak => (1300.0, 1700.0),
        UnitKind::Frigate => (2200.0, 2800.0),
        UnitKind::Hind => (1400.0, 2400.0),
        UnitKind::Fighter => (2600.0, 4000.0),
        UnitKind::Bunker | UnitKind::PatrolBoat => (850.0, 950.0),
        UnitKind::Gunship | UnitKind::Radar | UnitKind::Depot => (0.0, 0.0),
    };
    if alarm { alerted } else { quiet }
}

/// Whether `kind` only engages aircraft that fly above [`RADAR_FLOOR`].
fn anti_air(kind: UnitKind) -> bool {
    matches!(kind, UnitKind::Sam | UnitKind::Flak | UnitKind::Frigate)
}

/// The enemy to engage: the current target while it stays valid, else the nearest valid
/// enemy in sensor range and line of sight.
fn acquire<'a>(me: &Me<'_>, brain: &BrainData, bf: &'a BattlefieldState) -> Option<&'a Contact> {
    let range = detection(me.body.kind, bf.alarm);
    if range <= 0.0 {
        return None;
    }

    let eye = me.pose.pos + Vec3::Y * 4.0;
    let valid = |c: &&Contact| {
        c.alive
            && c.team == me.team.enemy()
            && c.pos.distance(eye) < range
            && (!anti_air(me.body.kind) || airborne(c, bf))
            && bf.terrain.line_of_sight(eye, c.pos)
    };
    if let Some(current) = brain.target.and_then(|id| bf.contact(id)).filter(valid) {
        return Some(current);
    }

    bf.living(me.team.enemy())
        .filter(valid)
        .min_by(|a, b| a.pos.distance(eye).total_cmp(&b.pos.distance(eye)))
}

/// Whether `c` is an aircraft clear of the ground, where air-defence radar can see it.
fn airborne(c: &Contact, bf: &BattlefieldState) -> bool {
    c.kind.is_air() && c.pos.y - bf.terrain.surface(c.pos.x, c.pos.z) > RADAR_FLOOR
}

/// Pulls the triggers of every weapon that reaches `t` once the lock has settled.
/// Aircraft also need their nose on the target for forward-firing weapons.
fn triggers(me: &Me<'_>, brain: &mut BrainData, t: &Contact, time: f64) {
    let dist = me.pose.pos.distance(t.pos);
    let in_range = |w: Option<crate::sim::components::Weapon>| {
        w.is_some_and(|w| w.ammo > 0 && dist < spec(w.kind).range)
    };
    let aligned = !me.body.kind.is_air() || {
        let to = (t.pos - me.pose.pos).normalize_or_zero();
        to.dot(me.pose.forward()) > 0.96
    };
    let c = &mut brain.controls;
    c.gun = brain.lock > GUN_LOCK && aligned && in_range(me.arsenal.gun) && burst(me, time);
    c.rockets = brain.lock > GUN_LOCK * 2.0
        && aligned
        && in_range(me.arsenal.rockets)
        && burst(me, time + 1.5);
    let guided = me
        .arsenal
        .missiles
        .is_some_and(|w| w.kind != WeaponKind::Missile || aligned);
    c.missile = brain.lock > MISSILE_LOCK && guided && in_range(me.arsenal.missiles);
}

/// Whether an AI gunner is inside a firing burst: one second on, two off, with each
/// unit's rhythm offset by its position so a battery does not fire in unison.
fn burst(me: &Me<'_>, time: f64) -> bool {
    let phase = f64::from((me.pose.pos.x * 0.37 + me.pose.pos.z * 0.11).rem_euclid(3.0));
    (time + phase).rem_euclid(3.0) < 1.0
}

/// Enemy helicopter: orbits its post, or hovers at a stand-off point facing the target.
fn helicopter(
    me: &Me<'_>,
    vel: Vec3,
    brain: &BrainData,
    target: Option<&Contact>,
    bf: &BattlefieldState,
) -> Controls {
    let goal = match target {
        Some(t) => {
            let away = Vec3::new(me.pose.pos.x - t.pos.x, 0.0, me.pose.pos.z - t.pos.z);
            Goal {
                target: t.pos + away.normalize_or(Vec3::Z) * 550.0,
                altitude: 45.0,
                speed: 35.0,
                arrive: 150.0,
                face: Some(t.pos),
            }
        }
        None => Goal {
            target: orbit(brain.goal, 500.0, bf.time, 0.04),
            altitude: 70.0,
            speed: 30.0,
            arrive: 80.0,
            face: None,
        },
    };
    fly_to(me.pose, vel, &goal, &bf.terrain)
}

/// Enemy fighter: high orbit over its post, gun and missile passes on the target, and a
/// climbing break-away after each pass.
fn fighter(
    me: &Me<'_>,
    brain: &mut BrainData,
    target: Option<&Contact>,
    bf: &BattlefieldState,
) -> Controls {
    let pos = me.pose.pos;
    let aim = match (brain.mode, target) {
        (Mode::Attack, Some(t)) if pos.distance(t.pos) < 260.0 => {
            brain.mode = Mode::Evade;
            brain.timer = 6.0;
            pos + me.pose.heading() * 2000.0 + Vec3::Y * 400.0
        }
        (Mode::Evade, _) => pos + me.pose.heading() * 2000.0 + Vec3::Y * 300.0,
        (Mode::Attack, Some(t)) => t.pos + t.vel * (pos.distance(t.pos) / 160.0),
        _ => orbit(brain.goal, 1600.0, bf.time, 0.07) + Vec3::Y * 450.0,
    };
    jet_toward(me.pose, aim, bf)
}

/// A point circling `center` at `radius` metres, one lap per `TAU / rate` seconds.
fn orbit(center: Vec3, radius: f32, time: f64, rate: f32) -> Vec3 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "mission clocks stay far below f32 precision limits"
    )]
    let angle = time as f32 * rate + center.x * 0.01;
    center + Vec3::new(angle.cos(), 0.0, angle.sin()) * radius
}

/// Jet controls that bank toward `aim` and pitch to meet it, never below a safe height
/// over the terrain.
fn jet_toward(pose: &PoseData, aim: Vec3, bf: &BattlefieldState) -> Controls {
    let ahead = pose.pos + pose.heading() * 600.0;
    let floor = bf
        .terrain
        .surface(ahead.x, ahead.z)
        .max(bf.terrain.surface(pose.pos.x, pose.pos.z));
    let aim = Vec3::new(aim.x, aim.y.max(floor + 120.0), aim.z);
    let to = aim - pose.pos;
    let yaw_err = wrap_angle(yaw_toward(to) - pose.yaw);
    let want_pitch = (to.y / to.length().max(1.0)).clamp(-0.5, 0.6).asin();
    Controls {
        collective: 0.5,
        roll: (-yaw_err * 2.0).clamp(-1.0, 1.0),
        pitch: (-(want_pitch - pose.pitch) * 3.0).clamp(-1.0, 1.0),
        ..Controls::default()
    }
}
