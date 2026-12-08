//! The player's side of flight: manual input, and the readouts the HUD shows.

use game_toolkit::prelude::{Axis, Button, Context, Key, MouseButton};
use glam::{Vec2, Vec3};

use super::TalonCoast;
use crate::render::camera::{self, CameraFrame, View};
use crate::render::hud::{self, FlightInfo};
use crate::sim::components::{PoseData, TeamData, UnitKind};
use crate::sim::controls::Controls;
use crate::sim::ecs::EntityAccess;
use crate::sim::mission::Objective;

/// Keyboard, mouse and gamepad combined into flight controls.
pub(super) fn manual_controls(ctx: &Context) -> Controls {
    let input = &ctx.input;
    let axis = |neg: Key, pos: Key| {
        f32::from(i8::from(input.key_held(pos)) - i8::from(input.key_held(neg)))
    };
    let mut c = Controls {
        collective: axis(Key::KeyF, Key::KeyR) + axis(Key::ArrowDown, Key::ArrowUp),
        pitch: axis(Key::KeyS, Key::KeyW),
        roll: axis(Key::KeyA, Key::KeyD),
        yaw: axis(Key::KeyQ, Key::KeyE) + axis(Key::ArrowLeft, Key::ArrowRight),
        gun: input.key_held(Key::Space) || input.mouse_held(MouseButton::Left),
        rockets: input.key_held(Key::KeyX) || input.mouse_held(MouseButton::Right),
        missile: input.key_pressed(Key::KeyZ) || input.mouse_pressed(MouseButton::Middle),
    };
    if let Some(g) = input.first_gamepad() {
        c.roll += g.axis(Axis::LeftStickX);
        c.pitch += g.axis(Axis::LeftStickY);
        c.yaw += g.axis(Axis::RightStickX);
        c.collective += g.axis(Axis::RightStickY);
        c.gun |= g.button_held(Button::RightTrigger2);
        c.rockets |= g.button_held(Button::RightTrigger);
        c.missile |= g.button_pressed(Button::LeftTrigger);
    }

    c.sanitized()
}

impl TalonCoast {
    /// The player's pose, or a viewpoint over the base when the player is gone.
    pub(super) fn player_pose(&self) -> crate::sim::components::PoseData {
        let world = self.sim.world();
        self.sim
            .player
            .and_then(|id| world.get_aircraft_entity(id))
            .map_or_else(
                || {
                    let b = self.sim.battlefield().terrain.base_center;
                    crate::sim::components::PoseData::at(glam::Vec3::new(b.x, 80.0, b.y), 0.0)
                },
                |e| **e.pose,
            )
    }

    /// Readouts for the HUD, if the player is alive.
    pub(super) fn flight_info(&self, cam: &CameraFrame, size: Vec2) -> Option<FlightInfo> {
        let e = self.sim.world().get_aircraft_entity(self.sim.player?)?;
        let bf = self.sim.battlefield();
        let terrain = &bf.terrain;
        let pos = e.pose.pos;
        let vel = e.motion.vel;
        let a = **e.arsenal;
        let top = self.camera.view == View::TopDown;
        Some(FlightInfo {
            ammo: [a.gun, a.rockets, a.missiles].map(|w| w.map(|w| w.ammo)),
            lock: self.lock(cam, size, pos),
            head: self.camera.head_offset(size),
            boresight: (self.camera.view == View::Cockpit)
                .then(|| boresight(cam, e.pose, size))
                .flatten(),
            marks: if top {
                self.marks(cam, size)
            } else {
                Vec::new()
            },
            me: top.then(|| me(cam, e.pose, size)).flatten(),
            goal: if top { self.goal(cam, size, pos) } else { None },
            blips: self.blips(pos, e.pose.yaw),
            missile_warning: self.incoming_missile() && self.sim.tick % 30 < 18,
            alarm: bf.alarm,
            pose: **e.pose,
            speed: glam::Vec2::new(vel.x, vel.z).length(),
            climb: vel.y,
            radar_alt: pos.y - terrain.surface(pos.x, pos.z) - crate::sim::flight::SKID_HEIGHT,
            pilot: **e.pilot,
            health: e.health.fraction(),
        })
    }

