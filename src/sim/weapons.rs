//! Weapons: the `Fire` system pulls triggers, the `Ballistics` system flies projectiles,
//! guides missiles and detects hits.
//!
//! Projectiles test the segment they travel each tick against every contact's sphere, so
//! fast bullets cannot tunnel through targets. Guided weapons use lead pursuit on the
//! target's snapshot position and velocity.

use glam::Vec3;
use sillyecs::EntityId;

use crate::sim::battlefield::{BattlefieldState, Contact, DT, Event, ShotSpec};
use crate::sim::components::{
    ArsenalData, BodyData, BrainData, Mode, ParticleKind, PoseData, ProjectileData, TeamData,
    UnitKind, Weapon, WeaponKind,
};
use crate::sim::ecs::{
    ApplyBallisticsSystem, ApplyFireSystem, ArsenalComponent, BallisticsSystem, BodyComponent,
    BrainComponent, FireSystem, MotionComponent, PoseComponent, ProjectileComponent, TeamComponent,
};

/// Fixed ballistic and damage numbers of a weapon kind.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spec {
    /// Muzzle speed in metres per second (relative to the shooter).
    pub speed: f32,
    /// Seconds between shots.
    pub cooldown: f32,
    /// Damage on a direct hit.
    pub damage: f32,
    /// Splash radius in metres; zero for none.
    pub splash: f32,
    /// Seconds before the projectile self-destructs.
    pub life: f32,
    /// Random aim error in radians.
    pub spread: f32,
    /// Fraction of gravity that acts on the projectile.
    pub gravity: f32,
    /// Homing turn rate in radians per second; zero for unguided.
    pub turn: f32,
    /// Proximity fuze distance in metres; zero for contact fuzes.
    pub fuze: f32,
    /// Maximum range at which AI shooters open fire, in metres.
    pub range: f32,
}

/// Defaults the weapon constants below override.
const BASE: Spec = Spec {
    speed: 0.0,
    cooldown: 1.0,
    damage: 0.0,
    splash: 0.0,
    life: 1.0,
    spread: 0.0,
    gravity: 0.0,
    turn: 0.0,
    fuze: 0.0,
    range: 1000.0,
};

/// The chin gun and turret machine guns.
const GATLING: Spec = Spec {
    speed: 520.0,
    cooldown: 0.07,
    damage: 7.0,
    life: 2.4,
    spread: 0.009,
    gravity: 0.3,
    range: 900.0,
    ..BASE
};

/// Unguided rocket salvoes.
const ROCKETS: Spec = Spec {
    speed: 230.0,
    cooldown: 0.16,
    damage: 40.0,
    splash: 9.0,
    life: 5.0,
    spread: 0.012,
    gravity: 0.25,
    range: 1100.0,
    ..BASE
};

/// The gunship's fire-and-forget missile.
const MISSILE: Spec = Spec {
    speed: 180.0,
    cooldown: 0.8,
    damage: 150.0,
    splash: 11.0,
    life: 15.0,
    turn: 2.2,
    range: 2600.0,
    ..BASE
};

/// Radar-guided surface-to-air missile.
const SAM_MISSILE: Spec = Spec {
    speed: 230.0,
    cooldown: 6.0,
    damage: 75.0,
    splash: 14.0,
    life: 11.0,
    turn: 1.6,
    fuze: 9.0,
    range: 2400.0,
    ..BASE
};

/// Air-to-air missile carried by fighters.
const AIR_MISSILE: Spec = Spec {
    speed: 260.0,
    cooldown: 5.0,
    damage: 60.0,
    splash: 12.0,
    life: 8.0,
    turn: 2.0,
    fuze: 8.0,
    range: 1800.0,
    ..BASE
};

/// Time-fuzed flak shells.
const FLAK: Spec = Spec {
    speed: 380.0,
    cooldown: 0.55,
    damage: 14.0,
    splash: 16.0,
    life: 4.0,
    spread: 0.01,
    gravity: 0.5,
    fuze: 10.0,
    range: 1500.0,
    ..BASE
};

