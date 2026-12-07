//! CPU-side mesh building: flat-shaded, vertex-coloured primitives for procedural models.
//!
//! Every model in the game is assembled from these primitives at start-up. Faces get
//! their own vertices so the lighting stays faceted (the low-poly look), and colours are
//! baked per vertex, so no textures are needed.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

/// One GPU vertex: position, normal and sRGB colour.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    /// Model-space position in metres.
    pub pos: [f32; 3],
    /// Model-space unit normal.
    pub normal: [f32; 3],
    /// sRGB colour with alpha, 8 bits per channel.
    pub color: [u8; 4],
}

/// An sRGB colour as 8-bit channels plus alpha.
pub type Rgba = [u8; 4];

/// Builds an opaque [`Rgba`] from a `0xRRGGBB` literal.
#[must_use]
pub const fn hex(rgb: u32) -> Rgba {
    let [_, r, g, b] = rgb.to_be_bytes();
    [r, g, b, 255]
}

/// Scales the RGB channels of `c` by `f` (alpha kept), saturating at 255.
#[must_use]
pub fn shade(c: Rgba, f: f32) -> Rgba {
    let s = |v: u8| {
        let x = (f32::from(v) * f).clamp(0.0, 255.0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to the u8 range just above"
        )]
        let out = x as u8;
        out
    };
    [s(c[0]), s(c[1]), s(c[2]), c[3]]
}

/// Linear interpolation between two colours.
#[must_use]
pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| {
        let v = f32::from(x) + (f32::from(y) - f32::from(x)) * t;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a blend of two u8 values stays in range"
        )]
        let out = v.round() as u8;
        out
    };
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2]), m(a[3], b[3])]
}

/// Accumulates triangles under a current transform.
#[derive(Debug, Clone)]
pub struct MeshBuilder {
    /// Vertices so far.
    pub vertices: Vec<Vertex>,
    /// Triangle indices into [`Self::vertices`].
    pub indices: Vec<u32>,
    /// Transform applied to everything added from now on.
    transform: Mat4,
}

