//! Roads from the base to the city and on to the outer islands, with bridges where they
//! cross the sea.
//!
//! A road is a polyline sampled every [`STEP`] metres. Each sample rests on the ground
//! across the road's full width, or rises toward a bridge deck where the sea is near: the
//! deck stands [`DECK`] metres above the water and ramps down by [`RAMP`] to meet the
//! ground on either shore.

use glam::{Mat4, Quat, Vec2, Vec3};

use crate::render::landscape::shown_height;
use crate::render::mesh::{MeshBuilder, hex};
use crate::terrain::Terrain;

/// Spacing of the centreline samples in metres.
const STEP: f32 = 8.0;

/// Half the width of the carriageway in metres.
const HALF_WIDTH: f32 = 4.0;

/// Height of a bridge deck above sea level in metres.
const DECK: f32 = 9.0;

/// Rise of a bridge ramp per metre along the road.
const RAMP: f32 = 0.12;

/// Ground lower than this many metres is crossed by a bridge.
const WET: f32 = 1.0;

/// Height in metres that the road surface keeps above the ground it rests on.
const LIFT: f32 = 0.35;

/// Clearance in metres under a road sample above which it counts as bridge.
const SPAN: f32 = 2.0;

/// Every this many samples of bridge stands a pier.
const PIER_EVERY: usize = 4;

/// One sample of a road's centreline.
#[derive(Debug, Clone, Copy)]
struct Sample {
    /// Position on the map plane.
    at: Vec2,
    /// Ground or sea floor height under the centre in metres.
    ground: f32,
    /// Height of the road surface in metres.
    top: f32,
}

impl Sample {
    /// Whether this sample is part of a bridge rather than resting on the ground.
    fn spans(self) -> bool {
        self.top - self.ground > SPAN
    }

    /// The point `offset` across from the centre, on the road surface.
    fn surface(self, offset: Vec2) -> Vec3 {
        let p = self.at + offset;
        Vec3::new(p.x, self.top, p.y)
    }
}

/// Lays every road and bridge into `mesh` and returns the centreline samples, for other
/// scenery to keep clear of.
pub fn lay(t: &Terrain, mesh: &mut MeshBuilder) -> Vec<Vec2> {
    let mut centreline = Vec::new();
    for route in routes(t) {
        let samples = profile(t, &resample(&route));
        for pair in samples.windows(2) {
            segment(pair[0], pair[1], mesh);
        }

        for s in samples.iter().step_by(PIER_EVERY).filter(|s| s.spans()) {
            pier(*s, mesh);
        }

        centreline.extend(samples.iter().map(|s| s.at));
    }

    centreline
}

/// The road network as waypoint lists: base to city, city across the eastern strait,
/// and base across the northern strait to the north-western island.
fn routes(t: &Terrain) -> [Vec<Vec2>; 3] {
    let city = |toward: Vec2| {
        t.city_center + (toward - t.city_center).normalize_or(Vec2::X) * t.city_radius * 0.85
    };
    let base = |toward: Vec2| t.base_center + (toward - t.base_center).normalize_or(Vec2::X) * 40.0;
    let east = Vec2::new(2150.0, 1430.0);
    let north = Vec2::new(-1250.0, 1450.0);
    [
        vec![base(t.city_center), city(t.base_center)],
        vec![city(east), east],
        vec![base(north), north, Vec2::new(-1900.0, 1750.0)],
    ]
}

/// Points every [`STEP`] metres along the polyline `route`, both ends included.
fn resample(route: &[Vec2]) -> Vec<Vec2> {
    let mut out = Vec::new();
    for leg in route.windows(2) {
        let (from, to) = (leg[0], leg[1]);
        let n = (from.distance(to) / STEP).ceil().max(1.0);
        let mut k = 0.0;
        while k < n {
            out.push(from.lerp(to, k / n));
            k += 1.0;
        }
    }

    out.extend(route.last());
    out
}

/// Heights along the resampled road: on the ground, raised to a deck over water.
fn profile(t: &Terrain, points: &[Vec2]) -> Vec<Sample> {
    let wet: Vec<bool> = points.iter().map(|p| t.height(p.x, p.y) < WET).collect();
    points
        .iter()
        .zip(shore_distance(&wet))
        .map(|(&at, shore)| Sample {
            at,
            ground: t.height(at.x, at.y),
            top: (bed(t, at) + LIFT).max(DECK - RAMP * shore),
        })
        .collect()
}

/// Highest dry surface under the road's width around `at`, as drawn, so no corner sinks
/// into a slope or into the raised sand along the shore.
fn bed(t: &Terrain, at: Vec2) -> f32 {
    [Vec2::ZERO, Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y]
        .iter()
        .map(|&d| {
            let p = at + d * HALF_WIDTH;
            shown_height(t.surface(p.x, p.y))
        })
        .fold(f32::MIN, f32::max)
}

