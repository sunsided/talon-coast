//! Models of the occupying force: jets, air defences, bunkers and warships.
//!
//! Turrets and radar dishes are separate meshes so the renderer can turn them; their
//! pivots sit at the origin and the matching mount heights are exported as constants.

use glam::{Mat4, Vec3};

use crate::render::mesh::{MeshBuilder, Rgba, hex, shade};

/// Sand camouflage of ground equipment.
const SAND: Rgba = hex(0xa8_8a_5a);

/// Dark olive of vehicle details.
const OLIVE: Rgba = hex(0x4a_4a32);

/// Weathered concrete.
const CONCRETE: Rgba = hex(0x8e_88_7c);

/// Naval haze grey.
const HAZE: Rgba = hex(0x7c_84_8c);

/// Height of the radar dish pivot above the site origin.
pub const RADAR_PIVOT: f32 = 13.0;

/// Height of the SAM and flak turret pivots above the site origin.
pub const TURRET_PIVOT: f32 = 1.6;

/// Enemy jet fighter: swept wings, twin fins, nose along `-z`, about 15 m long.
#[must_use]
pub fn fighter() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    let body = hex(0x8a_8e_86);
    let dark = shade(body, 0.6);
    m.frustum_z(7.5, -4.0, 0.7, 0.95, 8, body);
    m.frustum_z(-4.0, -8.0, 0.95, 0.05, 8, body);
    m.block(
        Vec3::new(0.0, 0.75, -4.5),
        Vec3::new(0.8, 0.6, 2.4),
        hex(0x30_40_50),
    );
    for side in [-1.0, 1.0] {
        let tip = Vec3::new(side * 5.6, 0.0, 4.4);
        m.tri(
            Vec3::new(side * 0.8, 0.0, -2.5),
            Vec3::new(side * 0.8, 0.0, 4.8),
            tip,
            body,
        );
        m.tri(
            Vec3::new(side * 0.8, 0.0, 4.8),
            Vec3::new(side * 0.8, 0.0, -2.5),
            tip,
            dark,
        );
        let fin = Vec3::new(side * 1.2, 3.0, 7.6);
        m.tri(
            Vec3::new(side * 0.5, 0.4, 4.6),
            Vec3::new(side * 0.5, 0.4, 7.5),
            fin,
            dark,
        );
        m.tri(
            Vec3::new(side * 0.5, 0.4, 7.5),
            Vec3::new(side * 0.5, 0.4, 4.6),
            fin,
            dark,
        );
        let stab = Vec3::new(side * 2.6, 0.0, 8.0);
        m.tri(
            Vec3::new(side * 0.6, 0.0, 6.0),
            Vec3::new(side * 0.6, 0.0, 7.8),
            stab,
            dark,
        );
        m.tri(
            Vec3::new(side * 0.6, 0.0, 7.8),
            Vec3::new(side * 0.6, 0.0, 6.0),
            stab,
            dark,
        );
    }
    m.frustum_z(7.5, 7.9, 0.6, 0.5, 8, hex(0x22_20_20));
    m
}

/// Radar site: equipment hut and a lattice mast; the dish is [`radar_dish`].
#[must_use]
pub fn radar_base() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    m.block(
        Vec3::new(-5.0, 1.4, 3.0),
        Vec3::new(6.0, 2.8, 4.0),
        CONCRETE,
    );
    m.block(
        Vec3::new(-5.0, 2.9, 3.0),
        Vec3::new(6.4, 0.2, 4.4),
        shade(CONCRETE, 0.7),
    );
    m.frustum(0.0, RADAR_PIVOT - 0.5, 1.6, 0.5, 4, OLIVE);
    m.block(Vec3::ZERO, Vec3::new(5.0, 0.4, 5.0), shade(CONCRETE, 0.8));
    m
}

/// A curved search-radar dish facing `-z`, pivot at its mount.
#[must_use]
pub fn radar_dish() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    let face = hex(0xd8_d4_c8);
    let back = shade(face, 0.6);
    let (width, height) = (9.0_f32, 3.2_f32);
    let bow = |x: f32| 1.2 * (x / (width * 0.5)).powi(2);
    for i in 0..6_u8 {
        let x0 = -width * 0.5 + width * f32::from(i) / 6.0;
        let x1 = x0 + width / 6.0;
        let (lo0, lo1) = (
            Vec3::new(x0, -height * 0.5, bow(x0)),
            Vec3::new(x1, -height * 0.5, bow(x1)),
        );
        let (hi1, hi0) = (
            Vec3::new(x1, height * 0.5, bow(x1)),
            Vec3::new(x0, height * 0.5, bow(x0)),
        );
        m.quad(lo0, lo1, hi1, hi0, face);
        m.quad(hi0, hi1, lo1, lo0, back);
    }
    m.block(Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.6, 0.6, 2.0), OLIVE);
    m
}