impl Default for MeshBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl MeshBuilder {
    /// An empty mesh with the identity transform.
    #[must_use]
    pub fn new() -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
            transform: Mat4::IDENTITY,
        }
    }

    /// Runs `f` with `m` applied on top of the current transform, then restores it.
    pub fn with(&mut self, m: Mat4, f: impl FnOnce(&mut Self)) {
        let saved = self.transform;
        self.transform = saved * m;
        f(self);
        self.transform = saved;
    }

    /// Adds one flat triangle (counter-clockwise seen from the front).
    pub fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, color: Rgba) {
        let (a, b, c) = (self.point(a), self.point(b), self.point(c));
        let n = (b - a).cross(c - a).normalize_or(Vec3::Y);
        let base = self.next_index();
        for p in [a, b, c] {
            self.vertices.push(Vertex {
                pos: p.to_array(),
                normal: n.to_array(),
                color,
            });
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    /// Adds a flat quad `a b c d` (counter-clockwise seen from the front).
    pub fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: Rgba) {
        self.tri(a, b, c, color);
        self.tri(a, c, d, color);
    }

    /// Adds an axis-aligned box from `min` to `max`. The top is lightened slightly so
    /// boxes read well even when lit from the side.
    pub fn cuboid(&mut self, min: Vec3, max: Vec3, color: Rgba) {
        let p = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
        let (a, b) = (min, max);
        let top = shade(color, 1.08);
        self.quad(
            p(a.x, b.y, a.z),
            p(a.x, b.y, b.z),
            p(b.x, b.y, b.z),
            p(b.x, b.y, a.z),
            top,
        );
        self.quad(
            p(a.x, a.y, a.z),
            p(b.x, a.y, a.z),
            p(b.x, a.y, b.z),
            p(a.x, a.y, b.z),
            color,
        );
        self.quad(
            p(a.x, a.y, b.z),
            p(b.x, a.y, b.z),
            p(b.x, b.y, b.z),
            p(a.x, b.y, b.z),
            color,
        );
        self.quad(
            p(b.x, a.y, a.z),
            p(a.x, a.y, a.z),
            p(a.x, b.y, a.z),
            p(b.x, b.y, a.z),
            color,
        );
        self.quad(
            p(b.x, a.y, b.z),
            p(b.x, a.y, a.z),
            p(b.x, b.y, a.z),
            p(b.x, b.y, b.z),
            color,
        );
        self.quad(
            p(a.x, a.y, a.z),
            p(a.x, a.y, b.z),
            p(a.x, b.y, b.z),
            p(a.x, b.y, a.z),
            color,
        );
    }

    /// Adds a box centred at `center` with full extents `size`.
    pub fn block(&mut self, center: Vec3, size: Vec3, color: Rgba) {
        self.cuboid(center - size * 0.5, center + size * 0.5, color);
    }

    /// Adds a frustum (tapered prism) along `+y` from `y0` to `y1` with `sides` faces,
    /// bottom radius `r0`, top radius `r1`. `r1 = 0` makes a cone; equal radii a cylinder.
    pub fn frustum(&mut self, y0: f32, y1: f32, r0: f32, r1: f32, sides: u32, color: Rgba) {
        let ring = |r: f32, y: f32, i: u32| {
            let a = std::f32::consts::TAU * ratio(i, sides);
            Vec3::new(a.cos() * r, y, -a.sin() * r)
        };
        for i in 0..sides {
            let (b0, b1) = (ring(r0, y0, i), ring(r0, y0, i + 1));
            let (t0, t1) = (ring(r1, y1, i), ring(r1, y1, i + 1));
            if r1 > 0.0 {
                self.quad(b0, b1, t1, t0, color);
                self.tri(Vec3::new(0.0, y1, 0.0), t0, t1, shade(color, 1.08));
            } else {
                self.tri(b0, b1, t0, color);
            }

            self.tri(Vec3::new(0.0, y0, 0.0), b1, b0, shade(color, 0.8));
        }
    }

    /// Adds a frustum along the local `-z` axis (nose direction) from `z0` to `z1`.
    pub fn frustum_z(&mut self, z0: f32, z1: f32, r0: f32, r1: f32, sides: u32, color: Rgba) {
        let to_z = Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        self.with(to_z, |m| m.frustum(-z0, -z1, r0, r1, sides, color));
    }

    /// Appends another mesh as is (under the current transform).
    pub fn append(&mut self, other: &Self) {
        let base = self.next_index();
        let normal_m = self.transform;
        for v in &other.vertices {
            let n = normal_m
                .transform_vector3(Vec3::from(v.normal))
                .normalize_or(Vec3::Y);
            self.vertices.push(Vertex {
                pos: self.point(Vec3::from(v.pos)).to_array(),
                normal: n.to_array(),
                color: v.color,
            });
        }
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    /// Applies the current transform to a point.
    fn point(&self, p: Vec3) -> Vec3 {
        self.transform.transform_point3(p)
    }

    /// Index the next vertex will get.
    fn next_index(&self) -> u32 {
        u32::try_from(self.vertices.len()).expect("mesh exceeds u32 vertices")
    }
}

/// `i / n` as a float, for spacing points around a circle.
///
/// # Panics
///
/// Panics when `i` or `n` exceed `u16::MAX`; segment counts are small constants.
#[must_use]
pub fn ratio(i: u32, n: u32) -> f32 {
    let to_f = |v: u32| f32::from(u16::try_from(v).expect("segment counts stay small"));
    to_f(i) / to_f(n.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuboid_has_outward_normals() {
        let mut m = MeshBuilder::new();
        m.cuboid(Vec3::splat(-1.0), Vec3::splat(1.0), hex(0x80_80_80));
        assert_eq!(m.vertices.len(), 36);
        for tri in m.indices.chunks(3) {
            let v = m.vertices[tri[0] as usize];
            let center = Vec3::from(v.pos);
            // For a cube centred at the origin, the normal points the same way as the face.
            assert!(Vec3::from(v.normal).dot(center) > 0.0);
        }
    }

    #[test]
    fn frustum_faces_point_outward() {
        let mut m = MeshBuilder::new();
        m.frustum(0.0, 2.0, 1.0, 0.5, 8, hex(0xff_ff_ff));
        let side = m.vertices[0];
        let p = Vec3::from(side.pos);
        assert!(Vec3::from(side.normal).dot(Vec3::new(p.x, 0.0, p.z)) > 0.0);
    }

    #[test]
    fn colour_helpers_saturate() {
        assert_eq!(shade(hex(0x80_80_80), 4.0), [255, 255, 255, 255]);
        assert_eq!(
            mix(hex(0x00_00_00), hex(0xff_ff_ff), 0.5),
            [128, 128, 128, 255]
        );
    }
}
