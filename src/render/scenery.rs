//! Static scenery built once from the terrain: city blocks with lit windows and streets,
//! roads and bridges between the islands, trees on open ground, and the home helipad with
//! its tower and hangar.
//!
//! Scenery is render-only: it does not collide and does not block line of sight. It keeps
//! clear of the spots where units spawn, so no unit starts inside a building or a tree.
//! Units that move (ships, aircraft) may still pass through it.

mod roads;

use glam::{Mat4, Vec2, Vec3};

use crate::noise::{fbm, hash2, unit};
use crate::render::mesh::{MeshBuilder, Rgba, hex, mix};
use crate::terrain::{HALF, Terrain, WORLD_SIZE, Zone};

/// Spacing of the city's lot grid in metres.
const LOT: f32 = 26.0;

/// Every this many lots along each axis is a street instead of a building.
const STREET_EVERY: i32 = 3;

/// Distance in metres that buildings keep from unit sites.
const BUILDING_CLEARANCE: f32 = 40.0;

/// Spacing of the tree placement grid in metres.
const TREE_STEP: f32 = 17.0;

/// Tree patches along one edge of the map; each patch is culled on its own.
const PATCHES: usize = 8;

/// [`PATCHES`] as a float.
const PATCH_COUNT: f32 = 8.0;

/// Distance in metres that trees keep from unit sites.
const TREE_CLEARANCE: f32 = 28.0;

/// Distance in metres that trees and buildings keep from a road's centreline.
const ROAD_CLEARANCE: f32 = 10.0;

/// Radius in metres around the base kept free of trees.
const BASE_CLEARANCE: f32 = 200.0;

/// Seed of the scenery's random choices, apart from the terrain's.
const SEED: u32 = 0x0005_ce4e;

/// The scenery meshes, one per material.
pub struct Scenery {
    /// City and base buildings, drawn with procedural windows.
    pub buildings: MeshBuilder,
    /// Streets and the helipad, sun lit.
    pub props: MeshBuilder,
    /// Trees in square patches with their centres, for distance culling.
    pub trees: Vec<(MeshBuilder, Vec2)>,
    /// Self-lit landing lights.
    pub lights: MeshBuilder,
}

/// Builds the scenery for `terrain`, keeping clear of every point in `sites`.
#[must_use]
pub fn build(terrain: &Terrain, sites: &[Vec2]) -> Scenery {
    let mut s = Scenery {
        buildings: MeshBuilder::new(),
        props: MeshBuilder::new(),
        trees: Vec::new(),
        lights: MeshBuilder::new(),
    };
    let road = roads::lay(terrain, &mut s.props);
    city(terrain, sites, &road, &mut s);
    s.trees = trees(terrain, sites, &road);
    base(terrain, &mut s);
    s
}

/// Whether `p` is at least `radius` metres from every site.
fn clear_of(sites: &[Vec2], p: Vec2, radius: f32) -> bool {
    sites.iter().all(|s| s.distance(p) > radius)
}

/// A random number in `[0, 1)` for lattice cell `(ix, iz)` and `salt`.
fn rand(ix: i32, iz: i32, salt: u32) -> f32 {
    unit(hash2(ix, iz, SEED ^ salt))
}

/// Lattice cell `(ix, iz)` as a float vector.
fn lattice(ix: i32, iz: i32) -> Vec2 {
    let f = |v: i32| f32::from(i16::try_from(v).unwrap_or(0));
    Vec2::new(f(ix), f(iz))
}

/// Lays the city's lot grid: streets on every third row and column, buildings between,
/// none of them on a road.
fn city(t: &Terrain, sites: &[Vec2], road: &[Vec2], s: &mut Scenery) {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the city radius is a few hundred metres"
    )]
    let reach = (t.city_radius / LOT).ceil() as i32;
    for iz in -reach..=reach {
        for ix in -reach..=reach {
            let center = t.city_center + lattice(ix, iz) * LOT;
            if t.zone(center.x, center.y) != Zone::City {
                continue;
            }

            if ix.rem_euclid(STREET_EVERY) == 0 || iz.rem_euclid(STREET_EVERY) == 0 {
                street(t, center, &mut s.props);
            } else if clear_of(sites, center, BUILDING_CLEARANCE)
                && clear_of(road, center, LOT * 0.5 + ROAD_CLEARANCE)
            {
                building(t, center, ix, iz, &mut s.buildings);
            }
        }
    }
}

