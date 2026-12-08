//! The occupying force: where enemy defences, ships and aircraft are placed.
//!
//! Placement derives from the terrain landmarks only, so the same map always gets the
//! same garrison: a radar on high ground near the city, a SAM belt on the city's far side,
//! flak inside the city, bunkers facing the player's base, depots in the centre, ships on
//! patrol offshore, and helicopters and fighters on station.

use glam::{Vec2, Vec3};

use crate::sim::Sim;
use crate::sim::components::{TeamData, UnitKind};
use crate::terrain::Terrain;

/// Patrol circle radius of a frigate in metres (matches [`Sim::spawn_unit`]).
const FRIGATE_LOOP: f32 = 420.0;

/// Patrol circle radius of a patrol boat in metres (matches [`Sim::spawn_unit`]).
const BOAT_LOOP: f32 = 260.0;

/// Every kind the garrison can field.
pub const ALL: &[UnitKind] = &[
    UnitKind::Radar,
    UnitKind::Sam,
    UnitKind::Flak,
    UnitKind::Bunker,
    UnitKind::Depot,
    UnitKind::Frigate,
    UnitKind::PatrolBoat,
    UnitKind::Hind,
    UnitKind::Fighter,
];

/// Spawns the units of the enemy garrison whose kind is in `forces`.
pub fn garrison(sim: &mut Sim, forces: &[UnitKind]) {
    let terrain = std::sync::Arc::clone(&sim.battlefield().terrain);
    let t = &*terrain;
    let yaw = angle((t.base_center - t.city_center).normalize_or(Vec2::X));
    for (kind, p, height) in sites(t) {
        if forces.contains(&kind) {
            let at = Vec3::new(p.x, t.surface(p.x, p.y) + height, p.y);
            sim.spawn_unit(kind, TeamData::Red, at, yaw);
        }
    }
}

/// Where every unit of the full garrison starts: kind, map-plane position and height
/// above the surface. Scenery keeps clear of these spawn spots.
#[must_use]
pub fn sites(t: &Terrain) -> Vec<(UnitKind, Vec2, f32)> {
    let city = t.city_center;
    let to_base = (t.base_center - city).normalize_or(Vec2::X);
    let ring = |kind, degrees: &[f32], reach: f32| -> Vec<(UnitKind, Vec2, f32)> {
        degrees
            .iter()
            .map(|&deg| (kind, land_toward(t, city, rotate(to_base, deg), reach), 0.0))
            .collect()
    };

    let mut out = vec![(UnitKind::Radar, radar_site(t), 0.0)];
    out.extend(ring(UnitKind::Sam, &[130.0, 180.0, 230.0], 520.0));
    out.extend(ring(UnitKind::Flak, &[45.0, 135.0, 225.0, 315.0], 300.0));
    out.extend(ring(UnitKind::Bunker, &[-28.0, 0.0, 28.0], 620.0));
    for deg in [90.0, 270.0] {
        out.push((UnitKind::Depot, city + rotate(to_base, deg) * 140.0, 0.0));
    }

    for (kind, near, far, loop_r) in [
        (UnitKind::Frigate, 1400.0, 2800.0, FRIGATE_LOOP),
        (UnitKind::PatrolBoat, 900.0, 2000.0, BOAT_LOOP),
        (UnitKind::PatrolBoat, 1500.0, 2600.0, BOAT_LOOP),
    ] {
        if let Some(p) = sea_spot(t, city, near, far, loop_r) {
            out.push((kind, p, 0.0));
        }
    }

    out.extend([
        (UnitKind::Hind, city + rotate(to_base, 60.0) * 350.0, 80.0),
        (UnitKind::Hind, city + rotate(to_base, -60.0) * 350.0, 80.0),
        (
            UnitKind::Fighter,
            city + rotate(to_base, 180.0) * 1500.0,
            450.0,
        ),
    ]);
    out
}

/// Yaw that faces along the map-plane direction `d`.
fn angle(d: Vec2) -> f32 {
    (-d.x).atan2(-d.y)
}

/// `d` rotated by `deg` degrees.
fn rotate(d: Vec2, deg: f32) -> Vec2 {
    Vec2::from_angle(deg.to_radians()).rotate(d)
}

/// The highest dry point 600 to 1200 m from the city that is not right next to the base.
fn radar_site(t: &Terrain) -> Vec2 {
    let mut best = (f32::MIN, t.city_center);
    for i in 0..64_u8 {
        for r in [600.0, 800.0, 1000.0, 1200.0] {
            let p = t.city_center + rotate(Vec2::X, f32::from(i) * 5.625) * r;
            let h = t.height(p.x, p.y);
            if h > best.0 && p.distance(t.base_center) > 900.0 {
                best = (h, p);
            }
        }
    }
    best.1
}

/// A dry point along `dir` from `center`, starting `reach` metres out and stepping back
/// toward the centre until the ground is above water.
fn land_toward(t: &Terrain, center: Vec2, dir: Vec2, reach: f32) -> Vec2 {
    (0..12_u8)
        .map(|i| center + dir * (reach - f32::from(i) * reach / 12.0))
        .find(|p| t.height(p.x, p.y) > 3.0)
        .unwrap_or(center)
}

/// A point `near` to `far` metres from `center` whose whole patrol loop of `loop_r`
/// metres stays in deep water, or `None` if the sea there is too cramped.
fn sea_spot(t: &Terrain, center: Vec2, near: f32, far: f32, loop_r: f32) -> Option<Vec2> {
    let deep = |p: Vec2| t.height(p.x, p.y) < -18.0;
    (0..6_u8)
        .map(|i| near + (far - near) * f32::from(i) / 5.0)
        .flat_map(|r| (0..36_u8).map(move |a| center + rotate(Vec2::X, f32::from(a) * 10.0) * r))
        .find(|&p| {
            // Ships circle an anchor `loop_r` metres west of their spawn point.
            let anchor = p - Vec2::X * loop_r;
            (0..12_u8).all(|k| deep(anchor + rotate(Vec2::X, f32::from(k) * 30.0) * loop_r))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn garrison_fields_every_unit_kind_on_suitable_ground() {
        let mut sim = Sim::new(Arc::new(Terrain::generate(1)), 1);
        garrison(&mut sim, ALL);
        sim.step(crate::sim::controls::Controls::default());
        let bf = sim.battlefield();
        for kind in [
            UnitKind::Radar,
            UnitKind::Sam,
            UnitKind::Flak,
            UnitKind::Bunker,
            UnitKind::Frigate,
            UnitKind::PatrolBoat,
            UnitKind::Hind,
            UnitKind::Fighter,
        ] {
            let units: Vec<_> = bf.contacts.iter().filter(|c| c.kind == kind).collect();
            assert!(!units.is_empty(), "no {kind:?}");
            for c in units {
                let h = bf.terrain.height(c.pos.x, c.pos.z);
                match kind {
                    UnitKind::Frigate | UnitKind::PatrolBoat => {
                        assert!(h < -10.0, "{kind:?} aground");
                    }
                    k if !k.is_air() => assert!(h > 2.0, "{kind:?} in the sea"),
                    _ => {}
                }
            }
        }
    }
}
