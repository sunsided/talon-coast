//! The cockpit overlay: canopy glass and frame, the arched glare shield, an instrument
//! panel with round gauges and two multi-function displays, and the head-up symbology.
//!
//! Everything fixed to the airframe moves by [`FlightInfo::head`] when the pilot turns
//! their head, so the frame slides away and the side windows open up. The head-up
//! symbols follow the projected nose, so the gun cross always marks where shots go.

use game_toolkit::prelude::{BlendMode, Color, Painter};
use glam::Vec2;

use super::{
    FRAME_LAYER, FlightInfo, GAUGE_LAYER, HUD_GREEN, NEEDLE_LAYER, heading_degrees, int, scope,
    weapons,
};
use crate::sim::components::PoseData;

/// Top of the instrument panel as a fraction of the canvas height.
const PANEL_TOP: f32 = 0.74;

/// How far the frame and panel reach past the canvas, in pixels, so a turned head never
/// uncovers their ends.
const BLEED: f32 = 420.0;

/// Darkest frame metal, in shadow.
const METAL_DARK: u32 = 0x12_18_22;

/// Frame metal facing the light.
const METAL: u32 = 0x26_30_3e;

/// Thin highlight along lit frame edges.
const METAL_EDGE: u32 = 0x4e_5e_72;

/// Pixels per degree of the head-up heading tape.
const TAPE_SCALE: f32 = 3.0;

/// Point `(x, y)` of the airframe-fixed layout, moved by the head offset `o`.
fn at(o: Vec2, x: f32, y: f32) -> [f32; 2] {
    [x + o.x, y + o.y]
}

/// Draws the whole cockpit for `info` on a `size` canvas.
pub(super) fn draw(p: &mut Painter<'_>, size: Vec2, info: &FlightInfo) {
    let o = info.head;
    glass(p, size, o);
    frame(p, size, o);
    glare_shield(p, size, o);
    panel(p, size, o);
    gauges(p, size, info);
    displays(p, size, info);
    head_up(p, size, info);
}

/// A faint blue tint toward the canopy top and one soft reflection streak.
fn glass(p: &mut Painter<'_>, size: Vec2, o: Vec2) {
    let (w, top) = (size.x, size.y * PANEL_TOP);
    let tint = Color::hex(0x20_34_50).with_alpha(0.22);
    let clear = Color::hex(0x20_34_50).with_alpha(0.0);
    let pane = [
        at(o, -BLEED, 0.0),
        at(o, w + BLEED, 0.0),
        at(o, w + BLEED, top * 0.55),
        at(o, -BLEED, top * 0.55),
    ];
    p.quad_colored(pane, [tint, tint, clear, clear], FRAME_LAYER);
    let streak = [
        at(o, w * 0.62, 0.0),
        at(o, w * 0.69, 0.0),
        at(o, w * 0.49, top),
        at(o, w * 0.44, top),
    ];
    let shine = Color::hex(0xff_f4_e8);
    let fade = [
        shine.with_alpha(0.07),
        shine.with_alpha(0.07),
        shine.with_alpha(0.0),
        shine.with_alpha(0.0),
    ];
    p.quad_colored(streak, fade, FRAME_LAYER);
}

/// The canopy bow across the top, a short centre bow and the two side pillars.
fn frame(p: &mut Painter<'_>, size: Vec2, o: Vec2) {
    let (dark, metal) = (Color::hex(METAL_DARK), Color::hex(METAL));
    let w = size.x;
    let bow = [
        at(o, -BLEED, -BLEED),
        at(o, w + BLEED, -BLEED),
        at(o, w + BLEED, 10.0),
        at(o, -BLEED, 18.0),
    ];
    p.quad_colored(bow, [dark, dark, metal, metal], FRAME_LAYER);
    edge(p, bow[3], bow[2]);
    let centre = [
        at(o, w * 0.5 - 3.0, 0.0),
        at(o, w * 0.5 + 3.0, 0.0),
        at(o, w * 0.5 + 2.0, 28.0),
        at(o, w * 0.5 - 2.0, 28.0),
    ];
    p.quad_colored(centre, [metal, metal, dark, dark], FRAME_LAYER);
    pillar(p, size, o, false);
    pillar(p, size, o, true);
}

