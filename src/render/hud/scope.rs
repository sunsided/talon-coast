//! The radar scope: a heading-up plan view of enemies around the gunship.

use game_toolkit::prelude::{BlendMode, Color, Painter};
use glam::Vec2;

use super::{GAUGE_LAYER, NEEDLE_LAYER};

/// Range covered by the scope's radius, in metres.
pub const SCOPE_RANGE: f32 = 3000.0;

/// One contact on the scope.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blip {
    /// Offset from the gunship in metres: `x` to the right, `y` ahead.
    pub offset: Vec2,
    /// Whether it flies.
    pub air: bool,
    /// Whether the current objective asks for it.
    pub objective: bool,
}

/// Draws the scope centred on `center` with `radius` pixels.
pub fn scope(p: &mut Painter<'_>, center: Vec2, radius: f32, blips: &[Blip]) {
    let c = [center.x, center.y];
    p.circle_ex(c, radius + 1.5, 0.0, Color::hex(0x3a_46_56), GAUGE_LAYER);
    p.circle_ex(
        c,
        radius,
        0.0,
        Color::hex(0x08_14_10).with_alpha(0.85),
        GAUGE_LAYER,
    );
    let grid = Color::hex(0x2a_6a_40);
    p.circle_ex(c, radius * 0.5, 1.0, grid, GAUGE_LAYER);
    let blend = BlendMode::Alpha;
    p.line_ex(
        [c[0] - radius, c[1]],
        [c[0] + radius, c[1]],
        1.0,
        grid,
        GAUGE_LAYER,
        blend,
    );
    p.line_ex(
        [c[0], c[1] - radius],
        [c[0], c[1] + radius],
        1.0,
        grid,
        GAUGE_LAYER,
        blend,
    );
    p.rect_ex(
        [c[0] - 1.0, c[1] - 1.0],
        [3.0, 3.0],
        Color::hex(0x8c_ff_a0),
        NEEDLE_LAYER,
        blend,
    );
    for b in blips {
        let at = b.offset / SCOPE_RANGE * radius;
        if at.length() > radius {
            continue;
        }

        let (color, size) = match (b.objective, b.air) {
            (true, _) => (Color::hex(0xff_e0_40), 3.0),
            (false, true) => (Color::hex(0xff_50_40), 2.0),
            (false, false) => (Color::hex(0xff_a0_50), 2.0),
        };
        let pos = [center.x + at.x - size * 0.5, center.y - at.y - size * 0.5];
        p.rect_ex(pos, [size, size], color, NEEDLE_LAYER, blend);
    }
}
