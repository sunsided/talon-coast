//! Full-screen overlays drawn over the 3D scene: title, briefing and debrief, plus the
//! objective list shown in flight.

use game_toolkit::prelude::{BlendMode, Color, Painter};
use glam::Vec2;

use crate::sim::mission::{MISSIONS, Mission, Outcome, Sortie};

/// Layer of overlay panels, above the HUD.
const PANEL_LAYER: i16 = 20;

/// Layer of overlay text.
const TEXT_LAYER: i16 = 21;

/// Warm title colour.
const GOLD: Color = Color::rgba(1.0, 0.85, 0.55, 1.0);

/// Body text colour.
const PAPER: Color = Color::rgba(0.86, 0.88, 0.92, 1.0);

/// Dimmed text colour.
const DIM: Color = Color::rgba(0.55, 0.6, 0.68, 1.0);

/// Pixel width of `s` in the built-in font at `scale`.
fn text_width(s: &str, scale: u32) -> f32 {
    let chars = u16::try_from(s.chars().count()).unwrap_or(u16::MAX);
    f32::from(chars) * 6.0 * f32::from(u16::try_from(scale).unwrap_or(1))
}

/// Text centred horizontally on `x`, with a drop shadow.
fn centred(p: &mut Painter<'_>, x: f32, y: f32, s: &str, scale: u32, color: Color) {
    let left = x - text_width(s, scale) * 0.5;
    let shadow = Color::BLACK.with_alpha(0.7);
    let offset = f32::from(u16::try_from(scale).unwrap_or(1));
    p.pixel_text_ex([left + offset, y + offset], s, scale, shadow, TEXT_LAYER);
    p.pixel_text_ex([left, y], s, scale, color, TEXT_LAYER);
}

/// A translucent dark panel.
fn panel(p: &mut Painter<'_>, pos: Vec2, size: Vec2) {
    let fill = Color::hex(0x0c_0e_18).with_alpha(0.78);
    p.rect_ex(
        [pos.x, pos.y],
        [size.x, size.y],
        fill,
        PANEL_LAYER,
        BlendMode::Alpha,
    );
    let edge = Color::hex(0xff_c8_80).with_alpha(0.5);
    p.rect_outline_ex(
        [pos.x, pos.y],
        [size.x, size.y],
        1.0,
        edge,
        PANEL_LAYER,
        BlendMode::Alpha,
    );
}

/// The title screen: game name and the mission list with `selected` highlighted.
pub fn title(p: &mut Painter<'_>, size: Vec2, selected: usize, autoplay: bool) {
    let cx = size.x * 0.5;
    centred(p, cx, size.y * 0.16, "TALON COAST", 4, GOLD);
    centred(
        p,
        cx,
        size.y * 0.16 + 38.0,
        "ATTACK HELICOPTER OPERATIONS",
        1,
        DIM,
    );
    let top = size.y * 0.42;
    panel(
        p,
        Vec2::new(cx - 120.0, top - 10.0),
        Vec2::new(
            240.0,
            14.0 + 14.0 * f32::from(u8::try_from(MISSIONS.len()).unwrap_or(0)),
        ),
    );
    for (i, m) in MISSIONS.iter().enumerate() {
        let row = f32::from(u8::try_from(i).unwrap_or(0));
        let (marker, color) = if i == selected {
            ("> ", GOLD)
        } else {
            ("  ", PAPER)
        };
        let line = format!("{marker}{}  {}", i + 1, m.name);
        p.pixel_text_ex([cx - 100.0, top + row * 14.0], &line, 1, color, TEXT_LAYER);
    }

    let hint = if autoplay {
        "AUTOPLAY: MISSIONS START ON THEIR OWN"
    } else {
        "UP/DOWN SELECT   ENTER FLY   ESC QUIT"
    };
    centred(p, cx, size.y * 0.86, hint, 1, DIM);
}

