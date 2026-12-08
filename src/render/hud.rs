//! 2D overlays drawn with the toolkit painter: flight readouts, the cockpit frame and its
//! instrument panel, and the key help line.
//!
//! Coordinates are canvas pixels with the origin top-left. Text uses the toolkit's
//! built-in 5 x 7 pixel font so it stays on the canvas grid.

mod scope;

pub use scope::{Blip, SCOPE_RANGE};

use game_toolkit::prelude::{Color, Painter};
use glam::Vec2;

use crate::render::camera::View;
use crate::sim::components::{PilotData, PoseData};

/// Colour of HUD symbology: a pale phosphor green.
const HUD_GREEN: Color = Color::rgba(0.55, 1.0, 0.6, 0.95);

/// Painter layer of the cockpit frame (above the 3D scene).
const FRAME_LAYER: i16 = 10;

/// Painter layer of gauges drawn on the instrument panel.
const GAUGE_LAYER: i16 = 11;

/// Painter layer of needles and labels on top of gauges.
const NEEDLE_LAYER: i16 = 12;

/// What the flight readouts show.
#[derive(Debug, Clone)]
pub struct FlightInfo {
    /// The player's pose.
    pub pose: PoseData,
    /// Ground speed in metres per second.
    pub speed: f32,
    /// Vertical speed in metres per second.
    pub climb: f32,
    /// Height above the ground or sea in metres.
    pub radar_alt: f32,
    /// Flight state (collective, landed).
    pub pilot: PilotData,
    /// Hull integrity in `[0, 1]`.
    pub health: f32,
    /// Rounds left: gun, rockets, missiles (`None` for an empty station).
    pub ammo: [Option<u32>; 3],
    /// A guided missile is homing on the player; blinks, so it is `false` on off phases.
    pub missile_warning: bool,
    /// The enemy radar network has raised the alarm.
    pub alarm: bool,
    /// Enemies for the radar scope.
    pub blips: Vec<Blip>,
    /// Locked target: screen position (canvas pixels, if in front) and label.
    pub lock: Option<(Option<Vec2>, &'static str, f32)>,
}

/// Compass heading in whole degrees (0 = north, clockwise) for a pose's yaw.
#[must_use]
pub fn heading_degrees(yaw: f32) -> u32 {
    let deg = (-yaw.to_degrees()).rem_euclid(360.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "rem_euclid keeps the value in [0, 360)"
    )]
    let d = deg.round() as u32;
    d % 360
}

/// Formats a float rounded to an integer for the pixel font.
fn int(v: f32) -> i64 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "HUD values are small; saturation is fine"
    )]
    let i = v.round() as i64;
    i
}

/// Draws the flight readouts appropriate to `view` onto a `size` canvas.
pub fn draw(p: &mut Painter<'_>, size: Vec2, view: View, info: &FlightInfo) {
    match view {
        View::Cockpit => cockpit(p, size, info),
        View::Chase | View::TopDown => readouts(p, size, info),
    }

    weapons(p, size, view, info);
    lock_box(p, info);
    let (center, radius) = if view == View::Cockpit {
        let panel_top = size.y * 0.74;
        (
            Vec2::new(size.x * 0.11, panel_top + (size.y - panel_top) * 0.5),
            (size.y - panel_top) * 0.38,
        )
    } else {
        (Vec2::new(size.x - 130.0, size.y - 46.0), 30.0)
    };
    scope::scope(p, center, radius, &info.blips);
    warnings(p, size, info);
}

/// Threat warnings, top centre: a flashing missile alert and the enemy alarm state.
fn warnings(p: &mut Painter<'_>, size: Vec2, info: &FlightInfo) {
    let red = Color::hex(0xff_40_30);
    if info.missile_warning {
        shadow_text(p, [size.x * 0.5 - 28.0, 34.0], "MISSILE", red);
    }

    if info.alarm {
        shadow_text(
            p,
            [size.x * 0.5 - 20.0, 46.0],
            "ALERT",
            Color::hex(0xff_b0_40),
        );
    }
}