/// One slanted side pillar, lit along its inner edge; `right` mirrors it.
fn pillar(p: &mut Painter<'_>, size: Vec2, o: Vec2, right: bool) {
    let panel = size.y * PANEL_TOP;
    let x = |inset: f32| if right { size.x - inset } else { inset };
    // The inner edge runs from 22 px at the top to 46 px at the panel.
    let inner = |y: f32| 22.0 + 24.0 * y / panel;
    let (top, bottom) = (-BLEED, panel + 14.0);
    let pts = [
        at(o, x(inner(top) - 36.0), top),
        at(o, x(inner(top)), top),
        at(o, x(inner(bottom)), bottom),
        at(o, x(inner(bottom) - 36.0), bottom),
    ];
    let (dark, metal) = (Color::hex(METAL_DARK), Color::hex(METAL));
    p.quad_colored(pts, [dark, metal, metal, dark], FRAME_LAYER);
    edge(p, pts[1], pts[2]);
}

/// A thin highlight line along a lit frame edge.
fn edge(p: &mut Painter<'_>, a: [f32; 2], b: [f32; 2]) {
    let lit = Color::hex(METAL_EDGE);
    p.line_ex(a, b, 1.0, lit, FRAME_LAYER, BlendMode::Alpha);
}

/// The coaming over the panel: an arch, highest in the middle, lit along its lip.
fn glare_shield(p: &mut Painter<'_>, size: Vec2, o: Vec2) {
    let (w, panel) = (size.x, size.y * PANEL_TOP);
    let steps = 24_u8;
    let lip: Vec<[f32; 2]> = (0..=steps)
        .map(|i| {
            let frac = f32::from(i) / f32::from(steps);
            let x = (w + 2.0 * BLEED).mul_add(frac, -BLEED);
            let rise = (std::f32::consts::PI * (x / w).clamp(0.0, 1.0)).sin();
            at(o, x, 20.0f32.mul_add(-rise, panel + 8.0))
        })
        .collect();
    let mut shape = lip.clone();
    shape.push(at(o, w + BLEED, panel + 16.0));
    shape.push(at(o, -BLEED, panel + 16.0));
    let mut colors = vec![Color::hex(0x30_3a_48).to_array(); lip.len()];
    colors.extend([Color::hex(METAL_DARK).to_array(); 2]);
    p.polygon_colored(&shape, &colors, FRAME_LAYER);
    for pair in lip.windows(2) {
        edge(p, pair[0], pair[1]);
    }
}

/// The panel face, darkening toward the pilot's knees, with four screws.
fn panel(p: &mut Painter<'_>, size: Vec2, o: Vec2) {
    let (w, h, top) = (size.x, size.y, size.y * PANEL_TOP + 14.0);
    let face = [
        at(o, -BLEED, top),
        at(o, w + BLEED, top),
        at(o, w + BLEED, h + BLEED),
        at(o, -BLEED, h + BLEED),
    ];
    let (upper, lower) = (Color::hex(0x2a_33_40), Color::hex(0x0e_12_18));
    p.quad_colored(face, [upper, upper, lower, lower], FRAME_LAYER);
    let screw = Color::hex(0x56_62_72);
    for (x, y) in [
        (12.0, top + 8.0),
        (w - 12.0, top + 8.0),
        (12.0, h - 8.0),
        (w - 12.0, h - 8.0),
    ] {
        p.circle_ex(at(o, x, y), 1.5, 0.0, screw, GAUGE_LAYER);
    }
}

/// Centre and gauge radius of the panel's instrument row.
fn instrument_row(size: Vec2, o: Vec2) -> (Vec2, f32) {
    let top = size.y * PANEL_TOP;
    let centre = Vec2::new(size.x * 0.5, (size.y - top).mul_add(0.52, top)) + o;
    (centre, (size.y - top) * 0.34)
}

