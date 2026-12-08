//! 2D overlays drawn with the toolkit painter: flight readouts, the cockpit, map markers
//! and edge arrows, and the key help line.
//!
//! Coordinates are canvas pixels with the origin top-left. Text uses the toolkit's
//! built-in 5 x 7 pixel font so it stays on the canvas grid.

mod cockpit;
mod markers;
mod scope;

pub use cockpit::horizon_polygon;
pub use scope::{Blip, SCOPE_RANGE};

use game_toolkit::prelude::{Color, Painter};
use glam::Vec2;

use crate::render::camera::View;
use crate::sim::components::{PilotData, PoseData};

/// The locked target as the HUD shows it.
#[derive(Debug, Clone)]
pub struct Lock {
    /// Canvas position: on the target, or pinned to the screen edge in its direction.
    pub at: Vec2,
    /// Whether the target itself is on screen.
    pub on_screen: bool,
    /// Short type label.
    pub label: &'static str,
    /// Range in metres.
    pub range: f32,
}

/// An enemy marked on the top-down map.
#[derive(Debug, Clone, Copy)]
pub struct Mark {
    /// Canvas position.
    pub at: Vec2,
    /// An aircraft rather than a ground or sea unit.
    pub air: bool,
    /// Wanted by the current objective.
    pub objective: bool,
}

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
    /// The locked target, if any.
    pub lock: Option<Lock>,
    /// How far the head-look shifts the painted cockpit, in canvas pixels.
    pub head: Vec2,
    /// Where the airframe's nose points on the canvas: the gun line in the cockpit.
    pub boresight: Option<Vec2>,
    /// Enemies on screen, for the top-down view; empty in the other views.
    pub marks: Vec<Mark>,
    /// The player on the top-down canvas: position and a point along the nose.
    pub me: Option<(Vec2, Vec2)>,
    /// Edge point toward the nearest objective target when it is off the top-down map.
    pub goal: Option<Vec2>,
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
    if view == View::Cockpit {
        cockpit::draw(p, size, info);
    } else {
        if view == View::TopDown {
            markers::top_down(p, size, info);
        }

        readouts(p, size, info);
        weapons(p, Vec2::new(size.x - 74.0, size.y - 42.0), info);
        let center = Vec2::new(size.x - 130.0, size.y - 46.0);
        scope::scope(p, center, 30.0, &info.blips);
    }

    markers::lock(p, size, info);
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

/// Remaining ammunition in rows starting at `at`.
fn weapons(p: &mut Painter<'_>, at: Vec2, info: &FlightInfo) {
    let names = ["GUN", "RKT", "MSL"];
    for (i, (name, ammo)) in names.iter().zip(info.ammo).enumerate() {
        let Some(n) = ammo else { continue };
        let row = f32::from(u8::try_from(i).unwrap_or(0));
        let color = if n == 0 {
            Color::hex(0xff_60_40)
        } else {
            HUD_GREEN
        };
        let text = format!("{name} {n:>4}");
        shadow_text(p, [at.x, at.y + row * 10.0], &text, color);
    }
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