/// The numbers for `kind`.
#[must_use]
pub fn spec(kind: WeaponKind) -> Spec {
    match kind {
        WeaponKind::Gatling => GATLING,
        WeaponKind::Rockets => ROCKETS,
        WeaponKind::Missile => MISSILE,
        WeaponKind::SamMissile => SAM_MISSILE,
        WeaponKind::AirMissile => AIR_MISSILE,
        WeaponKind::Flak => FLAK,
    }
}

/// Where to aim to hit a target at `target` moving with `target_vel`, from `from` with a
/// projectile of `speed`. First-order lead: one refinement of the flight time.
#[must_use]
pub fn lead(from: Vec3, target: Vec3, target_vel: Vec3, speed: f32) -> Vec3 {
    let t = from.distance(target) / speed.max(1.0);
    let ahead = target + target_vel * t;
    let t = from.distance(ahead) / speed.max(1.0);
    target + target_vel * t
}

/// Muzzle position of `trigger` for the shooter's kind, in world space.
fn muzzle(pose: &PoseData, body: BodyData, kind: WeaponKind, alternate: bool) -> Vec3 {
    let rot = pose.rotation();
    let side = if alternate { 1.0 } else { -1.0 };
    let local = match (body.kind, kind) {
        (UnitKind::Gunship | UnitKind::Hind, WeaponKind::Gatling) => Vec3::new(0.0, -0.9, -4.0),
        (UnitKind::Gunship | UnitKind::Hind, _) => Vec3::new(1.55 * side, -0.35, -1.4),
        (UnitKind::Fighter, _) => Vec3::new(0.0, -0.4, -6.0),
        (UnitKind::Frigate, _) => Vec3::new(0.0, 9.0, -14.0),
        (UnitKind::PatrolBoat, _) => Vec3::new(0.0, 3.0, -4.0),
        _ => Vec3::new(0.0, 4.0, 0.0),
    };
    pose.pos + rot * local
}

/// The direction to fire in: AI shooters aim at the lead point of their target (with
/// gravity drop), the player fires along the boresight with a little aim assist toward
/// the locked target.
fn aim(
    pose: &PoseData,
    brain: &BrainData,
    from: Vec3,
    kind: WeaponKind,
    bf: &BattlefieldState,
) -> Vec3 {
    if brain.mode != Mode::Player {
        return brain
            .target
            .and_then(|id| bf.contact(id))
            .map_or(pose.forward(), |t| ballistic_aim(from, t, kind));
    }

    // The chin gun is harmonised slightly below the nose line.
    let boresight = (pose.forward() - pose.up() * 0.04).normalize();
    let Some(t) = brain.target.and_then(|id| bf.contact(id)) else {
        return boresight;
    };
    let assist: f32 = match kind {
        WeaponKind::Gatling => 0.14,
        WeaponKind::Rockets => 0.06,
        _ => 0.0,
    };
    let to = (lead(from, t.pos, t.vel, spec(kind).speed) - from).normalize_or(boresight);
    if to.dot(boresight) > assist.cos() {
        to
    } else {
        boresight
    }
}

/// Direction from `from` that leads target `t` and compensates for the drop of a `kind`
/// round over its flight time.
fn ballistic_aim(from: Vec3, t: &Contact, kind: WeaponKind) -> Vec3 {
    let s = spec(kind);
    let ahead = lead(from, t.pos, t.vel, s.speed);
    let time = from.distance(ahead) / s.speed.max(1.0);
    let drop = 0.5 * crate::sim::flight::GRAVITY * s.gravity * time * time;
    (ahead + Vec3::Y * drop - from).normalize_or(Vec3::NEG_Z)
}

/// Random unit-ish jitter of `spread` radians around `dir`.
fn jitter(dir: Vec3, spread: f32, bf: &mut BattlefieldState) -> Vec3 {
    if spread <= 0.0 {
        return dir;
    }

    let r = &mut bf.rng;
    let offset = Vec3::new(r.signed(), r.signed(), r.signed()) * spread;
    (dir + offset).normalize_or(dir)
}

impl ApplyFireSystem for FireSystem {
    type Error = std::convert::Infallible;