/// The attitude indicator flanked by airspeed, altitude, vertical speed and heading.
fn gauges(p: &mut Painter<'_>, size: Vec2, info: &FlightInfo) {
    let (c, r) = instrument_row(size, info.head);
    attitude(p, c, r, &info.pose);
    let speed = info.speed * 1.944;
    let beside = |k: f32| c + Vec2::new(r * k, 0.0);
    dial(p, beside(-2.4), r * 0.85, speed / 200.0, "KT", int(speed));
    let alt = info.radar_alt;
    dial(p, beside(2.4), r * 0.85, alt / 1000.0, "ALT", int(alt));
    let vs = (info.climb / 20.0).clamp(-1.0, 1.0).mul_add(0.4, 0.5);
    dial(p, beside(-4.4), r * 0.7, vs, "VS", int(info.climb));
    let hdg = heading_degrees(info.pose.yaw);
    let turn = f32::from(u16::try_from(hdg).unwrap_or(0)) / 360.0;
    dial(p, beside(4.4), r * 0.7, turn, "HDG", i64::from(hdg));
}

/// A round gauge with a needle at `fraction` of a full turn and a numeric readout.
fn dial(p: &mut Painter<'_>, c: Vec2, r: f32, fraction: f32, label: &str, value: i64) {
    bezel(p, c, r);
    p.circle_ex([c.x, c.y], r, 0.0, Color::hex(0x0a_0d_12), GAUGE_LAYER);
    dial_ticks(p, c, r);
    let a = std::f32::consts::TAU * fraction.clamp(0.0, 1.0);
    let tip = c + Vec2::new(a.sin(), -a.cos()) * r * 0.75;
    let needle = Color::hex(0xff_a0_40);
    p.line_ex(
        [c.x, c.y],
        [tip.x, tip.y],
        2.0,
        needle,
        NEEDLE_LAYER,
        BlendMode::Alpha,
    );
    p.circle_ex([c.x, c.y], 2.0, 0.0, Color::hex(0x3a_46_56), NEEDLE_LAYER);
    let grey = Color::hex(0x8a_96_a8);
    p.pixel_text_ex([c.x - 8.0, c.y - r * 0.5], label, 1, grey, NEEDLE_LAYER);
    let white = Color::hex(0xe8_ec_f0);
    let text = value.to_string();
    p.pixel_text_ex([c.x - 8.0, c.y + r * 0.3], &text, 1, white, NEEDLE_LAYER);
}

/// A gauge's metal bezel with a lit rim, so it stands off the panel.
fn bezel(p: &mut Painter<'_>, c: Vec2, r: f32) {
    p.circle_ex(
        [c.x, c.y],
        r + 3.0,
        0.0,
        Color::hex(0x3a_46_56),
        GAUGE_LAYER,
    );
    let rim = Color::hex(METAL_EDGE).with_alpha(0.8);
    p.circle_ex([c.x, c.y], r + 3.0, 1.0, rim, GAUGE_LAYER);
}

/// Twelve tick marks around a gauge face.
fn dial_ticks(p: &mut Painter<'_>, c: Vec2, r: f32) {
    let tick = Color::hex(0xc8_d0_d8);
    for i in 0..12_u8 {
        let angle = std::f32::consts::TAU * f32::from(i) / 12.0;
        let dir = Vec2::new(angle.sin(), -angle.cos());
        let (inner, outer) = (c + dir * r * 0.8, c + dir * r * 0.95);
        let (from, to) = ([inner.x, inner.y], [outer.x, outer.y]);
        p.line_ex(from, to, 1.0, tick, NEEDLE_LAYER, BlendMode::Alpha);
    }
}

/// Attitude indicator: sky and ground split by a horizon that rolls and pitches with the
/// aircraft, with a fixed aircraft symbol on top.
fn attitude(p: &mut Painter<'_>, c: Vec2, r: f32, pose: &PoseData) {
    bezel(p, c, r);
    p.circle_ex([c.x, c.y], r, 0.0, Color::hex(0x4a_90_d0), GAUGE_LAYER);
    let ground = horizon_polygon(c, r, pose.pitch, pose.roll);
    p.polygon(&ground, Color::hex(0x8a_5a_30), GAUGE_LAYER);
    let wing = Color::hex(0xff_c0_40);
    for (a, b) in [(-0.6, -0.2), (0.2, 0.6)] {
        let (from, to) = ([c.x + r * a, c.y], [c.x + r * b, c.y]);
        p.line_ex(from, to, 2.0, wing, NEEDLE_LAYER, BlendMode::Alpha);
    }

    p.circle_ex([c.x, c.y], 2.0, 0.0, wing, NEEDLE_LAYER);
}

