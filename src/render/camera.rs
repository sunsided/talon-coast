//! The three camera views, their smoothing, and the pilot's head-look.
//!
//! Moving the mouse turns the pilot's head (cockpit) or swings the chase camera around
//! the helicopter, inside limits that keep the aircraft and the way ahead in reach. The
//! look holds while the mouse moves and eases back to straight ahead once it rests.

use glam::camera::rh::proj::directx as proj;
use glam::camera::rh::view::look_at_mat4;
use glam::{Mat4, Quat, Vec2, Vec3};

use crate::sim::components::PoseData;

/// Which way the player looks at the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    /// From the pilot's seat, with the cockpit frame and instruments.
    Cockpit,
    /// From behind and above the helicopter, following it.
    #[default]
    Chase,
    /// A steep orthographic arcade view from high above.
    TopDown,
}

impl View {
    /// The next view in the cycle cockpit, chase, top-down.
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Cockpit => Self::Chase,
            Self::Chase => Self::TopDown,
            Self::TopDown => Self::Cockpit,
        }
    }

    /// Parses a command-line name: `cockpit`, `chase` or `top`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "cockpit" | "fp" | "first" => Some(Self::Cockpit),
            "chase" | "third" => Some(Self::Chase),
            "top" | "topdown" | "arcade" => Some(Self::TopDown),
            _ => None,
        }
    }

    /// Display name for the HUD.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Cockpit => "COCKPIT",
            Self::Chase => "CHASE",
            Self::TopDown => "ARCADE",
        }
    }
}

/// A resolved camera for one frame.
#[derive(Debug, Clone, Copy)]
pub struct CameraFrame {
    /// World to clip transform.
    pub view_proj: Mat4,
    /// Eye position in world space.
    pub eye: Vec3,
    /// Distance from the eye at which fog starts: the stand-off of the orthographic
    /// camera, zero for perspective views.
    pub fog_start: f32,
}

/// Smoothed camera state that follows the player.
#[derive(Debug, Clone, Copy, Default)]
pub struct Camera {
    /// Current view.
    pub view: View,
    /// Smoothed chase-camera eye position.
    chase_eye: Option<Vec3>,
    /// Smoothed look-at point.
    focus: Option<Vec3>,
    /// Top-down zoom: visible height in metres.
    pub zoom: f32,
    /// Head-look: yaw (positive turns left) and pitch (positive looks up) in radians.
    pub look: Vec2,
    /// Seconds the head-look holds before easing back; infinite for a fixed look.
    look_hold: f32,
    /// Whether the mouse has moved yet; the first move only finds the cursor.
    mouse_seen: bool,
}

/// Default top-down zoom: the visible height in metres.
pub const TOP_ZOOM: f32 = 420.0;

/// Head-look radians per canvas pixel of mouse travel, times the canvas width: a quarter
/// of the canvas turns the head one radian.
const LOOK_RATE: f32 = 4.0;

/// Seconds the head-look holds after the mouse stops before it eases back.
const LOOK_HOLD: f32 = 1.2;

/// Rate at which the head-look eases back to straight ahead, per second.
const LOOK_RETURN: f32 = 3.0;

/// Vertical field of view of the cockpit camera in degrees.
const COCKPIT_FOV: f32 = 70.0;

/// Distance of the orthographic top-down camera from its focus, in metres.
const STANDOFF: f32 = 2000.0;

/// Near clip plane distance in metres.
const NEAR: f32 = 0.5;

/// Far clip plane distance in metres.
const FAR: f32 = 12_000.0;

impl Camera {
    /// A camera starting in `view`.
    #[must_use]
    pub fn new(view: View) -> Self {
        Self {
            view,
            chase_eye: None,
            focus: None,
            zoom: TOP_ZOOM,
            look: Vec2::ZERO,
            look_hold: 0.0,
            mouse_seen: false,
        }
    }