    fn apply_single(
        &mut self,
        battlefield: &mut BattlefieldState,
        entity: EntityId,
        pose: &PoseComponent,
        team: &TeamComponent,
        brain: &BrainComponent,
        body: &BodyComponent,
        arsenal: &mut ArsenalComponent,
    ) {
        let a: &mut ArsenalData = arsenal;
        let shooter = Shooter {
            id: entity,
            pose,
            team: **team,
            brain,
            body: **body,
        };
        let c = brain.controls;
        let armed = brain.mode != Mode::Wrecked;
        let triggers = [
            (&mut a.gun, c.gun),
            (&mut a.rockets, c.rockets),
            (&mut a.missiles, c.missile),
        ];
        for (slot, pulled) in triggers {
            let Some(weapon) = slot.as_mut() else {
                continue;
            };
            weapon.cooldown = (weapon.cooldown - DT).max(0.0);
            if armed && pulled && weapon.ready() {
                fire(&shooter, weapon, battlefield);
            }
        }
    }
}

/// Who is firing.
struct Shooter<'a> {
    /// The shooter's entity.
    id: EntityId,
    /// Its pose.
    pose: &'a PoseData,
    /// Its side.
    team: TeamData,
    /// Its brain (target, goal, mode).
    brain: &'a BrainData,
    /// Its kind.
    body: BodyData,
}

/// Fires one round of `weapon`: raises the shot and sound events and starts the cooldown.
fn fire(shooter: &Shooter<'_>, weapon: &mut Weapon, bf: &mut BattlefieldState) {
    let s = spec(weapon.kind);
    let guided = s.turn > 0.0;
    if guided && shooter.brain.target.is_none() {
        return;
    }

    let alternate = weapon.ammo.is_multiple_of(2);
    let from = muzzle(shooter.pose, shooter.body, weapon.kind, alternate);
    let base_vel = bf.contact(shooter.id).map_or(Vec3::ZERO, |c| c.vel);
    let dir = if guided {
        // Missiles leave the rail along the nose (or straight up from a launcher) and turn.
        launch_direction(shooter, bf)
    } else {
        // AI gunners are deliberately less precise than the player's fire control.
        let sloppy = shooter.brain.mode != Mode::Player
            && matches!(weapon.kind, WeaponKind::Gatling | WeaponKind::Rockets);
        let spread = if sloppy { s.spread * 3.0 } else { s.spread };
        jitter(
            aim(shooter.pose, shooter.brain, from, weapon.kind, bf),
            spread,
            bf,
        )
    };
    let speed = if guided { s.speed * 0.45 } else { s.speed };
    bf.events.push(Event::Shot(ShotSpec {
        kind: weapon.kind,
        team: shooter.team,
        owner: shooter.id,
        pos: from,
        vel: base_vel + dir * speed,
        target: shooter.brain.target,
    }));
    bf.events.push(Event::Fired {
        kind: weapon.kind,
        pos: from,
    });
    weapon.cooldown = s.cooldown;
    if weapon.ammo != u32::MAX {
        weapon.ammo -= 1;
    }
}

/// Initial direction of a guided missile: steep up from ground launchers, along the nose
/// from aircraft.
fn launch_direction(shooter: &Shooter<'_>, bf: &BattlefieldState) -> Vec3 {
    if shooter.body.kind.is_air() {
        return shooter.pose.forward();
    }

    let goal = shooter
        .brain
        .target
        .and_then(|id| bf.contact(id))
        .map_or(shooter.brain.goal, |t| t.pos);
    let to = (goal - shooter.pose.pos).normalize_or(Vec3::Y);
    (to + Vec3::Y * 1.5).normalize()
}

impl ApplyBallisticsSystem for BallisticsSystem {
    type Error = std::convert::Infallible;

    fn apply_single(
        &mut self,
        battlefield: &mut BattlefieldState,
        entity: EntityId,
        pose: &mut PoseComponent,
        motion: &mut MotionComponent,
        projectile: &mut ProjectileComponent,
    ) {
        let s = spec(projectile.kind);
        let p: &mut ProjectileData = projectile;
        let vel = &mut motion.vel;
        guide(p, &s, pose.pos, vel, battlefield);
        vel.y -= crate::sim::flight::GRAVITY * s.gravity * DT;
        let from = pose.pos;
        let to = from + *vel * DT;
        pose.pos = to;
        pose.yaw = crate::sim::steering::yaw_toward(*vel);
        pose.pitch = (vel.y / vel.length().max(1e-3)).clamp(-1.0, 1.0).asin();
        p.life -= DT;
        trail(p, to, battlefield);
        if let Some(impact) = impact(p, &s, from, to, battlefield) {
            detonate(entity, p, &s, impact, battlefield);
        } else if p.life <= 0.0 {
            expire(entity, p, &s, to, battlefield);
        }
    }
}