/// The ground half of an attitude ball of radius `r` at `c`: the disc clipped by the
/// horizon line, which is offset by `pitch` and rotated by `roll`.
#[must_use]
pub fn horizon_polygon(c: Vec2, r: f32, pitch: f32, roll: f32) -> Vec<[f32; 2]> {
    // Screen y grows downward; the horizon normal points toward the ground side.
    let normal = Vec2::new(-roll.sin(), roll.cos());
    let offset = (pitch * 1.8).clamp(-0.95, 0.95) * r;
    let steps = 40_u8;
    (0..steps)
        .map(|i| {
            let a = std::f32::consts::TAU * f32::from(i) / f32::from(steps);
            let q = Vec2::new(a.cos(), a.sin()) * r;
            // Points on the sky side are pulled onto the horizon line.
            let side = q.dot(normal) - offset;
            let q = if side < 0.0 { q - normal * side } else { q };
            [c.x + q.x, c.y + q.y]
        })
        .collect()
}

/// The two multi-function displays: radar scope on the left, stores and hull on the right.
fn displays(p: &mut Painter<'_>, size: Vec2, info: &FlightInfo) {
    let (row, _) = instrument_row(size, info.head);
    let half = (size.y * (1.0 - PANEL_TOP)) * 0.42;
    let left = Vec2::new(size.x.mul_add(0.11, info.head.x), row.y);
    let right = Vec2::new(size.x.mul_add(0.89, info.head.x), row.y);
    screen(p, left, half);
    scope::scope(p, left, half * 0.78, &info.blips);
    screen(p, right, half);
    let corner = right - Vec2::splat(half) + Vec2::new(6.0, 8.0);
    weapons(p, corner, info);
    hull_bar(
        p,
        corner + Vec2::new(0.0, 36.0),
        half * 2.0 - 12.0,
        info.health,
    );
}

/// A display bezel of half-size `half` around `c`, with soft-key nubs and a dark screen.
fn screen(p: &mut Painter<'_>, c: Vec2, half: f32) {
    let blend = BlendMode::Alpha;
    let outer = half + 5.0;
    let corner = [c.x - outer, c.y - outer];
    p.rect_ex(
        corner,
        [outer * 2.0, outer * 2.0],
        Color::hex(0x000c_1016),
        GAUGE_LAYER,
        blend,
    );
    let rim = Color::hex(METAL_EDGE).with_alpha(0.7);
    p.rect_outline_ex(
        corner,
        [outer * 2.0, outer * 2.0],
        1.0,
        rim,
        GAUGE_LAYER,
        blend,
    );
    let glass = Color::hex(0x06_12_0c);
    let inner = [c.x - half, c.y - half];
    p.rect_ex(inner, [half * 2.0, half * 2.0], glass, GAUGE_LAYER, blend);
    let nub = Color::hex(0x3a_46_56);
    for k in [-0.5, 0.0, 0.5] {
        let x = c.x + half * k - 3.0;
        for y in [c.y - outer - 1.0, c.y + outer - 1.0] {
            p.rect_ex([x, y], [6.0, 3.0], nub, GAUGE_LAYER, blend);
        }
    }
}

/// Hull integrity as a labelled bar `width` pixels wide: green, amber, then red.
fn hull_bar(p: &mut Painter<'_>, at: Vec2, width: f32, health: f32) {
    let color = if health > 0.6 {
        Color::hex(0x40_e0_70)
    } else if health > 0.3 {
        Color::hex(0xff_b0_30)
    } else {
        Color::hex(0xff_30_20)
    };
    p.pixel_text_ex([at.x, at.y], "HULL", 1, HUD_GREEN, NEEDLE_LAYER);
    let blend = BlendMode::Alpha;
    let track = Color::hex(0x1a_2a_20);
    p.rect_ex(
        [at.x, at.y + 10.0],
        [width, 4.0],
        track,
        NEEDLE_LAYER,
        blend,
    );
    let fill = width * health.clamp(0.0, 1.0);
    p.rect_ex([at.x, at.y + 10.0], [fill, 4.0], color, NEEDLE_LAYER, blend);
}

