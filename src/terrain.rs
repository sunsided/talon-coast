//! The procedural archipelago: a sampled heightfield shared by simulation and rendering.
//!
//! The map is a square of [`WORLD_SIZE`] metres centred on the origin, `+x` east and `+z`
//! south, `y` up, sea level at `y = 0`. Heights are generated once from noise into a grid of
//! [`GRID`]` + 1` samples per side, [`CELL`] metres apart. Both the rendered mesh and every
//! collision query read that grid, so what the player sees is exactly what they crash into.

use glam::{Vec2, Vec3};

use crate::noise::{fbm, ridged};

/// Edge length of the square map in metres.
pub const WORLD_SIZE: f32 = 6144.0;

/// Number of grid cells along one edge of the map.
pub const GRID: usize = 256;

/// Edge length of one grid cell in metres.
pub const CELL: f32 = WORLD_SIZE / 256.0;

/// Half the map edge: coordinates run from `-HALF` to `+HALF` on both axes.
pub const HALF: f32 = WORLD_SIZE * 0.5;

/// Height of the flattened coastal city plateau, in metres above sea level.
const CITY_HEIGHT: f32 = 6.0;

/// Height of the flattened home-base helipad area, in metres above sea level.
const BASE_HEIGHT: f32 = 12.0;

/// An island blob: centre (x, z) and radius in metres.
struct Island {
    /// Centre of the island on the map plane.
    center: Vec2,
    /// Distance from the centre at which the island has sunk below the sea.
    radius: f32,
}

/// The fixed island layout. Noise warps the coastlines, so the shapes still look organic.
const ISLANDS: [Island; 6] = [
    Island {
        center: Vec2::new(0.0, 0.0),
        radius: 2000.0,
    },
    Island {
        center: Vec2::new(-2050.0, -1500.0),
        radius: 760.0,
    },
    Island {
        center: Vec2::new(2150.0, -1750.0),
        radius: 640.0,
    },
    Island {
        center: Vec2::new(-1900.0, 1950.0),
        radius: 600.0,
    },
    Island {
        center: Vec2::new(2350.0, 1450.0),
        radius: 520.0,
    },
    Island {
        center: Vec2::new(900.0, -2500.0),
        radius: 380.0,
    },
];

/// What lies at a point of the map; used to place units and to colour the ground.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    /// Open water deeper than a few metres.
    Sea,
    /// Sand and shallows along the waterline.
    Beach,
    /// Natural ground: grass, forest, rock.
    Land,
    /// The flattened coastal city plateau.
    City,
}

/// The generated heightfield plus the named landmarks missions refer to.
#[derive(Debug, Clone)]
pub struct Terrain {
    /// Heights in metres, row-major by z then x, `(GRID + 1)^2` samples.
    heights: Vec<f32>,
    /// Centre of the coastal city on the map plane.
    pub city_center: Vec2,
    /// Radius of the city plateau in metres.
    pub city_radius: f32,
    /// Centre of the player's home helipad on the map plane.
    pub base_center: Vec2,
}

impl Terrain {
    /// Generates the archipelago for `seed`. Takes a few milliseconds.
    #[must_use]
    pub fn generate(seed: u32) -> Self {
        let city_center = Vec2::new(650.0, 1150.0);
        let city_radius = 480.0;
        let base_center = Vec2::new(-950.0, 650.0);
        let n = GRID + 1;
        let mut heights = Vec::with_capacity(n * n);
        for iz in 0..n {
            for ix in 0..n {
                let p = Self::grid_to_world(ix, iz);
                let raw = raw_height(p, seed);
                let h = flatten(raw, p, city_center, city_radius, CITY_HEIGHT);
                heights.push(flatten(h, p, base_center, 140.0, BASE_HEIGHT));
            }
        }

        Self {
            heights,
            city_center,
            city_radius,
            base_center,
        }
    }

    /// A featureless sea floor ten metres down; a cheap placeholder for defaults and tests.
    #[must_use]
    pub fn flat() -> Self {
        Self {
            heights: vec![-10.0; (GRID + 1) * (GRID + 1)],
            city_center: Vec2::ZERO,
            city_radius: 0.0,
            base_center: Vec2::ZERO,
        }
    }

    /// World-plane position of grid sample `(ix, iz)`.
    ///
    /// # Panics
    ///
    /// Panics for indices beyond `u16::MAX`, far outside the grid.
    #[must_use]
    pub fn grid_to_world(ix: usize, iz: usize) -> Vec2 {
        let to_f = |i: usize| f32::from(u16::try_from(i).expect("grid index fits in u16"));
        Vec2::new(to_f(ix) * CELL - HALF, to_f(iz) * CELL - HALF)
    }

    /// Raw grid sample at `(ix, iz)`, clamped to the grid.
    #[must_use]
    pub fn sample(&self, ix: usize, iz: usize) -> f32 {
        let n = GRID + 1;
        self.heights[iz.min(GRID) * n + ix.min(GRID)]
    }