/// Steers a guided projectile toward its target with lead pursuit and accelerates it to
/// full speed.
fn guide(p: &ProjectileData, s: &Spec, pos: Vec3, vel: &mut Vec3, bf: &BattlefieldState) {
    if s.turn <= 0.0 {
        return;
    }

    let speed = (vel.length() + s.speed * 0.9 * DT).min(s.speed);
    let tracked = |c: &&Contact| c.alive && !lost_in_clutter(p.kind, c, bf);
    let Some(t) = p.target.and_then(|id| bf.contact(id)).filter(tracked) else {
        *vel = vel.normalize_or(Vec3::Y) * speed;
        return;
    };
    let want = (lead(pos, t.pos, t.vel, speed) - pos).normalize_or(Vec3::Y);
    let have = vel.normalize_or(want);
    let angle = have.angle_between(want);
    let max_turn = s.turn * DT;
    let dir = if angle <= max_turn {
        want
    } else {
        have.lerp(want, max_turn / angle).normalize_or(want)
    };
    *vel = dir * speed;
}

/// Whether an anti-aircraft seeker loses `c` against the ground: radar and heat seekers
/// cannot pick a helicopter out of the clutter below about 10 m.
fn lost_in_clutter(kind: WeaponKind, c: &Contact, bf: &BattlefieldState) -> bool {
    let anti_air = matches!(kind, WeaponKind::SamMissile | WeaponKind::AirMissile);
    anti_air && c.pos.y - bf.terrain.surface(c.pos.x, c.pos.z) < 10.0
}

/// What a projectile ran into this tick.
#[derive(Debug, Clone, Copy)]
enum Impact {
    /// A unit, at the given point.
    Unit(EntityId, Vec3),
    /// The ground or the sea surface, at the given point.
    Surface(Vec3, bool),
    /// The proximity fuze triggered next to the target.
    Proximity(Vec3),
}

/// Finds the first thing the segment `from`–`to` hits.
fn impact(
    p: &ProjectileData,
    s: &Spec,
    from: Vec3,
    to: Vec3,
    bf: &BattlefieldState,
) -> Option<Impact> {
    if let Some(hit) = first_unit_hit(p, from, to, bf) {
        return Some(hit);
    }

    if s.fuze > 0.0 {
        let near = p
            .target
            .and_then(|id| bf.contact(id))
            .is_some_and(|t| t.alive && t.pos.distance(to) < s.fuze);
        if near {
            return Some(Impact::Proximity(to));
        }
    }

    let ground = bf.terrain.height(to.x, to.z);
    if to.y < ground.max(0.0) {
        return Some(Impact::Surface(
            Vec3::new(to.x, ground.max(0.0), to.z),
            ground < 0.0,
        ));
    }

    None
}