/// Head-up symbols on the gun line: the boresight cross with speed and altitude beside
/// it, the horizon bars and a heading tape above.
fn head_up(p: &mut Painter<'_>, size: Vec2, info: &FlightInfo) {
    let Some(c) = info.boresight else {
        return;
    };

    let blend = BlendMode::Alpha;
    let s = 6.0;
    p.line_ex(
        [c.x - s, c.y],
        [c.x + s, c.y],
        1.0,
        HUD_GREEN,
        NEEDLE_LAYER,
        blend,
    );
    p.line_ex(
        [c.x, c.y - s],
        [c.x, c.y + s],
        1.0,
        HUD_GREEN,
        NEEDLE_LAYER,
        blend,
    );
    let spd = format!("{:>3}", int(info.speed * 1.944));
    let alt = format!("{:>4}", int(info.radar_alt));
    p.pixel_text_ex([c.x - 90.0, c.y - 3.0], &spd, 1, HUD_GREEN, NEEDLE_LAYER);
    p.pixel_text_ex([c.x + 70.0, c.y - 3.0], &alt, 1, HUD_GREEN, NEEDLE_LAYER);
    horizon_bars(p, size, c, &info.pose);
    heading_tape(p, Vec2::new(c.x, c.y - 62.0), info.pose.yaw);
}

/// Two horizon bars either side of the boresight, offset by pitch and tilted by roll, so
/// the HUD shows the attitude against the real horizon.
fn horizon_bars(p: &mut Painter<'_>, size: Vec2, c: Vec2, pose: &PoseData) {
    let focal = size.y * 0.714;
    let normal = Vec2::new(-pose.roll.sin(), pose.roll.cos());
    let along = normal.perp();
    let mid = c + normal * pose.pitch * focal;
    for k in [-1.0, 1.0] {
        let (a, b) = (mid + along * 24.0 * k, mid + along * 64.0 * k);
        let line = HUD_GREEN.with_alpha(0.7);
        p.line_ex(
            [a.x, a.y],
            [b.x, b.y],
            1.0,
            line,
            NEEDLE_LAYER,
            BlendMode::Alpha,
        );
    }
}

/// A heading tape centred on `c`: ticks every ten degrees, labelled every thirty, with a
/// caret under the current heading.
fn heading_tape(p: &mut Painter<'_>, c: Vec2, yaw: f32) {
    let whole = i32::try_from(heading_degrees(yaw)).unwrap_or(0);
    let heading = f32::from(i16::try_from(whole).unwrap_or(0));
    let blend = BlendMode::Alpha;
    let first = (whole - 21).div_euclid(10) * 10;
    for tick in (first..=first + 60).step_by(10) {
        let deg = f32::from(i16::try_from(tick).unwrap_or(0));
        let x = (deg - heading).mul_add(TAPE_SCALE, c.x);
        if (x - c.x).abs() > 32.0 * TAPE_SCALE {
            continue;
        }

        let major = tick.rem_euclid(30) == 0;
        let len = if major { 5.0 } else { 3.0 };
        p.line_ex(
            [x, c.y],
            [x, c.y - len],
            1.0,
            HUD_GREEN,
            NEEDLE_LAYER,
            blend,
        );
        if major {
            let label = format!("{:02}", tick.rem_euclid(360) / 10);
            p.pixel_text_ex([x - 5.0, c.y - 14.0], &label, 1, HUD_GREEN, NEEDLE_LAYER);
        }
    }

    let caret = [
        [c.x, c.y + 2.0],
        [c.x - 3.0, c.y + 6.0],
        [c.x + 3.0, c.y + 6.0],
    ];
    p.polygon(&caret, HUD_GREEN, NEEDLE_LAYER);
}
