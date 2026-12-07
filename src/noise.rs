//! Deterministic hashing, value noise and a tiny seeded RNG.
//!
//! Everything procedural in the game (terrain, city layout, unit placement, texture-like
//! shading inputs) derives from these functions, so a seed reproduces the same world on
//! every platform. No external noise crate: value noise with a quintic fade is all the
//! stylised look needs.

use glam::Vec2;

/// Hashes two integer lattice coordinates and a seed into a uniformly distributed `u32`.
///
/// A handful of multiply-xorshift rounds; good enough for visual noise, not for crypto.
#[must_use]
pub fn hash2(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = seed ^ 0x9E37_79B9;
    h ^= x.cast_unsigned().wrapping_mul(0x85EB_CA6B);
    h = h.rotate_left(13).wrapping_mul(0xC2B2_AE35);
    h ^= y.cast_unsigned().wrapping_mul(0x27D4_EB2F);
    h = h.rotate_left(17).wrapping_mul(0x1656_67B1);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h
}

/// Maps a hash to a float in `[0, 1)`.
#[must_use]
pub fn unit(h: u32) -> f32 {
    // 24 bits fit an f32 mantissa exactly.
    #[expect(
        clippy::cast_precision_loss,
        reason = "the value is below 2^24 and converts exactly"
    )]
    let v = (h >> 8) as f32;
    v / 16_777_216.0
}

/// Quintic fade curve `6t^5 - 15t^4 + 10t^3`, flat at both ends so noise has no creases.
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Converts a lattice coordinate to the integer cell containing it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "world coordinates stay far inside the i32 range"
)]
fn cell(v: f32) -> i32 {
    v.floor() as i32
}

/// Smooth 2D value noise in `[0, 1]`, one lattice cell per world unit of `p`.
#[must_use]
pub fn value2(p: Vec2, seed: u32) -> f32 {
    let (ix, iy) = (cell(p.x), cell(p.y));
    let fx = fade(p.x - p.x.floor());
    let fy = fade(p.y - p.y.floor());
    let corner = |dx: i32, dy: i32| unit(hash2(ix + dx, iy + dy, seed));
    let bottom = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * fx;
    let top = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * fx;

    bottom + (top - bottom) * fy
}

/// Fractal Brownian motion: `octaves` layers of [`value2`], each at double frequency and
/// half amplitude. Normalised to `[0, 1]`.
#[must_use]
pub fn fbm(p: Vec2, octaves: u32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amplitude = 0.5;
    let mut total = 0.0;
    let mut q = p;
    for octave in 0..octaves {
        sum += amplitude * value2(q, seed.wrapping_add(octave.wrapping_mul(131)));
        total += amplitude;
        amplitude *= 0.5;
        // A slight rotation per octave hides the lattice alignment.
        q = Vec2::new(q.x * 1.6 - q.y * 1.2, q.x * 1.2 + q.y * 1.6);
    }

    sum / total
}

/// Ridged multifractal noise in `[0, 1]`: sharp crests, good for mountain spines.
#[must_use]
pub fn ridged(p: Vec2, octaves: u32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amplitude = 0.5;
    let mut total = 0.0;
    let mut q = p;
    for octave in 0..octaves {
        let n = 1.0 - (value2(q, seed.wrapping_add(octave.wrapping_mul(977))) * 2.0 - 1.0).abs();
        sum += amplitude * n * n;
        total += amplitude;
        amplitude *= 0.5;
        q = Vec2::new(q.x * 1.7 - q.y * 1.1, q.x * 1.1 + q.y * 1.7);
    }

    sum / total
}

/// A small, fast, seedable pseudo-random generator (`SplitMix64`).
///
/// The simulation owns one so every run with the same seed plays out identically.
#[derive(Debug, Clone)]
pub struct Rng {
    /// Internal 64-bit state; advanced by a fixed odd constant per draw.
    state: u64,
}

impl Rng {
    /// Creates a generator from `seed`. Equal seeds give equal sequences.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Returns the next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Returns a float uniformly distributed in `[0, 1)`.
    pub fn f32(&mut self) -> f32 {
        let [_, _, _, _, a, b, c, d] = self.next_u64().to_be_bytes();
        unit(u32::from_be_bytes([a, b, c, d]))
    }

    /// Returns a float uniformly distributed in `[lo, hi)`.
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f32()
    }

    /// Returns a float in `[-1, 1)`.
    pub fn signed(&mut self) -> f32 {
        self.range(-1.0, 1.0)
    }

    /// Returns `true` with probability `p` (clamped to `[0, 1]`).
    pub fn chance(&mut self, p: f32) -> bool {
        self.f32() < p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_noise_stays_in_unit_range_and_is_deterministic() {
        for i in 0..500 {
            #[expect(clippy::cast_precision_loss, reason = "small test values")]
            let p = Vec2::new(i as f32 * 0.37 - 50.0, i as f32 * 0.91 + 3.0);
            let a = fbm(p, 5, 7);
            assert!((0.0..=1.0).contains(&a));
            assert!((a - fbm(p, 5, 7)).abs() < f32::EPSILON);
            assert!((0.0..=1.0).contains(&ridged(p, 4, 7)));
        }
    }

    #[test]
    fn rng_is_reproducible_and_in_range() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..1000 {
            let x = a.f32();
            assert!((0.0..1.0).contains(&x));
            assert!((x - b.f32()).abs() < f32::EPSILON);
        }
    }
}