/// Remaining ammunition, bottom right (top right of the panel in the cockpit).
fn weapons(p: &mut Painter<'_>, size: Vec2, view: View, info: &FlightInfo) {
    let names = ["GUN", "RKT", "MSL"];
    let y0 = if view == View::Cockpit {
        size.y * 0.74 + 12.0
    } else {
        size.y - 42.0
    };
    let x = if view == View::Cockpit {
        size.x - 90.0
    } else {
        size.x - 74.0
    };
    for (i, (name, ammo)) in names.iter().zip(info.ammo).enumerate() {
        let Some(n) = ammo else { continue };
        let row = f32::from(u8::try_from(i).unwrap_or(0));
        let color = if n == 0 {
            Color::hex(0xff_60_40)
        } else {
            HUD_GREEN
        };
        shadow_text(p, [x, y0 + row * 10.0], &format!("{name} {n:>4}"), color);
    }
}

/// Target designation box around the locked target with its type and range.
fn lock_box(p: &mut Painter<'_>, info: &FlightInfo) {
    let Some((Some(at), label, range)) = info.lock else {
        return;
    };
    let s = 7.0;
    let blend = game_toolkit::prelude::BlendMode::Alpha;
    let red = Color::hex(0xff_50_40);
    for (a, b) in [
        ([at.x - s, at.y - s], [at.x + s, at.y - s]),
        ([at.x + s, at.y - s], [at.x + s, at.y + s]),
        ([at.x + s, at.y + s], [at.x - s, at.y + s]),
        ([at.x - s, at.y + s], [at.x - s, at.y - s]),
    ] {
        p.line_ex(a, b, 1.0, red, NEEDLE_LAYER, blend);
    }

    let text = format!("{label} {:.1}KM", range / 1000.0);
    shadow_text(p, [at.x - s, at.y + s + 3.0], &text, red);
}

/// Compact text readouts in the lower-left corner for the external views.
fn readouts(p: &mut Painter<'_>, size: Vec2, info: &FlightInfo) {
    let y = size.y - 52.0;
    let lines = [
        format!("SPD {:>4} KT", int(info.speed * 1.944)),
        format!("ALT {:>4} M", int(info.radar_alt)),
        format!("HDG {:>3}", heading_degrees(info.pose.yaw)),
        format!("HULL {:>3}%", int(info.health * 100.0)),
    ];
    for (i, line) in lines.iter().enumerate() {
        let row = f32::from(u8::try_from(i).unwrap_or(0));
        p.pixel_text_ex(
            [9.0, y + row * 10.0 + 1.0],
            line,
            1,
            Color::BLACK.with_alpha(0.6),
            NEEDLE_LAYER,
        );
        p.pixel_text_ex([8.0, y + row * 10.0], line, 1, HUD_GREEN, NEEDLE_LAYER);
    }
}

/// The cockpit: canopy struts, the glare shield and an instrument panel with an attitude
/// indicator, airspeed, altimeter, vertical speed, compass and a damage lamp.
fn cockpit(p: &mut Painter<'_>, size: Vec2, info: &FlightInfo) {
    frame(p, size);
    let panel_top = size.y * 0.74;
    let cy = panel_top + (size.y - panel_top) * 0.5;
    let r = (size.y - panel_top) * 0.36;
    let cx = size.x * 0.5;
    attitude(p, Vec2::new(cx, cy), r, &info.pose);
    let speed = info.speed * 1.944;
    dial(
        p,
        Vec2::new(cx - r * 2.4, cy),
        r * 0.85,
        speed / 200.0,
        "KT",
        int(speed),
    );
    dial(
        p,
        Vec2::new(cx + r * 2.4, cy),
        r * 0.85,
        info.radar_alt / 1000.0,
        "ALT",
        int(info.radar_alt),
    );
    let vs = (info.climb / 20.0).clamp(-1.0, 1.0) * 0.4 + 0.5;
    dial(
        p,
        Vec2::new(cx - r * 4.4, cy),
        r * 0.7,
        vs,
        "VS",
        int(info.climb),
    );
    let hdg = heading_degrees(info.pose.yaw);
    let hdg_f = f32::from(u16::try_from(hdg).unwrap_or(0));
    dial(
        p,
        Vec2::new(cx + r * 4.4, cy),
        r * 0.7,
        hdg_f / 360.0,
        "HDG",
        i64::from(hdg),
    );
    lamp(p, Vec2::new(size.x - 26.0, panel_top + 14.0), info.health);
    hud_symbols(p, size, info);
}