    /// Turns the head by a mouse move of `delta` canvas pixels on a canvas `width` pixels
    /// wide, then lets the look ease back once it has rested for a moment. `dt` is the
    /// frame time in seconds. Moving the mouse up looks up in both views: the cockpit
    /// tilts the head up, the chase camera swings down below the gunship. The top-down
    /// view has no head-look.
    pub fn look_around(&mut self, delta: Vec2, width: f32, dt: f32) {
        if self.view == View::TopDown {
            self.look = Vec2::ZERO;
            return;
        }

        // The first move is the cursor entering the window, measured from wherever the
        // toolkit last saw it; it is not a head turn.
        let entering = !self.mouse_seen && delta != Vec2::ZERO;
        self.mouse_seen |= entering;
        if delta == Vec2::ZERO || entering {
            self.look_hold -= dt;
        } else {
            self.look_hold = LOOK_HOLD;
            // Chase pitch raises the camera, which looks down, so it takes the mouse inverted.
            let up = if self.view == View::Chase {
                delta.y
            } else {
                -delta.y
            };
            let turn = Vec2::new(-delta.x, up) * LOOK_RATE / width.max(1.0);
            let (min, max) = look_limits(self.view);
            self.look = (self.look + turn).clamp(min, max);
        }

        if self.look_hold <= 0.0 {
            self.look *= (-dt * LOOK_RETURN).exp();
        }
    }

    /// Fixes the head-look at `look` (yaw, pitch in radians) for unattended screenshots.
    pub fn hold_look(&mut self, look: Vec2) {
        let (min, max) = look_limits(self.view);
        self.look = look.clamp(min, max);
        self.look_hold = f32::INFINITY;
    }

    /// Looks straight ahead again, e.g. after a view switch.
    pub fn reset_look(&mut self) {
        self.look = Vec2::ZERO;
        self.look_hold = 0.0;
    }

    /// How far the painted cockpit (frame, panel, HUD glass) shifts on a canvas of `size`
    /// pixels with the current head-look: it moves against the turn of the head.
    #[must_use]
    pub fn head_offset(&self, size: Vec2) -> Vec2 {
        if self.view != View::Cockpit {
            return Vec2::ZERO;
        }

        let focal = size.y * 0.5 / (COCKPIT_FOV.to_radians() * 0.5).tan();
        self.look * focal
    }

    /// Follows `pose` for a frame of `dt` seconds and returns the matrices for a target of
    /// `aspect` (width / height).
    pub fn update(&mut self, pose: &PoseData, dt: f32, aspect: f32) -> CameraFrame {
        match self.view {
            View::Cockpit => cockpit(pose, self.look, aspect),
            View::Chase => self.chase(pose, dt, aspect),
            View::TopDown => self.top_down(pose, dt, aspect),
        }
    }

    /// Behind and above, lagging a little so speed and turns read on screen.
    fn chase(&mut self, pose: &PoseData, dt: f32, aspect: f32) -> CameraFrame {
        let heading = pose.heading();
        let want = pose.pos - heading * 26.0 + Vec3::Y * 8.0;
        let k = 1.0 - (-dt * 4.0).exp();
        let eye = self.chase_eye.map_or(want, |e| e.lerp(want, k));
        self.chase_eye = Some(eye);
        // The orbit comes after the smoothing so the lag does not fight the mouse, and the
        // focus slides onto the aircraft so it stays in frame however far the camera swings.
        let eye = pose.pos + orbit(eye - pose.pos, self.look);
        let ahead = pose.pos + heading * 12.0 + Vec3::Y * 2.0;
        let focus = ahead.lerp(pose.pos, self.look.length().min(1.0));
        let view = look_at_mat4(eye, focus, Vec3::Y);
        let proj = proj::perspective(62f32.to_radians(), aspect, NEAR, FAR);
        CameraFrame {
            view_proj: proj * view,
            eye,
            fog_start: 0.0,
        }
    }

    /// Steep fixed-orientation orthographic view centred slightly ahead of the aircraft.
    fn top_down(&mut self, pose: &PoseData, dt: f32, aspect: f32) -> CameraFrame {
        // Lead ahead of the nose so more of the way ahead is on screen than behind.
        let nose = Vec3::new(pose.heading().x, 0.0, pose.heading().z).normalize_or_zero();
        let lead = pose.pos + nose * self.zoom * 0.18;
        let k = 1.0 - (-dt * 3.0).exp();
        let focus = self.focus.map_or(lead, |f| f.lerp(lead, k));
        self.focus = Some(focus);
        // From the south-south-east, 55 degrees down, so buildings show their sides.
        let back = Vec3::new(0.35, 1.4, 1.0).normalize();
        let eye = focus + back * STANDOFF;
        let view = look_at_mat4(eye, focus, Vec3::Y);
        let h = self.zoom * 0.5;
        let w = h * aspect;
        let proj = proj::orthographic(-w, w, -h, h, 10.0, 6000.0);
        CameraFrame {
            view_proj: proj * view,
            eye,
            // Fog only past the map, so the ground under the gunship stays crisp.
            fog_start: STANDOFF + 200.0,
        }
    }

