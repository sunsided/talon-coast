//! The three camera views and their smoothing.

use glam::camera::rh::proj::directx as proj;
use glam::camera::rh::view::look_at_mat4;
use glam::{Mat4, Vec3};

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
}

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
            zoom: 190.0,
        }
    }

    /// Follows `pose` for a frame of `dt` seconds and returns the matrices for a target of
    /// `aspect` (width / height).
    pub fn update(&mut self, pose: &PoseData, dt: f32, aspect: f32) -> CameraFrame {
        match self.view {
            View::Cockpit => cockpit(pose, aspect),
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
        let focus = pose.pos + heading * 12.0 + Vec3::Y * 2.0;
        self.chase_eye = Some(eye);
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
        let lead = pose.pos + Vec3::new(pose.heading().x, 0.0, pose.heading().z) * 30.0;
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
            fog_start: STANDOFF - 300.0,
        }
    }

    /// Forgets smoothing state, e.g. after a respawn or a view switch.
    pub fn snap(&mut self) {
        self.chase_eye = None;
        self.focus = None;
    }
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

/// The pilot's eye: rigidly attached to the airframe, so pitch and bank tilt the horizon.
fn cockpit(pose: &PoseData, aspect: f32) -> CameraFrame {
    let rot = pose.rotation();
    let eye = pose.pos + rot * SEAT;
    let forward = rot * Vec3::NEG_Z;
    // Look a little down so the ground ahead sits above the instrument panel.
    let look = (forward - pose.up() * 0.12).normalize();
    let view = look_at_mat4(eye, eye + look, pose.up());
    let proj = proj::perspective(70f32.to_radians(), aspect, NEAR, FAR);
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
}
