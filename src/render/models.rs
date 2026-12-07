//! Procedural low-poly models, built from boxes and frustums at start-up.
//!
//! Model space: metres, nose along `-z`, up `+y`, origin at the centre of mass. Rotors are
//! separate meshes so the renderer can spin them.

use glam::{Mat4, Vec3};

use crate::render::mesh::{MeshBuilder, Rgba, hex, shade};

/// Height of a helicopter's main rotor hub above its origin, in metres.
pub const ROTOR_HUB: Vec3 = Vec3::new(0.0, 1.75, 0.3);

/// Position of the gunship's tail rotor hub.
pub const TAIL_HUB: Vec3 = Vec3::new(0.55, 0.9, 8.4);

/// Paint scheme of a helicopter.
#[derive(Debug, Clone, Copy)]
pub struct Livery {
    /// Main body colour.
    pub body: Rgba,
    /// Underside and accent colour.
    pub belly: Rgba,
    /// Canopy glass.
    pub glass: Rgba,
}

/// The player's dark sea-green gunship scheme.
pub const PLAYER_LIVERY: Livery = Livery {
    body: hex(0x3e_5a_4c),
    belly: hex(0xb9_a7_7a),
    glass: hex(0x24_30_4a),
};

/// The enemy's sand-and-rust scheme.
pub const ENEMY_LIVERY: Livery = Livery {
    body: hex(0x9a_7a_52),
    belly: hex(0x5a_4a_3a),
    glass: hex(0x3a_4a_5a),
};

/// The slim tandem-seat attack helicopter: angular fuselage, stub wings with rocket pods
/// and missile rails, chin gun, tail boom and fin.
#[must_use]
pub fn gunship(livery: &Livery) -> MeshBuilder {
    let mut m = MeshBuilder::new();
    let body = livery.body;
    let dark = shade(body, 0.7);
    // Fuselage: nose, cabin, engine deck.
    m.block(Vec3::new(0.0, 0.0, -2.6), Vec3::new(1.2, 1.3, 2.4), body);
    m.block(Vec3::new(0.0, 0.1, 0.2), Vec3::new(1.5, 1.7, 3.6), body);
    m.block(Vec3::new(0.0, 0.95, 0.6), Vec3::new(1.9, 0.7, 2.6), dark);
    m.block(
        Vec3::new(0.0, -0.55, -0.6),
        Vec3::new(1.3, 0.4, 5.2),
        livery.belly,
    );
    // Stepped tandem canopy.
    m.block(
        Vec3::new(0.0, 0.75, -2.7),
        Vec3::new(0.95, 0.6, 1.4),
        livery.glass,
    );
    m.block(
        Vec3::new(0.0, 1.05, -1.4),
        Vec3::new(1.0, 0.65, 1.3),
        livery.glass,
    );
    // Nose sensor turret and chin gun.
    m.block(
        Vec3::new(0.0, -0.1, -4.0),
        Vec3::new(0.7, 0.7, 0.6),
        shade(dark, 0.8),
    );
    m.with(Mat4::from_translation(Vec3::new(0.0, -0.85, -2.4)), |g| {
        g.block(Vec3::ZERO, Vec3::new(0.5, 0.4, 0.5), hex(0x2a_2a_2a));
        g.frustum_z(0.0, -1.6, 0.09, 0.07, 5, hex(0x1e_1e_1e));
    });
    tail(&mut m, body, dark);
    wings(&mut m, body, dark);
    gear(&mut m);
    m
}

/// Tail boom, fin and stabiliser of the gunship.
fn tail(m: &mut MeshBuilder, body: Rgba, dark: Rgba) {
    m.with(Mat4::from_translation(Vec3::new(0.0, 0.45, 2.0)), |t| {
        t.frustum_z(0.0, 6.6, 0.55, 0.28, 6, body);
    });
    m.block(Vec3::new(0.0, 1.35, 8.3), Vec3::new(0.18, 2.0, 1.1), dark);
    m.block(Vec3::new(0.0, 0.5, 8.0), Vec3::new(3.0, 0.12, 0.7), dark);
}

