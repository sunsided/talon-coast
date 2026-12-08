//! Turns the [`Terrain`] heightfield into flat-shaded, vertex-coloured mesh chunks, plus the
//! sea surface.

use glam::{Vec2, Vec3};

use crate::noise::{fbm, value2};
use crate::render::mesh::{MeshBuilder, Rgba, hex, mix, shade};
use crate::terrain::{CELL, GRID, Terrain, Zone};

/// Cells along one edge of a terrain chunk.
pub const CHUNK_CELLS: usize = 32;

/// Chunks along one edge of the map.
pub const CHUNKS: usize = GRID / CHUNK_CELLS;

/// A terrain chunk mesh and its bounding centre, for distance culling.
pub struct Chunk {
    /// Flat-shaded triangles of this chunk.
    pub mesh: MeshBuilder,
    /// Centre of the chunk on the ground plane.
    pub center: Vec2,
}

/// Builds every terrain chunk.
#[must_use]
pub fn chunks(terrain: &Terrain) -> Vec<Chunk> {
    let mut out = Vec::with_capacity(CHUNKS * CHUNKS);
    for cz in 0..CHUNKS {
        for cx in 0..CHUNKS {
            out.push(chunk(terrain, cx, cz));
        }
    }

    out
}

/// Builds the chunk at chunk coordinates `(cx, cz)`.
fn chunk(terrain: &Terrain, cx: usize, cz: usize) -> Chunk {
    let mut mesh = MeshBuilder::new();
    let (x0, z0) = (cx * CHUNK_CELLS, cz * CHUNK_CELLS);
    for iz in z0..z0 + CHUNK_CELLS {
        for ix in x0..x0 + CHUNK_CELLS {
            cell(terrain, &mut mesh, ix, iz);
        }
    }

    let center = Terrain::grid_to_world(x0, z0) + Vec2::splat(CELL * 16.0);
    Chunk { mesh, center }
}

/// Adds the two triangles of grid cell `(ix, iz)`, each coloured by its own slope.
fn cell(terrain: &Terrain, mesh: &mut MeshBuilder, ix: usize, iz: usize) {
    let corner = |dx: usize, dz: usize| {
        let p = Terrain::grid_to_world(ix + dx, iz + dz);
        Vec3::new(p.x, shown_height(terrain.sample(ix + dx, iz + dz)), p.y)
    };
    let [nw, ne, se, sw] = [corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)];
    // Alternate the split diagonal so ridges don't all lean the same way.
    let tris = if (ix + iz).is_multiple_of(2) {
        [[nw, sw, se], [nw, se, ne]]
    } else {
        [[nw, sw, ne], [ne, sw, se]]
    };
    for [p, q, r] in tris {
        let n = (q - p).cross(r - p).normalize_or(Vec3::Y);
        let center = (p + q + r) / 3.0;
        mesh.tri(p, q, r, ground_color(terrain, center, n));
    }
}

/// Height at which ground of true height `h` is drawn: pushed away from sea level on both
/// sides, by up to 0.86 m at half a metre above or below, and back to the true height by
/// three metres. Flat sand and shallows near the waterline would otherwise sit within
/// centimetres of the water plane, which depth precision cannot separate at a distance.
/// The bump keeps the ground monotonic, so the shoreline stays where it is.
#[must_use]
pub fn shown_height(h: f32) -> f32 {
    h + 2.0 * h * (-h * h).exp()
}

/// Colour of the ground at `p` with face normal `n`.
fn ground_color(terrain: &Terrain, p: Vec3, n: Vec3) -> Rgba {
    let flat = Vec2::new(p.x, p.z);
    let grain = value2(flat / 9.0, 3);
    let patches = fbm(flat / 160.0, 3, 9);
    match terrain.zone(p.x, p.z) {
        Zone::Sea => seabed(p.y),
        Zone::Beach => shade(mix(hex(0xe9_cf_94), hex(0xd9_b9_7a), grain), 1.0),
        Zone::City => mix(hex(0x5a_58_66), hex(0x66_62_6e), grain),
        Zone::Land => land(p.y, n.y, grain, patches),
    }
}

/// Seabed colour by depth: pale shallows to deep blue.
fn seabed(h: f32) -> Rgba {
    let depth = -h;
    if depth < 8.0 {
        mix(hex(0x8f_e0_cc), hex(0x3a_a5_a8), depth / 8.0)
    } else {
        mix(
            hex(0x3a_a5_a8),
            hex(0x1d_3f_72),
            ((depth - 8.0) / 50.0).min(1.0),
        )
    }
}

/// Natural ground: grass and forest on gentle slopes, ochre earth and rock on steep ones,
/// pale stone on the peaks.
fn land(h: f32, up: f32, grain: f32, patches: f32) -> Rgba {
    if h > 330.0 {
        return mix(hex(0xcd_bf_b4), hex(0xea_e2_d8), grain);
    }

    if up < 0.72 {
        let earth = mix(hex(0xc4_67_3a), hex(0x9a_5a_48), patches);
        return mix(
            earth,
            hex(0x8e_74_66),
            ((h - 120.0) / 150.0).clamp(0.0, 1.0),
        );
    }

    if h > 200.0 {
        return mix(hex(0x8c_8c_5a), hex(0xa5_8a_7c), grain);
    }

    if patches > 0.56 {
        return mix(hex(0x2f_6b_3a), hex(0x3f_7d_3a), grain);
    }

    mix(
        hex(0x8d_b4_50),
        hex(0x6f_9e_44),
        grain * 0.6 + patches * 0.4,
    )
}

/// The sea surface: one large quad well past the map edge in every direction.
#[must_use]
pub fn water() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    let e = 60_000.0;
    let color = [38, 120, 140, 150];
    m.quad(
        Vec3::new(-e, 0.0, -e),
        Vec3::new(-e, 0.0, e),
        Vec3::new(e, 0.0, e),
        Vec3::new(e, 0.0, -e),
        color,
    );
    m
}

/// A large dark-blue seabed below the map edge, so the open ocean isn't see-through.
#[must_use]
pub fn ocean_floor() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    let e = 60_000.0;
    m.quad(
        Vec3::new(-e, -95.0, -e),
        Vec3::new(-e, -95.0, e),
        Vec3::new(e, -95.0, e),
        Vec3::new(e, -95.0, -e),
        hex(0x1d_3f_72),
    );
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_near_sea_level_is_pushed_clear_of_the_water() {
        assert!(shown_height(0.0).abs() < 1e-6, "the shoreline stays put");
        assert!(shown_height(0.3) > 0.8 && shown_height(-0.3) < -0.8);
        assert!((shown_height(4.0) - 4.0).abs() < 0.01);
        assert!((shown_height(-20.0) + 20.0).abs() < 0.01);
        let mut last = f32::MIN;
        for i in -400..400 {
            let h = shown_height(f32::from(i16::try_from(i).unwrap()) / 100.0);
            assert!(h > last, "not monotonic at {i}");
            last = h;
        }
    }
}