    /// Forgets smoothing state, e.g. after a respawn or a view switch.
    pub fn snap(&mut self) {
        self.chase_eye = None;
        self.focus = None;
    }
}

/// Head-look limits (min, max) of yaw and pitch for `view`, in radians. The chase camera
/// swings mostly upward: it cannot see the terrain and the gunship flies low.
fn look_limits(view: View) -> (Vec2, Vec2) {
    match view {
        View::Cockpit => (Vec2::new(-2.0, -0.7), Vec2::new(2.0, 0.6)),
        View::Chase => (Vec2::new(-2.6, -0.1), Vec2::new(2.6, 0.9)),
        View::TopDown => (Vec2::ZERO, Vec2::ZERO),
    }
}

/// Swings the chase camera's `arm` (eye minus aircraft) by `look`: yaw around the
/// vertical, pitch raising the eye, keeping its length.
fn orbit(arm: Vec3, look: Vec2) -> Vec3 {
    if look == Vec2::ZERO {
        return arm;
    }

    let length = arm.length();
    let elevation = (arm.y / length.max(1e-3)).asin() + look.y;
    let elevation = elevation.clamp(-0.1, 1.4);
    let azimuth = arm.x.atan2(arm.z) + look.x;
    Vec3::new(
        elevation.cos() * azimuth.sin(),
        elevation.sin(),
        elevation.cos() * azimuth.cos(),
    ) * length
}

/// Where world point `p` appears on a `size` canvas, and whether it is on screen. A point
/// off screen or behind the camera is pulled onto a frame `margin` pixels (x, y) inside the edge,
/// in its direction from the centre, so an arrow there points the way to look.
#[must_use]
pub fn locate(view_proj: Mat4, p: Vec3, size: glam::Vec2, margin: Vec2) -> (glam::Vec2, bool) {
    let clip = view_proj * p.extend(1.0);
    let ndc = clip.truncate().truncate() / clip.w.abs().max(1e-4);
    let on_screen = clip.w > 0.0 && ndc.x.abs() <= 1.0 && ndc.y.abs() <= 1.0;
    let half = size * 0.5;
    let inset = (half - margin).max(glam::Vec2::ONE) / half;
    let ndc = if on_screen {
        ndc
    } else {
        // Straight behind has no direction on screen; point down, behind the pilot.
        let dir = if ndc.length_squared() < 1e-8 {
            glam::Vec2::NEG_Y
        } else {
            ndc
        };
        let fit = (inset / dir.abs().max(glam::Vec2::splat(1e-6))).min_element();
        dir * fit
    };
    let at = glam::Vec2::new(ndc.x + 1.0, 1.0 - ndc.y) * half;
    (at, on_screen)
}

/// Projects world point `p` to canvas pixels of a `size` target; `None` when behind the
/// camera or off screen.
#[must_use]
pub fn project(view_proj: Mat4, p: Vec3, size: glam::Vec2) -> Option<glam::Vec2> {
    let clip = view_proj * p.extend(1.0);
    if clip.w <= 0.0 {
        return None;
    }

    let ndc = clip.truncate() / clip.w;
    if ndc.x.abs() > 1.0 || ndc.y.abs() > 1.0 {
        return None;
    }

    Some(glam::Vec2::new(
        ndc.x.mul_add(0.5, 0.5) * size.x,
        (-ndc.y).mul_add(0.5, 0.5) * size.y,
    ))
}

/// Seat position relative to the helicopter origin (front seat, pilot's eye height).
pub const SEAT: Vec3 = Vec3::new(0.0, 1.05, -2.6);