/// Canopy frame and the dark instrument panel.
fn frame(p: &mut Painter<'_>, size: Vec2) {
    let (w, h) = (size.x, size.y);
    let metal = Color::hex(0x1c_24_30);
    let edge = Color::hex(0x2e_3a_4a);
    let panel_top = h * 0.74;
    // Instrument panel with a lighter glare-shield lip.
    p.quad(
        [
            [0.0, panel_top + 6.0],
            [w, panel_top + 6.0],
            [w, h],
            [0.0, h],
        ],
        metal,
        FRAME_LAYER,
    );
    p.quad(
        [
            [w * 0.08, panel_top - 8.0],
            [w * 0.92, panel_top - 8.0],
            [w, panel_top + 8.0],
            [0.0, panel_top + 8.0],
        ],
        edge,
        FRAME_LAYER,
    );
    // Canopy bows: top bar and two slanted side struts.
    p.quad(
        [[0.0, 0.0], [w, 0.0], [w, 10.0], [0.0, 16.0]],
        metal,
        FRAME_LAYER,
    );
    p.quad(
        [[0.0, 0.0], [22.0, 0.0], [44.0, panel_top], [0.0, panel_top]],
        metal,
        FRAME_LAYER,
    );
    p.quad(
        [
            [w - 22.0, 0.0],
            [w, 0.0],
            [w, panel_top],
            [w - 44.0, panel_top],
        ],
        metal,
        FRAME_LAYER,
    );
    p.line_ex(
        [w * 0.5, 0.0],
        [w * 0.5, 14.0],
        3.0,
        edge,
        FRAME_LAYER,
        game_toolkit::prelude::BlendMode::Alpha,
    );
}

/// Twelve tick marks around a gauge face.
fn dial_ticks(p: &mut Painter<'_>, c: Vec2, r: f32) {
    for i in 0..12_u8 {
        let angle = std::f32::consts::TAU * f32::from(i) / 12.0;
        let dir = Vec2::new(angle.sin(), -angle.cos());
        let (inner, outer) = (c + dir * r * 0.8, c + dir * r * 0.95);
        p.line_ex(
            [inner.x, inner.y],
            [outer.x, outer.y],
            1.0,
            Color::hex(0xc8_d0_d8),
            NEEDLE_LAYER,
            game_toolkit::prelude::BlendMode::Alpha,
        );
    }
}

/// A round gauge with a needle at `fraction` of a full turn and a numeric readout.
fn dial(p: &mut Painter<'_>, c: Vec2, r: f32, fraction: f32, label: &str, value: i64) {
    p.circle_ex(
        [c.x, c.y],
        r + 2.0,
        0.0,
        Color::hex(0x3a_46_56),
        GAUGE_LAYER,
    );
    p.circle_ex([c.x, c.y], r, 0.0, Color::hex(0x0c_1016), GAUGE_LAYER);
    dial_ticks(p, c, r);

    let a = std::f32::consts::TAU * fraction.clamp(0.0, 1.0);
    let tip = c + Vec2::new(a.sin(), -a.cos()) * r * 0.75;
    p.line_ex(
        [c.x, c.y],
        [tip.x, tip.y],
        2.0,
        Color::hex(0xff_a0_40),
        NEEDLE_LAYER,
        game_toolkit::prelude::BlendMode::Alpha,
    );
    p.pixel_text_ex(
        [c.x - 8.0, c.y - r * 0.5],
        label,
        1,
        Color::hex(0x8a_96_a8),
        NEEDLE_LAYER,
    );
    p.pixel_text_ex(
        [c.x - 8.0, c.y + r * 0.3],
        &value.to_string(),
        1,
        Color::hex(0xe8_ec_f0),
        NEEDLE_LAYER,
    );
}

