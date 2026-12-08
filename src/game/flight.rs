//! The player's side of flight: manual input, and the readouts the HUD shows.

use game_toolkit::prelude::{Axis, Button, Context, Key, MouseButton};
use glam::Vec2;

use super::TalonCoast;
use crate::render::camera::CameraFrame;
use crate::render::hud::{self, FlightInfo};
use crate::sim::components::TeamData;
use crate::sim::controls::Controls;
use crate::sim::ecs::EntityAccess;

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
        let lock = bf.player_lock.and_then(|id| bf.contact(id)).map(|c| {
            let screen =
                crate::render::camera::project(cam.view_proj, c.pos + glam::Vec3::Y * 2.0, size);
            (screen, c.kind.label(), c.pos.distance(pos))
        });
        Some(FlightInfo {
            ammo: [a.gun, a.rockets, a.missiles].map(|w| w.map(|w| w.ammo)),
            lock,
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
        let objective = self.sortie.objective();
        let kinds: &[crate::sim::components::UnitKind] = match objective {
            Some(crate::sim::mission::Objective::Destroy(_, kinds)) => kinds,
            _ => &[],
        };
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