/// The pilot's eye: rigidly attached to the airframe, so pitch and bank tilt the horizon,
/// with the head turned by `look` (yaw, pitch) relative to the seat.
fn cockpit(pose: &PoseData, look: Vec2, aspect: f32) -> CameraFrame {
    let rot = pose.rotation();
    let eye = pose.pos + rot * SEAT;
    let head = rot * Quat::from_rotation_y(look.x) * Quat::from_rotation_x(look.y);
    // Look a little down so the ground ahead sits above the instrument panel.
    let gaze = head * Vec3::new(0.0, -0.12, -1.0).normalize();
    let view = look_at_mat4(eye, eye + gaze, head * Vec3::Y);
    let proj = proj::perspective(COCKPIT_FOV.to_radians(), aspect, NEAR, FAR);
    CameraFrame {
        view_proj: proj * view,
        eye,
        fog_start: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_cycle_through_all_three() {
        let v = View::Cockpit;
        assert_eq!(v.next().next().next(), v);
        assert_eq!(View::parse("top"), Some(View::TopDown));
    }

    #[test]
    fn chase_camera_projects_the_aircraft_near_screen_centre() {
        let mut cam = Camera::new(View::Chase);
        let pose = PoseData::at(Vec3::new(100.0, 50.0, -30.0), 0.7);
        let f = cam.update(&pose, 0.016, 16.0 / 9.0);
        let clip = f.view_proj * pose.pos.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        assert!(ndc.x.abs() < 0.3 && ndc.y.abs() < 0.5, "{ndc}");
        assert!((0.0..1.0).contains(&ndc.z));
    }

    #[test]
    fn the_first_mouse_move_only_finds_the_cursor() {
        let mut cam = Camera::new(View::Chase);
        cam.look_around(Vec2::new(300.0, 900.0), 640.0, 0.016);
        assert_eq!(cam.look, Vec2::ZERO);
        cam.look_around(Vec2::new(0.0, 900.0), 640.0, 0.016);
        assert!(cam.look.y > 0.0, "later moves turn, however fast");
    }

    #[test]
    fn moving_the_mouse_up_swings_the_chase_camera_down() {
        let mut cam = Camera::new(View::Chase);
        cam.look_around(Vec2::ONE, 640.0, 0.0);
        cam.look_around(Vec2::new(0.0, 40.0), 640.0, 0.016);
        assert!(cam.look.y > 0.0, "mouse down lifts the camera to look down");
        cam.reset_look();
        cam.look_around(Vec2::new(0.0, -40.0), 640.0, 0.016);
        assert!(cam.look.y < 0.0, "mouse up lowers the camera to look up");
    }

    #[test]
    fn head_look_turns_holds_and_returns() {
        let mut cam = Camera::new(View::Cockpit);
        let pose = PoseData::at(Vec3::new(0.0, 50.0, 0.0), 0.0);
        let ahead = cam.update(&pose, 0.016, 1.6);
        cam.look_around(Vec2::ONE, 640.0, 0.0);
        cam.look_around(Vec2::new(-160.0, 0.0), 640.0, 0.016);
        assert!(
            cam.look.x > 0.9,
            "a quarter canvas left turns the head left"
        );
        let side = cam.update(&pose, 0.016, 1.6);
        assert_ne!(side.view_proj, ahead.view_proj);
        cam.look_around(Vec2::new(0.0, -40.0), 640.0, 0.016);
        assert!(cam.look.y > 0.0, "moving the mouse up tilts the head up");
        cam.look_around(Vec2::new(-10_000.0, 0.0), 640.0, 0.016);
        assert!(cam.look.x <= 2.0, "the turn is limited");
        cam.look_around(Vec2::ZERO, 640.0, 0.5);
        assert!(
            cam.look.x > 1.9,
            "the look holds while the mouse rests briefly"
        );
        for _ in 0..200 {
            cam.look_around(Vec2::ZERO, 640.0, 0.016);
        }
        assert!(cam.look.length() < 0.01, "then eases back");
        cam.reset_look();
        assert_eq!(cam.update(&pose, 0.016, 1.6).view_proj, ahead.view_proj);
    }

    #[test]
    fn locate_pins_points_behind_to_the_edge() {
        let mut cam = Camera::new(View::Cockpit);
        let pose = PoseData::at(Vec3::new(0.0, 50.0, 0.0), 0.0);
        let f = cam.update(&pose, 0.016, 16.0 / 9.0);
        let size = Vec2::new(640.0, 360.0);
        let (front, on) = locate(
            f.view_proj,
            Vec3::new(0.0, 45.0, -500.0),
            size,
            Vec2::splat(10.0),
        );
        assert!(on && (front.x - 320.0).abs() < 1.0);
        let (behind, on) = locate(
            f.view_proj,
            Vec3::new(-300.0, 50.0, 500.0),
            size,
            Vec2::splat(10.0),
        );
        assert!(!on);
        assert!(
            (behind.x - 10.0).abs() < 1.0 || (behind.y - 350.0).abs() < 1.0,
            "{behind}"
        );
    }
}