/// Attitude indicator: sky and ground split by a horizon that rolls and pitches with the
/// aircraft, with a fixed aircraft symbol on top.
fn attitude(p: &mut Painter<'_>, c: Vec2, r: f32, pose: &PoseData) {
    p.circle_ex(
        [c.x, c.y],
        r + 3.0,
        0.0,
        Color::hex(0x3a_46_56),
        GAUGE_LAYER,
    );
    p.circle_ex([c.x, c.y], r, 0.0, Color::hex(0x4a_90_d0), GAUGE_LAYER);
    let ground = horizon_polygon(c, r, pose.pitch, pose.roll);
    p.polygon(&ground, Color::hex(0x8a_5a_30), GAUGE_LAYER);
    let wing = Color::hex(0xff_c0_40);
    p.line_ex(
        [c.x - r * 0.6, c.y],
        [c.x - r * 0.2, c.y],
        2.0,
        wing,
        NEEDLE_LAYER,
        game_toolkit::prelude::BlendMode::Alpha,
    );
    p.line_ex(
        [c.x + r * 0.2, c.y],
        [c.x + r * 0.6, c.y],
        2.0,
        wing,
        NEEDLE_LAYER,
        game_toolkit::prelude::BlendMode::Alpha,
    );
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

/// Damage lamp: green when healthy, amber when damaged, red when critical.
fn lamp(p: &mut Painter<'_>, c: Vec2, health: f32) {
    let color = if health > 0.6 {
        Color::hex(0x40_e0_70)
    } else if health > 0.3 {
        Color::hex(0xff_b0_30)
    } else {
        Color::hex(0xff_30_20)
    };
    p.circle_ex([c.x, c.y], 6.0, 0.0, Color::hex(0x0c_1016), GAUGE_LAYER);
    p.circle_ex([c.x, c.y], 4.0, 0.0, color, NEEDLE_LAYER);
}

/// Head-up symbology on the windscreen: boresight cross and a pitch ladder line.
fn hud_symbols(p: &mut Painter<'_>, size: Vec2, info: &FlightInfo) {
    let c = Vec2::new(size.x * 0.5, size.y * 0.36);
    let s = 6.0;
    let blend = game_toolkit::prelude::BlendMode::Alpha;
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
    let hdg = format!("{:03}", heading_degrees(info.pose.yaw));
    p.pixel_text_ex([c.x - 8.0, 22.0], &hdg, 1, HUD_GREEN, NEEDLE_LAYER);
}

/// Draws a line of text with a one-pixel drop shadow.
pub fn shadow_text(p: &mut Painter<'_>, pos: [f32; 2], s: &str, color: Color) {
    p.pixel_text_ex(
        [pos[0] + 1.0, pos[1] + 1.0],
        s,
        1,
        Color::BLACK.with_alpha(0.7),
        NEEDLE_LAYER,
    );
    p.pixel_text_ex(pos, s, 1, color, NEEDLE_LAYER);
}

/// Draws the key help strip along the bottom edge.
pub fn help_line(p: &mut Painter<'_>, size: Vec2, text: &str) {
    let y = size.y - 11.0;
    p.rect_ex(
        [0.0, y - 2.0],
        [size.x, 12.0],
        Color::hex(0x10_10_18).with_alpha(0.75),
        NEEDLE_LAYER,
        game_toolkit::prelude::BlendMode::Alpha,
    );
    p.pixel_text_ex([6.0, y], text, 1, Color::hex(0xd0_d4_dc), NEEDLE_LAYER);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_is_compass_style() {
        assert_eq!(heading_degrees(0.0), 0);
        // Positive yaw turns left, so a quarter turn left is west.
        assert_eq!(heading_degrees(std::f32::consts::FRAC_PI_2), 270);
        assert_eq!(heading_degrees(-std::f32::consts::FRAC_PI_2), 90);
    }

    #[test]
    fn level_horizon_covers_the_lower_half() {
        let poly = horizon_polygon(Vec2::ZERO, 10.0, 0.0, 0.0);
        assert!(poly.iter().all(|p| p[1] >= -1e-4));
    }
}