    /// Ground height at world position `(x, z)`, bilinearly interpolated. Outside the map
    /// the edge samples extend outward (the map edge is open sea anyway).
    #[must_use]
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let gx = ((x + HALF) / CELL).clamp(0.0, GRID_F - 1e-3);
        let gz = ((z + HALF) / CELL).clamp(0.0, GRID_F - 1e-3);
        let (ix, iz) = (index(gx), index(gz));
        let (fx, fz) = (gx - gx.floor(), gz - gz.floor());
        let h00 = self.sample(ix, iz);
        let h10 = self.sample(ix + 1, iz);
        let h01 = self.sample(ix, iz + 1);
        let h11 = self.sample(ix + 1, iz + 1);
        let top = h00 + (h10 - h00) * fx;
        let bottom = h01 + (h11 - h01) * fx;

        top + (bottom - top) * fz
    }

    /// Height of the surface a vehicle rests on: the ground, or the sea where it is deeper.
    #[must_use]
    pub fn surface(&self, x: f32, z: f32) -> f32 {
        self.height(x, z).max(0.0)
    }

    /// Approximate surface normal at `(x, z)` from central differences.
    #[must_use]
    pub fn normal(&self, x: f32, z: f32) -> Vec3 {
        let e = CELL * 0.5;
        let dx = self.height(x + e, z) - self.height(x - e, z);
        let dz = self.height(x, z + e) - self.height(x, z - e);
        Vec3::new(-dx, 2.0 * e, -dz).normalize()
    }

    /// Classifies the point `(x, z)`.
    #[must_use]
    pub fn zone(&self, x: f32, z: f32) -> Zone {
        let h = self.height(x, z);
        if Vec2::new(x, z).distance(self.city_center) < self.city_radius * 0.92 && h > 2.0 {
            Zone::City
        } else if h < -4.0 {
            Zone::Sea
        } else if h < 3.0 {
            Zone::Beach
        } else {
            Zone::Land
        }
    }

    /// Whether the straight segment from `a` to `b` clears the ground, sampled every
    /// half cell. Used for line-of-sight checks by radars and gunners.
    #[must_use]
    pub fn line_of_sight(&self, a: Vec3, b: Vec3) -> bool {
        let steps = (a.distance(b) / (CELL * 0.5)).ceil().clamp(1.0, 400.0);
        let n = index(steps);
        (1..n).all(|i| {
            let p = a.lerp(b, f32::from(u16::try_from(i).unwrap_or(u16::MAX)) / steps);
            p.y > self.height(p.x, p.z) + 1.0
        })
    }
}

/// [`GRID`] as a float, for clamping grid coordinates.
const GRID_F: f32 = 256.0;

/// Truncates a non-negative grid coordinate to its integer index.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "callers pass values already clamped to [0, GRID]"
)]
fn index(v: f32) -> usize {
    v as usize
}

/// Island coverage in `[0, ~1]`: the strongest of all island blobs, with noise-warped edges.
fn island_mask(p: Vec2, seed: u32) -> f32 {
    let warp = Vec2::new(
        fbm(p / 700.0, 3, seed ^ 0xb),
        fbm(p / 700.0, 3, seed ^ 0x17),
    ) - 0.5;
    let q = p + warp * 520.0;
    ISLANDS
        .iter()
        .map(|island| 1.0 - q.distance(island.center) / island.radius)
        .fold(f32::MIN, f32::max)
}

/// The unflattened height at `p`: seabed below the shoreline, hills and ridged mountains
/// inland.
fn raw_height(p: Vec2, seed: u32) -> f32 {
    let coast = island_mask(p, seed) + (fbm(p / 420.0, 4, seed) - 0.5) * 0.35;
    if coast < 0.0 {
        // Seabed: a shallow shelf near the coast that drops into deep water.
        return (coast * 260.0).max(-90.0) - 2.0;
    }

    let inland = smoothstep(0.0, 0.55, coast);
    let hills = fbm(p / 260.0, 4, seed ^ 0x5) * 45.0;
    let mountains = ridged(p / 900.0, 5, seed ^ 0x4d).powf(2.2) * 420.0;

    coast * 40.0 - 2.0 + hills * inland + mountains * inland * inland
}

/// Blends `h` toward `target` inside a disc of `radius` around `center`, with a soft rim
/// of 40% of the radius.
fn flatten(h: f32, p: Vec2, center: Vec2, radius: f32, target: f32) -> f32 {
    let d = p.distance(center) / radius;
    let w = 1.0 - smoothstep(0.6, 1.0, d);

    h + (target - h) * w
}

/// Hermite step from 0 at `e0` to 1 at `e1`.
#[must_use]
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landmarks_are_on_flat_dry_ground() {
        let t = Terrain::generate(1);
        let c = t.city_center;
        assert!((t.height(c.x, c.y) - CITY_HEIGHT).abs() < 0.5);
        let b = t.base_center;
        assert!((t.height(b.x, b.y) - BASE_HEIGHT).abs() < 0.5);
        assert_eq!(t.zone(c.x, c.y), Zone::City);
    }

    #[test]
    fn map_has_sea_and_mountains() {
        let t = Terrain::generate(1);
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for iz in 0..=GRID {
            for ix in 0..=GRID {
                lo = lo.min(t.sample(ix, iz));
                hi = hi.max(t.sample(ix, iz));
            }
        }
        assert!(lo < -40.0, "deep water expected, lowest {lo}");
        assert!(hi > 150.0, "mountains expected, highest {hi}");
        assert_eq!(t.zone(-HALF + 10.0, -HALF + 10.0), Zone::Sea);
    }
}