/// One square of asphalt centred on `center`, following the ground.
fn street(t: &Terrain, center: Vec2, mesh: &mut MeshBuilder) {
    let h = LOT * 0.5;
    let corner = |dx: f32, dz: f32| {
        let p = center + Vec2::new(dx, dz);
        Vec3::new(p.x, t.surface(p.x, p.y) + 0.25, p.y)
    };
    let asphalt = hex(0x2e_2c_34);
    mesh.quad(
        corner(-h, -h),
        corner(-h, h),
        corner(h, h),
        corner(h, -h),
        asphalt,
    );
}

/// A building on lot `(ix, iz)`: taller toward the city centre, in one of a few concrete
/// and stucco tones, sometimes with a smaller block on the roof.
fn building(t: &Terrain, center: Vec2, ix: i32, iz: i32, mesh: &mut MeshBuilder) {
    let closeness = 1.0 - center.distance(t.city_center) / t.city_radius;
    let height = 7.0 + 34.0 * closeness * closeness * rand(ix, iz, 1) + 6.0 * rand(ix, iz, 2);
    let width = LOT * (0.62 + 0.2 * rand(ix, iz, 3));
    let depth = LOT * (0.62 + 0.2 * rand(ix, iz, 4));
    let ground = t.surface(center.x, center.y);
    let tones = [
        hex(0x9a_92_88),
        hex(0xb8_a8_90),
        hex(0x84_88_90),
        hex(0xa8_86_70),
    ];
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a random index into a four-element palette"
    )]
    let tone = tones[(rand(ix, iz, 5) * 4.0) as usize % 4];
    let min = Vec3::new(center.x - width * 0.5, ground - 1.0, center.y - depth * 0.5);
    let max = Vec3::new(
        center.x + width * 0.5,
        ground + height,
        center.y + depth * 0.5,
    );
    mesh.cuboid(min, max, tone);
    if rand(ix, iz, 6) > 0.6 {
        let top = Vec3::new(center.x, ground + height + 2.0, center.y);
        mesh.block(top, Vec3::new(width * 0.4, 4.0, depth * 0.4), tone);
    }
}

/// Scatters trees over natural ground in clumps, away from units, roads, the base and
/// steep slopes.
fn trees(t: &Terrain, sites: &[Vec2], road: &[Vec2]) -> Vec<(MeshBuilder, Vec2)> {
    let size = WORLD_SIZE / PATCH_COUNT;
    let mut patches: Vec<(MeshBuilder, Vec2)> = (0..64)
        .map(|k| {
            let cell = lattice(k % 8, k / 8);
            (MeshBuilder::new(), (cell + 0.5) * size - HALF)
        })
        .collect();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the map is a few hundred tree steps across"
    )]
    let steps = (HALF / TREE_STEP) as i32;
    for iz in -steps..steps {
        for ix in -steps..steps {
            let jitter = Vec2::new(rand(ix, iz, 7), rand(ix, iz, 8)) - 0.5;
            let p = (lattice(ix, iz) + jitter) * TREE_STEP;
            if grows_a_tree(t, sites, p, ix, iz) && clear_of(road, p, ROAD_CLEARANCE) {
                tree(t, p, ix, iz, &mut patches[patch(p)].0);
            }
        }
    }

    patches
}

/// Index of the tree patch holding the map-plane point `p`.
fn patch(p: Vec2) -> usize {
    let cell = ((p + HALF) / (WORLD_SIZE / PATCH_COUNT)).floor();
    let index = |v: f32| {
        (0..PATCHES)
            .find(|&i| f32::from(u8::try_from(i).unwrap_or(0)) >= v)
            .unwrap_or(PATCHES - 1)
    };
    index(cell.y) * PATCHES + index(cell.x)
}