/// SAM site: sandbagged pad with a tracked chassis; the launcher is [`sam_launcher`].
#[must_use]
pub fn sam_base() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    revetment(&mut m, 7.0);
    m.block(Vec3::new(0.0, 0.7, 0.0), Vec3::new(3.4, 1.0, 6.0), SAND);
    m.block(Vec3::new(0.0, 0.3, 0.0), Vec3::new(3.8, 0.6, 6.4), OLIVE);
    m
}

/// Four-tube missile launcher, tubes along `-z`, pivot at its trunnion.
#[must_use]
pub fn sam_launcher() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    m.block(
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.2, 0.8, 1.2),
        shade(SAND, 0.8),
    );
    for (x, y) in [(-0.55, 0.45), (0.55, 0.45), (-0.55, 1.25), (0.55, 1.25)] {
        m.block(Vec3::new(x, y, -0.5), Vec3::new(0.75, 0.75, 5.0), SAND);
        m.block(
            Vec3::new(x, y, -3.05),
            Vec3::new(0.55, 0.55, 0.1),
            hex(0x20_20_18),
        );
    }
    m
}

/// Flak site: sandbag ring around a gun mount; the guns are [`flak_guns`].
#[must_use]
pub fn flak_base() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    revetment(&mut m, 5.0);
    m.frustum(0.0, 1.2, 1.4, 1.1, 8, OLIVE);
    m
}

/// Twin anti-aircraft cannon with a small shield, barrels along `-z`.
#[must_use]
pub fn flak_guns() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    m.block(Vec3::new(0.0, 0.3, 0.3), Vec3::new(2.0, 1.0, 1.6), SAND);
    m.block(
        Vec3::new(0.0, 0.8, -0.6),
        Vec3::new(2.2, 1.2, 0.15),
        shade(SAND, 0.85),
    );
    for x in [-0.45, 0.45] {
        m.with(Mat4::from_translation(Vec3::new(x, 0.6, 0.0)), |b| {
            b.frustum_z(0.0, -4.2, 0.12, 0.1, 5, hex(0x30_30_2a));
        });
    }
    m
}

/// Concrete pillbox with a firing slit and an earth berm.
#[must_use]
pub fn bunker() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    m.frustum(0.0, 2.0, 9.5, 8.0, 8, hex(0x6a_6a_48));
    m.frustum(2.0, 4.2, 6.0, 5.2, 8, CONCRETE);
    m.frustum(4.2, 4.8, 5.2, 4.0, 8, shade(CONCRETE, 0.85));
    m.block(
        Vec3::new(0.0, 3.2, -5.4),
        Vec3::new(4.5, 0.5, 0.8),
        hex(0x14_14_12),
    );
    m
}

/// Missile frigate, bow along `-z`, about 80 m long, waterline at `y = 0`.
#[must_use]
pub fn frigate() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    hull(&mut m, 80.0, 10.0, 5.0);
    m.block(Vec3::new(0.0, 7.0, 4.0), Vec3::new(8.0, 4.0, 22.0), HAZE);
    m.block(
        Vec3::new(0.0, 10.5, -1.0),
        Vec3::new(6.0, 3.0, 9.0),
        shade(HAZE, 1.1),
    );
    m.block(
        Vec3::new(0.0, 11.0, -5.6),
        Vec3::new(5.6, 1.0, 0.2),
        hex(0x20_28_30),
    );
    m.frustum(12.0, 22.0, 0.6, 0.3, 4, shade(HAZE, 0.8));
    m.block(
        Vec3::new(0.0, 19.0, 0.0),
        Vec3::new(4.0, 0.3, 0.3),
        shade(HAZE, 0.8),
    );
    m.with(Mat4::from_translation(Vec3::new(0.0, 9.0, 4.0)), |f| {
        f.frustum(0.0, 4.0, 1.8, 1.4, 8, shade(HAZE, 0.7));
    });
    m.with(Mat4::from_translation(Vec3::new(0.0, 5.0, -24.0)), |g| {
        g.frustum(0.0, 1.6, 2.2, 1.6, 8, HAZE);
        g.frustum_z(0.0, -5.0, 0.22, 0.18, 5, shade(HAZE, 0.6));
    });
    m.block(
        Vec3::new(0.0, 5.6, 22.0),
        Vec3::new(9.0, 1.2, 14.0),
        shade(HAZE, 0.9),
    );
    m
}