/// Metres from each sample to the nearest wet one, along the road; infinite without any.
fn shore_distance(wet: &[bool]) -> Vec<f32> {
    let mut out = vec![f32::INFINITY; wet.len()];
    let mut last = f32::INFINITY;
    for (d, &w) in out.iter_mut().zip(wet) {
        last = if w { 0.0 } else { last + STEP };
        *d = last;
    }

    last = f32::INFINITY;
    for (d, &w) in out.iter_mut().zip(wet).rev() {
        last = if w { 0.0 } else { last + STEP };
        *d = d.min(last);
    }

    out
}

/// One stretch of road from `a` to `b`: asphalt, an embankment on either side, a centre
/// dash, and on bridges a deck slab with railings.
fn segment(a: Sample, b: Sample, mesh: &mut MeshBuilder) {
    let forward = (b.at - a.at).normalize_or(Vec2::Y);
    let side = Vec2::new(forward.y, -forward.x) * HALF_WIDTH;
    mesh.quad(
        a.surface(-side),
        b.surface(-side),
        b.surface(side),
        a.surface(side),
        hex(0x34_32_3a),
    );
    let verge = |s: Sample, k: f32| {
        let p = s.at + side * k * 1.5;
        Vec3::new(p.x, s.top - 2.5, p.y)
    };
    let dirt = hex(0x5e_52_40);
    mesh.quad(
        a.surface(side),
        b.surface(side),
        verge(b, 1.0),
        verge(a, 1.0),
        dirt,
    );
    mesh.quad(
        verge(a, -1.0),
        verge(b, -1.0),
        b.surface(-side),
        a.surface(-side),
        dirt,
    );
    let dash = side * 0.03;
    let lift = Vec3::Y * 0.05;
    let mid = Sample {
        at: a.at.lerp(b.at, 0.5),
        top: f32::midpoint(a.top, b.top),
        ..a
    };
    mesh.quad(
        a.surface(-dash) + lift,
        mid.surface(-dash) + lift,
        mid.surface(dash) + lift,
        a.surface(dash) + lift,
        hex(0xd8_d0_a0),
    );
    if a.spans() || b.spans() {
        deck(a.surface(Vec2::ZERO), b.surface(Vec2::ZERO), mesh);
    }
}

/// The bridge slab and railings between the road-surface centre points `a` and `b`.
fn deck(a: Vec3, b: Vec3, mesh: &mut MeshBuilder) {
    let len = a.distance(b);
    let turn = Quat::from_rotation_arc(Vec3::Z, (b - a).normalize_or(Vec3::Z));
    let frame = Mat4::from_rotation_translation(turn, (a + b) * 0.5);
    let concrete = hex(0x8a_86_80);
    let rail = hex(0xb4_b0_a8);
    mesh.with(frame, |m| {
        m.block(
            Vec3::new(0.0, -0.7, 0.0),
            Vec3::new(HALF_WIDTH * 2.0 + 0.8, 1.3, len + 0.1),
            concrete,
        );
        for x in [-1.0, 1.0] {
            m.block(
                Vec3::new(x * (HALF_WIDTH + 0.2), 0.5, 0.0),
                Vec3::new(0.4, 1.0, len + 0.1),
                rail,
            );
        }
    });
}

/// Two columns from the sea floor or ground up to the deck under bridge sample `s`.
fn pier(s: Sample, mesh: &mut MeshBuilder) {
    let bottom = s.ground.min(0.0) - 1.0;
    let height = s.top - 1.3 - bottom;
    for x in [-1.0, 1.0] {
        let at = Vec3::new(s.at.x + x * HALF_WIDTH * 0.6, bottom + height * 0.5, s.at.y);
        mesh.block(at, Vec3::new(1.6, height, 1.6), hex(0x7a_76_70));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roads_bridge_the_straits_and_keep_their_decks_dry() {
        let t = Terrain::generate(1);
        let mut bridges = 0;
        for route in routes(&t) {
            let samples = profile(&t, &resample(&route));
            assert!(
                samples
                    .windows(2)
                    .all(|p| p[0].at.distance(p[1].at) <= STEP + 0.01)
            );
            for s in &samples {
                assert!(
                    s.top >= t.surface(s.at.x, s.at.y),
                    "road under ground at {:?}",
                    s.at
                );
                if s.ground < WET {
                    assert!(
                        s.top >= DECK - 0.01,
                        "deck too low over water at {:?}",
                        s.at
                    );
                }
            }

            if samples.iter().any(|s| s.ground < WET) {
                bridges += 1;
            }
        }

        assert!(bridges >= 2, "only {bridges} roads cross water");
    }

    #[test]
    fn shore_distance_counts_steps_to_the_nearest_wet_sample() {
        let d = shore_distance(&[false, false, true, false]);
        assert_eq!(d, vec![2.0 * STEP, STEP, 0.0, STEP]);
        assert!(shore_distance(&[false]).iter().all(|d| d.is_infinite()));
        let tail = shore_distance(&[true, false, false]);
        assert_eq!(
            tail,
            vec![0.0, STEP, 2.0 * STEP],
            "a dry tail ramps away from the shore"
        );
    }
}