/// Whether a tree stands at `p` (lattice cell `(ix, iz)`).
fn grows_a_tree(t: &Terrain, sites: &[Vec2], p: Vec2, ix: i32, iz: i32) -> bool {
    let h = t.height(p.x, p.y);
    let forest = fbm(p / 420.0, 3, SEED);
    t.zone(p.x, p.y) == Zone::Land
        && (5.0..170.0).contains(&h)
        && rand(ix, iz, 9) < (forest - 0.45) * 2.2
        && t.normal(p.x, p.y).y > 0.86
        && p.distance(t.base_center) > BASE_CLEARANCE
        && clear_of(sites, p, TREE_CLEARANCE)
}

/// A low-poly conifer at `p`: a short trunk and two stacked cones.
fn tree(t: &Terrain, p: Vec2, ix: i32, iz: i32, mesh: &mut MeshBuilder) {
    let size = 0.8 + 0.5 * rand(ix, iz, 10);
    let green = mix(hex(0x2a_44_26), hex(0x3e_5a_2c), rand(ix, iz, 11));
    let trunk: Rgba = hex(0x4a_36_28);
    let base = Vec3::new(p.x, t.surface(p.x, p.y) - 0.5, p.y);
    let m = Mat4::from_translation(base) * Mat4::from_scale(Vec3::splat(size));
    mesh.with(m, |m| {
        m.frustum(0.0, 2.5, 0.5, 0.4, 4, trunk);
        m.frustum(2.0, 8.0, 3.6, 0.0, 5, green);
        m.frustum(5.5, 11.0, 2.6, 0.0, 5, green);
    });
}

/// The home base: a marked helipad with landing lights, a control tower and a hangar.
fn base(terrain: &Terrain, s: &mut Scenery) {
    let center = terrain.base_center;
    let ground = terrain.surface(center.x, center.y);
    let at = |dx: f32, up: f32, dz: f32| Vec3::new(center.x + dx, ground + up, center.y + dz);
    let pad = &mut s.props;
    pad.with(Mat4::from_translation(at(0.0, 0.0, 0.0)), |m| {
        m.frustum(-0.5, 0.3, 22.0, 22.0, 20, hex(0x6a_6a_70));
        m.frustum(0.3, 0.34, 17.5, 17.5, 20, hex(0xe8_c0_40));
        m.frustum(0.34, 0.38, 16.0, 16.0, 20, hex(0x5e_5e_66));
    });
    let white = hex(0xee_ee_ee);
    pad.block(at(-4.5, 0.42, 0.0), Vec3::new(2.2, 0.08, 14.0), white);
    pad.block(at(4.5, 0.42, 0.0), Vec3::new(2.2, 0.08, 14.0), white);
    pad.block(at(0.0, 0.42, 0.0), Vec3::new(7.0, 0.08, 2.2), white);
    for k in 0..12_u8 {
        let angle = std::f32::consts::TAU * f32::from(k) / 12.0;
        let light = at(angle.cos() * 23.0, 0.5, angle.sin() * 23.0);
        s.lights.block(light, Vec3::splat(0.7), hex(0x9a_ff_b0));
    }

    s.buildings.block(
        at(55.0, 9.0, -20.0),
        Vec3::new(8.0, 18.0, 8.0),
        hex(0x9c_a0_a4),
    );
    s.props.block(
        at(55.0, 19.0, -20.0),
        Vec3::new(10.0, 2.5, 10.0),
        hex(0x40_58_70),
    );
    s.buildings.block(
        at(-60.0, 6.0, 35.0),
        Vec3::new(36.0, 12.0, 24.0),
        hex(0x7c_82_74),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenery_fills_the_city_and_hills_but_keeps_clear_of_sites() {
        let t = Terrain::generate(1);
        let site = t.city_center + Vec2::new(LOT, LOT);
        let s = build(&t, &[site]);
        assert!(s.buildings.vertices.len() > 36 * 100, "too few buildings");
        let trees: usize = s.trees.iter().map(|t| t.0.vertices.len()).sum();
        assert!(trees > 1000 * 30, "too few trees");
        let near = |v: &crate::render::mesh::Vertex| {
            Vec2::new(v.pos[0], v.pos[2]).distance(site) < BUILDING_CLEARANCE - LOT
        };
        assert!(!s.buildings.vertices.iter().any(near), "building on a site");
    }
}