/// Fast patrol boat with a deck gun, bow along `-z`, about 22 m long.
#[must_use]
pub fn patrol_boat() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    hull(&mut m, 22.0, 4.6, 2.2);
    m.block(Vec3::new(0.0, 3.4, 1.5), Vec3::new(3.2, 2.4, 6.0), HAZE);
    m.block(
        Vec3::new(0.0, 4.0, -1.55),
        Vec3::new(3.0, 0.8, 0.1),
        hex(0x20_28_30),
    );
    m.frustum(4.6, 7.5, 0.2, 0.1, 4, shade(HAZE, 0.7));
    m.with(Mat4::from_translation(Vec3::new(0.0, 2.2, -6.0)), |g| {
        g.frustum(0.0, 0.8, 0.9, 0.7, 6, HAZE);
        g.frustum_z(0.0, -2.4, 0.1, 0.08, 5, shade(HAZE, 0.5));
    });
    m
}

/// A pointed ship hull: deck at `deck` metres, `beam` wide, `length` long, with a dark
/// boot-top at the waterline.
fn hull(m: &mut MeshBuilder, length: f32, beam: f32, deck: f32) {
    let half = length * 0.5;
    let half_beam = beam * 0.5;
    let side = shade(HAZE, 0.85);
    let boot = hex(0x5a_2a_24);
    let bow = Vec3::new(0.0, deck + 0.6, -half);
    let keel_bow = Vec3::new(0.0, -1.0, -half * 0.8);
    for sign in [-1.0_f32, 1.0] {
        let top_fwd = Vec3::new(sign * half_beam, deck, -half * 0.55);
        let top_aft = Vec3::new(sign * half_beam, deck, half);
        let low_fwd = Vec3::new(sign * half_beam * 0.8, -1.0, -half * 0.5);
        let low_aft = Vec3::new(sign * half_beam * 0.8, -1.0, half);
        let (q0, q1, q2, q3) = if sign > 0.0 {
            (top_fwd, top_aft, low_aft, low_fwd)
        } else {
            (top_aft, top_fwd, low_fwd, low_aft)
        };
        m.quad(q0, q1, q2, q3, side);
        if sign > 0.0 {
            m.quad(bow, top_fwd, low_fwd, keel_bow, side);
        } else {
            m.quad(top_fwd, bow, keel_bow, low_fwd, side);
        }
        m.block(
            Vec3::new(sign * half_beam * 0.92, 0.0, 0.0),
            Vec3::new(0.3, 0.6, length * 0.9),
            boot,
        );
    }
    let deck_color = hex(0x5c_6064);
    m.tri(
        bow,
        Vec3::new(half_beam, deck, -half * 0.55),
        Vec3::new(-half_beam, deck, -half * 0.55),
        deck_color,
    );
    m.quad(
        Vec3::new(-half_beam, deck, -half * 0.55),
        Vec3::new(half_beam, deck, -half * 0.55),
        Vec3::new(half_beam, deck, half),
        Vec3::new(-half_beam, deck, half),
        deck_color,
    );
    m.quad(
        Vec3::new(-half_beam, deck, half),
        Vec3::new(half_beam, deck, half),
        Vec3::new(half_beam * 0.8, -1.0, half),
        Vec3::new(-half_beam * 0.8, -1.0, half),
        side,
    );
}

/// A ring of sandbag segments of `radius` metres around a site.
fn revetment(m: &mut MeshBuilder, radius: f32) {
    let bags = hex(0x9a_8a_60);
    for i in 0..10_u8 {
        if i == 7 {
            continue;
        }

        let a = f32::from(i) * std::f32::consts::TAU / 10.0;
        let at = Vec3::new(a.cos() * radius, 0.6, a.sin() * radius);
        m.with(
            Mat4::from_translation(at) * Mat4::from_rotation_y(-a),
            |s| {
                s.block(Vec3::ZERO, Vec3::new(1.2, 1.2, radius * 0.6), bags);
            },
        );
    }
}