    /// The locked target on screen, or pinned to the edge in its direction.
    fn lock(&self, cam: &CameraFrame, size: Vec2, pos: Vec3) -> Option<hud::Lock> {
        let bf = self.sim.battlefield();
        let c = bf.player_lock.and_then(|id| bf.contact(id))?;
        let at = c.pos + Vec3::Y * 2.0;
        let (at, on_screen) = camera::locate(cam.view_proj, at, size, self.edge_margin());
        Some(hud::Lock {
            at,
            on_screen,
            label: c.kind.label(),
            range: c.pos.distance(pos),
        })
    }

    /// Living enemies on screen, objective targets marked.
    fn marks(&self, cam: &CameraFrame, size: Vec2) -> Vec<hud::Mark> {
        let kinds = self.objective_kinds();
        self.sim
            .battlefield()
            .living(TeamData::Red)
            .filter_map(|c| {
                let at = camera::project(cam.view_proj, c.pos, size)?;
                Some(hud::Mark {
                    at,
                    air: c.kind.is_air(),
                    objective: kinds.contains(&c.kind),
                })
            })
            .collect()
    }

    /// Edge point toward the nearest objective target, when none is on screen.
    fn goal(&self, cam: &CameraFrame, size: Vec2, pos: Vec3) -> Option<Vec2> {
        let kinds = self.objective_kinds();
        let wanted: Vec<Vec3> = self
            .sim
            .battlefield()
            .living(TeamData::Red)
            .filter(|c| kinds.contains(&c.kind))
            .map(|c| c.pos)
            .collect();
        let seen = |p: Vec3| camera::locate(cam.view_proj, p, size, self.edge_margin());
        if wanted.iter().any(|&p| seen(p).1) {
            return None;
        }

        let nearest = wanted
            .into_iter()
            .min_by(|a, b| a.distance(pos).total_cmp(&b.distance(pos)))?;
        Some(seen(nearest).0)
    }

    /// How far inside the screen edge arrows sit (x, y pixels): clear of the corner text,
    /// and above the instrument panel in the cockpit.
    fn edge_margin(&self) -> Vec2 {
        if self.camera.view == View::Cockpit {
            Vec2::new(60.0, 110.0)
        } else {
            Vec2::new(70.0, 84.0)
        }
    }

    /// Unit kinds the current objective wants destroyed; empty otherwise.
    fn objective_kinds(&self) -> &'static [UnitKind] {
        match self.sortie.objective() {
            Some(Objective::Destroy(_, kinds)) => kinds,
            _ => &[],
        }
    }

    /// Whether an enemy guided missile is homing on the player.
    fn incoming_missile(&self) -> bool {
        let world = self.sim.world();
        self.sim.shots().iter().any(|&id| {
            world.get_shot_entity(id).is_some_and(|s| {
                s.projectile.team == TeamData::Red && s.projectile.target == self.sim.player
            })
        })
    }

    /// Enemies around the player for the radar scope, objective targets marked.
    fn blips(&self, pos: glam::Vec3, yaw: f32) -> Vec<hud::Blip> {
        let kinds = self.objective_kinds();
        let (sin, cos) = yaw.sin_cos();
        self.sim
            .battlefield()
            .living(TeamData::Red)
            .filter(|c| c.pos.distance(pos) < hud::SCOPE_RANGE)
            .map(|c| {
                let d = c.pos - pos;
                // Rotate into the heading frame: +y ahead (nose along -z at yaw 0).
                let ahead = -d.z * cos - d.x * sin;
                let right = d.x * cos - d.z * sin;
                hud::Blip {
                    offset: Vec2::new(right, ahead),
                    air: c.kind.is_air(),
                    objective: kinds.contains(&c.kind),
                }
            })
            .collect()
    }
}

/// Where the airframe's nose points on the canvas: far out along it from the seat.
fn boresight(cam: &CameraFrame, pose: &PoseData, size: Vec2) -> Option<Vec2> {
    let rot = pose.rotation();
    let seat = pose.pos + rot * camera::SEAT;
    camera::project(cam.view_proj, seat + rot * Vec3::NEG_Z * 2000.0, size)
}

/// The player's canvas position and a point 20 m along the nose, if on screen.
fn me(cam: &CameraFrame, pose: &PoseData, size: Vec2) -> Option<(Vec2, Vec2)> {
    let at = camera::project(cam.view_proj, pose.pos, size)?;
    let ahead = pose.pos + pose.heading() * 20.0;
    let (nose, _) = camera::locate(cam.view_proj, ahead, size, Vec2::ZERO);
    Some((at, nose))
}