/// The briefing for `mission`, numbered `index`.
pub fn briefing(p: &mut Painter<'_>, size: Vec2, index: usize, mission: &Mission) {
    let cx = size.x * 0.5;
    let lines = u8::try_from(mission.briefing.len() + mission.objectives.len()).unwrap_or(0);
    let height = 64.0 + 11.0 * f32::from(lines);
    let top = (size.y - height) * 0.5;
    panel(p, Vec2::new(cx - 160.0, top), Vec2::new(320.0, height));
    centred(p, cx, top + 10.0, &format!("MISSION {}", index + 1), 1, DIM);
    centred(p, cx, top + 22.0, mission.name, 2, GOLD);
    let mut y = top + 44.0;
    for line in mission.briefing {
        p.pixel_text_ex([cx - 150.0, y], line, 1, PAPER, TEXT_LAYER);
        y += 11.0;
    }

    y += 6.0;
    for o in mission.objectives {
        p.pixel_text_ex(
            [cx - 150.0, y],
            &format!("- {}", o.label()),
            1,
            GOLD,
            TEXT_LAYER,
        );
        y += 11.0;
    }
    centred(p, cx, top + height + 8.0, "ENTER TO LAUNCH", 1, DIM);
}

/// The debrief after a sortie.
pub fn debrief(p: &mut Painter<'_>, size: Vec2, sortie: &Sortie) {
    let cx = size.x * 0.5;
    let top = size.y * 0.3;
    panel(p, Vec2::new(cx - 130.0, top), Vec2::new(260.0, 110.0));
    let (verdict, color) = match sortie.outcome {
        Outcome::Won => ("MISSION ACCOMPLISHED", GOLD),
        Outcome::Lost | Outcome::Running => ("MISSION FAILED", Color::hex(0xff_60_50)),
    };
    centred(p, cx, top + 12.0, sortie.mission().name, 1, DIM);
    centred(p, cx, top + 26.0, verdict, 2, color);
    let elapsed = sortie.elapsed.max(0.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "sortie lengths are a few thousand seconds at most"
    )]
    let seconds = elapsed as u32;
    let stats = [
        format!("ENEMIES DESTROYED  {:>4}", sortie.kills),
        format!("FLIGHT TIME      {:>3}:{:02}", seconds / 60, seconds % 60),
        format!("GUNSHIPS LEFT      {:>4}", sortie.gunships),
    ];
    for (i, line) in stats.iter().enumerate() {
        let row = f32::from(u8::try_from(i).unwrap_or(0));
        p.pixel_text_ex(
            [cx - 80.0, top + 54.0 + row * 12.0],
            line,
            1,
            PAPER,
            TEXT_LAYER,
        );
    }
    centred(p, cx, top + 120.0, "ENTER TO CONTINUE", 1, DIM);
}

/// The objective list, top right, with completed steps ticked.
pub fn objectives(p: &mut Painter<'_>, size: Vec2, sortie: &Sortie, top: f32) {
    let m = sortie.mission();
    let right = size.x - 8.0;
    let header = format!("{}  {} SHIPS", m.name, sortie.gunships);
    p.pixel_text_ex(
        [right - text_width(&header, 1), top],
        &header,
        1,
        GOLD,
        TEXT_LAYER,
    );
    for (i, o) in m.objectives.iter().enumerate() {
        let (mark, color) = match i.cmp(&sortie.step) {
            std::cmp::Ordering::Less => ("+ ", DIM),
            std::cmp::Ordering::Equal => ("> ", PAPER),
            std::cmp::Ordering::Greater => ("  ", DIM),
        };
        let line = format!("{mark}{}", o.label());
        let row = f32::from(u8::try_from(i + 1).unwrap_or(0));
        let pos = [right - text_width(&line, 1), top + row * 10.0];
        p.pixel_text_ex(pos, &line, 1, color, TEXT_LAYER);
    }
}