/// Stub wings with a rocket pod and a missile rail on each side.
fn wings(m: &mut MeshBuilder, body: Rgba, dark: Rgba) {
    m.block(Vec3::new(0.0, 0.1, 0.3), Vec3::new(4.6, 0.16, 1.1), dark);
    for side in [-1.0_f32, 1.0] {
        m.with(
            Mat4::from_translation(Vec3::new(1.55 * side, -0.35, 0.2)),
            |p| {
                p.frustum_z(-1.0, 1.0, 0.32, 0.32, 6, shade(body, 0.85));
                p.frustum_z(-1.0, -1.15, 0.32, 0.18, 6, hex(0x2c_2c_2c));
            },
        );
        m.with(
            Mat4::from_translation(Vec3::new(2.2 * side, -0.25, 0.1)),
            |r| {
                r.block(Vec3::ZERO, Vec3::new(0.25, 0.25, 1.8), hex(0x3a_3a_3a));
                r.frustum_z(-0.9, -1.2, 0.12, 0.0, 4, hex(0xd8_d0_c0));
            },
        );
    }
}

/// Fixed landing gear wheels.
fn gear(m: &mut MeshBuilder) {
    let tyre = hex(0x20_20_20);
    for side in [-1.0_f32, 1.0] {
        m.block(
            Vec3::new(0.85 * side, -1.15, -1.6),
            Vec3::new(0.18, 0.9, 0.18),
            hex(0x50_50_50),
        );
        m.block(
            Vec3::new(0.85 * side, -1.45, -1.6),
            Vec3::new(0.25, 0.4, 0.4),
            tyre,
        );
    }
    m.block(Vec3::new(0.0, -0.4, 7.9), Vec3::new(0.2, 0.5, 0.3), tyre);
}

/// A main rotor with `blades` blades of length `radius`, hub at the origin, spinning in
/// the xz plane.
#[must_use]
pub fn rotor(radius: f32, blades: u32) -> MeshBuilder {
    let mut m = MeshBuilder::new();
    m.frustum(-0.25, 0.2, 0.25, 0.18, 6, hex(0x2c_2c_2c));
    let blade = hex(0x26_28_2a);
    for i in 0..blades {
        let angle = std::f32::consts::TAU * crate::render::mesh::ratio(i, blades);
        m.with(Mat4::from_rotation_y(angle), |b| {
            b.block(
                Vec3::new(radius * 0.5, 0.05, 0.0),
                Vec3::new(radius, 0.06, 0.45),
                blade,
            );
            b.block(
                Vec3::new(radius - 0.3, 0.06, 0.0),
                Vec3::new(0.6, 0.07, 0.46),
                hex(0xd8_c0_60),
            );
        });
    }
    m
}

/// A translucent disc that suggests a spinning rotor at speed.
#[must_use]
pub fn rotor_disc(radius: f32) -> MeshBuilder {
    let mut m = MeshBuilder::new();
    let color = [40, 40, 44, 60];
    let n = 16;
    for i in 0..n {
        let a0 = std::f32::consts::TAU * crate::render::mesh::ratio(i, n);
        let a1 = std::f32::consts::TAU * crate::render::mesh::ratio(i + 1, n);
        let p = |a: f32| Vec3::new(a.cos() * radius, 0.0, -a.sin() * radius);
        m.tri(Vec3::ZERO, p(a0), p(a1), color);
    }
    m
}

/// A tail rotor spinning in the yz plane.
#[must_use]
pub fn tail_rotor(radius: f32) -> MeshBuilder {
    let mut m = MeshBuilder::new();
    let blade = hex(0x26_28_2a);
    for angle in [0.0, std::f32::consts::FRAC_PI_2] {
        m.with(Mat4::from_rotation_x(angle), |b| {
            b.block(Vec3::ZERO, Vec3::new(0.06, radius * 2.0, 0.22), blade);
        });
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gunship_fits_its_collision_radius() {
        let m = gunship(&PLAYER_LIVERY);
        assert!(!m.vertices.is_empty());
        for v in &m.vertices {
            let p = Vec3::from(v.pos);
            assert!(p.length() < 10.0, "vertex {p} too far out");
            assert!(p.y > -1.7, "vertex {p} below the skids");
        }
    }
}
