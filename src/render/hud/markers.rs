//! Map markers: enemies and the player on the top-down view, and arrows on the screen
//! edge pointing toward a locked target or an objective that is out of sight.

use game_toolkit::prelude::{BlendMode, Color, Painter};
use glam::Vec2;

use super::{FlightInfo, HUD_GREEN, Mark, NEEDLE_LAYER, shadow_text};

/// Colour of hostile markers.
const HOSTILE: u32 = 0xff_50_40;

/// Colour of objective markers and the objective arrow.
const OBJECTIVE: u32 = 0xff_c8_40;

/// Enemy markers, the player's ring and the objective arrow on the top-down view.
pub(super) fn top_down(p: &mut Painter<'_>, size: Vec2, info: &FlightInfo) {
    for mark in &info.marks {
        enemy(p, mark);
    }

    if let Some((me, nose)) = info.me {
        player(p, me, nose);
    }

    if let Some(goal) = info.goal {
        arrow(p, size, goal, Color::hex(OBJECTIVE), "OBJ");
    }
}

/// The lock: a box around the target with its type and range, or an arrow on the screen
/// edge toward it.
pub(super) fn lock(p: &mut Painter<'_>, size: Vec2, info: &FlightInfo) {
    let Some(lock) = &info.lock else {
        return;
    };

    let red = Color::hex(HOSTILE);
    let text = format!("{} {:.1}KM", lock.label, lock.range / 1000.0);
    if !lock.on_screen {
        arrow(p, size, lock.at, red, &text);
        return;
    }

    let (c, s) = (lock.at, 7.0);
    let corners = [
        [c.x - s, c.y - s],
        [c.x + s, c.y - s],
        [c.x + s, c.y + s],
        [c.x - s, c.y + s],
    ];
    outline(p, &corners, red);
    // Beside the box, so the label never covers the gun cross behind the target.
    shadow_text(p, [c.x + s + 4.0, c.y - 3.0], &text, red);
}

/// An enemy: a diamond on the ground or sea, a chevron in the air; objective targets
/// larger and in amber.
fn enemy(p: &mut Painter<'_>, mark: &Mark) {
    let (color, s) = if mark.objective {
        (Color::hex(OBJECTIVE), 6.0)
    } else {
        (Color::hex(HOSTILE), 4.0)
    };
    let c = mark.at;
    let shape = if mark.air {
        vec![
            [c.x - s, c.y + s],
            [c.x, c.y - s],
            [c.x + s, c.y + s],
            [c.x, c.y + s * 0.3],
        ]
    } else {
        vec![
            [c.x, c.y - s],
            [c.x + s, c.y],
            [c.x, c.y + s],
            [c.x - s, c.y],
        ]
    };
    outline(p, &shape, color);
}

/// The player: a green ring with a tick along the nose, so the gunship is easy to find.
fn player(p: &mut Painter<'_>, me: Vec2, nose: Vec2) {
    let dark = Color::BLACK.with_alpha(0.5);
    p.circle_ex([me.x, me.y], 11.0, 3.0, dark, NEEDLE_LAYER);
    p.circle_ex([me.x, me.y], 11.0, 1.0, HUD_GREEN, NEEDLE_LAYER);
    let dir = (nose - me).normalize_or_zero();
    let (a, b) = (me + dir * 11.0, me + dir * 19.0);
    let blend = BlendMode::Alpha;
    p.line_ex([a.x, a.y], [b.x, b.y], 3.0, dark, NEEDLE_LAYER, blend);
    p.line_ex([a.x, a.y], [b.x, b.y], 1.0, HUD_GREEN, NEEDLE_LAYER, blend);
}

/// A triangle at edge point `at`, pointing away from the screen centre, labelled `text`
/// on its inner side.
fn arrow(p: &mut Painter<'_>, size: Vec2, at: Vec2, color: Color, text: &str) {
    let dir = (at - size * 0.5).normalize_or_zero();
    let across = dir.perp();
    let tip = at + dir * 5.0;
    let (l, r) = (at - dir * 4.0 + across * 5.0, at - dir * 4.0 - across * 5.0);
    let tri = [[tip.x, tip.y], [l.x, l.y], [r.x, r.y]];
    p.polygon(&tri, Color::BLACK.with_alpha(0.5), NEEDLE_LAYER);
    outline(p, &tri, color);
    let width = 6.0 * f32::from(u16::try_from(text.len()).unwrap_or(0));
    let label = at - dir * 16.0 - Vec2::new(width * 0.5 * (1.0 + dir.x), 3.0 + 4.0 * dir.y);
    shadow_text(p, [label.x, label.y], text, color);
}

/// A closed outline through `points` in `color` over a dark halo, readable on any ground.
fn outline(p: &mut Painter<'_>, points: &[[f32; 2]], color: Color) {
    let blend = BlendMode::Alpha;
    let halo = Color::BLACK.with_alpha(0.55);
    for (width, c) in [(3.0, halo), (1.0, color)] {
        for (i, &a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            p.line_ex(a, b, width, c, NEEDLE_LAYER, blend);
        }
    }
}