/// The closest enemy (or neutral) contact whose sphere the segment crosses.
fn first_unit_hit(
    p: &ProjectileData,
    from: Vec3,
    to: Vec3,
    bf: &BattlefieldState,
) -> Option<Impact> {
    bf.contacts
        .iter()
        .filter(|c| c.alive && c.team != p.team && Some(c.id) != p.owner)
        .filter_map(|c| segment_hits(from, to, c).map(|t| (t, c)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(t, c)| Impact::Unit(c.id, from.lerp(to, t)))
}

/// Fraction along `from`–`to` where the segment first enters `c`'s sphere, if it does.
#[must_use]
fn segment_hits(from: Vec3, to: Vec3, c: &Contact) -> Option<f32> {
    let d = to - from;
    let len2 = d.length_squared();
    let t = if len2 > 0.0 {
        ((c.pos - from).dot(d) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let closest = from + d * t;
    (closest.distance_squared(c.pos) <= c.radius * c.radius).then_some(t)
}

/// Applies a projectile's effect at its impact point and removes it.
fn detonate(id: EntityId, p: &ProjectileData, s: &Spec, impact: Impact, bf: &mut BattlefieldState) {
    let pos = match impact {
        Impact::Unit(target, at) => {
            bf.events.push(Event::Hit {
                target,
                damage: s.damage,
                by: p.team,
            });
            at
        }
        Impact::Surface(at, water) => {
            surface_effect(p.kind, at, water, bf);
            at
        }
        Impact::Proximity(at) => at,
    };
    if s.splash > 0.0 {
        bf.events.push(Event::Explosion {
            pos,
            size: s.splash,
            damage: s.damage * 0.5,
            by: p.team,
        });
    } else {
        bf.events.push(particles(ParticleKind::Spark, pos, 4, 0.5));
    }

    bf.events.push(Event::Despawn(id));
}

/// Dust, sparks or a water splash where a round strikes the surface.
fn surface_effect(kind: WeaponKind, at: Vec3, water: bool, bf: &mut BattlefieldState) {
    let small = kind == WeaponKind::Gatling;
    let (particle, count, size) = match (water, small) {
        (true, true) => (ParticleKind::Splash, 2, 0.8),
        (true, false) => (ParticleKind::Splash, 10, 2.5),
        (false, true) => (ParticleKind::Smoke, 1, 1.0),
        (false, false) => (ParticleKind::Debris, 6, 0.8),
    };
    bf.events.push(particles(particle, at, count, size));
}

/// Retires a projectile at the end of its life: flak shells and missiles burst, bullets
/// just vanish.
fn expire(id: EntityId, p: &ProjectileData, s: &Spec, at: Vec3, bf: &mut BattlefieldState) {
    if s.splash > 0.0 {
        bf.events.push(Event::Explosion {
            pos: at,
            size: s.splash,
            damage: s.damage * 0.4,
            by: p.team,
        });
    }

    bf.events.push(Event::Despawn(id));
}

/// Smoke trails behind rockets and missiles, a few puffs per second.
fn trail(p: &ProjectileData, at: Vec3, bf: &mut BattlefieldState) {
    let smoky = matches!(
        p.kind,
        WeaponKind::Rockets | WeaponKind::Missile | WeaponKind::SamMissile | WeaponKind::AirMissile
    );
    if smoky && bf.rng.chance(0.45) {
        bf.events.push(particles(ParticleKind::Smoke, at, 1, 0.6));
    }
}

/// A particle burst event at rest.
fn particles(kind: ParticleKind, pos: Vec3, count: u8, size: f32) -> Event {
    Event::Particles {
        kind,
        pos,
        vel: Vec3::ZERO,
        count,
        size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::components::{TeamData, UnitKind};

    fn contact(pos: Vec3, radius: f32) -> Contact {
        Contact {
            id: sillyecs::EntityId::new(),
            pos,
            vel: Vec3::ZERO,
            team: TeamData::Red,
            kind: UnitKind::Bunker,
            radius,
            alive: true,
        }
    }

    #[test]
    fn fast_segment_cannot_tunnel_through_a_target() {
        let c = contact(Vec3::new(0.0, 0.0, -50.0), 3.0);
        let t = segment_hits(Vec3::ZERO, Vec3::new(0.0, 0.0, -100.0), &c).expect("hit");
        assert!((t - 0.5).abs() < 0.05);
        assert!(
            segment_hits(Vec3::new(10.0, 0.0, 0.0), Vec3::new(10.0, 0.0, -100.0), &c).is_none()
        );
    }

    #[test]
    fn lead_points_ahead_of_a_crossing_target() {
        let aim = lead(
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, -500.0),
            Vec3::new(50.0, 0.0, 0.0),
            500.0,
        );
        assert!(aim.x > 40.0 && aim.x < 60.0, "{aim}");
    }

    #[test]
    fn every_weapon_has_sane_numbers() {
        use WeaponKind::*;
        for kind in [Gatling, Rockets, Missile, SamMissile, AirMissile, Flak] {
            let s = spec(kind);
            assert!(s.speed > 0.0 && s.damage > 0.0 && s.life > 0.0 && s.cooldown > 0.0);
            assert!(
                s.speed * s.life >= s.range * 0.9,
                "{kind:?} cannot reach its range"
            );
        }
    }
}
