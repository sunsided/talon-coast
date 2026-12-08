//! The game-toolkit [`Game`]: input, the fixed-step simulation clock, rendering and the
//! screenshot harness.

use std::sync::{Arc, OnceLock};

use game_toolkit::prelude::{Axis, Button, Color, Context, Frame, Game, Key, MouseButton, Result};
use glam::Vec2;

use crate::cli::Options;
use crate::render::Renderer;
use crate::render::camera::{Camera, CameraFrame, View};
use crate::render::hud::{self, FlightInfo};
use crate::sim::autopilot::Autopilot;
use crate::sim::components::TeamData;
use crate::sim::controls::Controls;
use crate::sim::ecs::EntityAccess;
use crate::sim::{Sim, TICK};
use crate::terrain::Terrain;

/// Options parsed in `main`, read once by [`TalonCoast::init`] (the toolkit's `init` takes
/// no arguments).
pub static OPTIONS: OnceLock<Options> = OnceLock::new();

/// Most simulation ticks run per rendered frame. On a slow machine the game then runs in
/// slow motion instead of spiralling into ever longer frames.
const MAX_TICKS_PER_FRAME: u8 = 4;

/// Key help shown along the bottom edge.
const HELP: &str =
    "WASD CYCLIC  Q/E PEDALS  R/F COLLECTIVE  SPACE GUN  X ROCKETS  Z MISSILE  C VIEW  P AUTOPILOT";

/// Top-level game state.
pub struct TalonCoast {
    /// Command-line options.
    options: Options,
    /// The simulation.
    sim: Sim,
    /// GPU scene renderer.
    renderer: Renderer,
    /// View and follow smoothing.
    camera: Camera,
    /// Autopilot, flying while `Some`.
    autopilot: Option<Autopilot>,
    /// Unsimulated real time carried over to the next frame, in seconds.
    accumulator: f32,
    /// Frames rendered so far.
    frame: u64,
    /// Smoothed frames per second, for the HUD.
    fps: f32,
    /// Seconds since the player's gunship was lost; a new one launches after a pause.
    downed: f32,
}

impl Game for TalonCoast {
    fn init(ctx: &mut Context) -> Result<Self> {
        let options = OPTIONS.get().cloned().unwrap_or_default();
        let seed = u32::try_from(options.seed & 0xffff_ffff).unwrap_or(1);
        let terrain = Arc::new(Terrain::generate(seed));
        let mut sim = Sim::new(Arc::clone(&terrain), options.seed);
        sim.spawn_range();
        crate::sim::garrison::garrison(&mut sim, crate::sim::garrison::ALL);
        let mut renderer = Renderer::new(&ctx.gfx, &terrain);
        if !options.dither {
            renderer.posterize = 0.0;
        }

        let mut autopilot = options.autoplay.then(|| Autopilot::new(&sim));
        warp(&mut sim, autopilot.as_mut(), options.warp);

        Ok(Self {
            camera: Camera::new(options.view),
            options,
            sim,
            renderer,
            autopilot,
            accumulator: 0.0,
            frame: 0,
            fps: 60.0,
            downed: 0.0,
        })
    }

    fn update(&mut self, ctx: &mut Context, dt: f32) {
        self.handle_meta_keys(ctx);
        let controls = self.controls(ctx);
        self.advance(dt, controls);
        if dt > 0.0 {
            self.fps += (1.0 / dt - self.fps) * 0.05;
        }
    }

    fn render(&mut self, ctx: &mut Context, frame: &mut Frame) {
        let (w, h) = ctx.gfx.size();
        let size = Vec2::new(px(w), px(h));
        let dt = ctx.time.delta.as_secs_f32();
        let pose = self.player_pose();
        let cam = self.camera.update(&pose, dt, size.x / size.y.max(1.0));
        let time = ctx.time.elapsed.as_secs_f32();
        let info = self.flight_info(&cam, size);
        let scene = self
            .renderer
            .prepare(&ctx.gfx, &self.sim, &cam, self.camera.view, time);
        let mut p = frame.painter(&mut ctx.gfx);
        p.clear(Color::hex(0x00_00_00));
        scene.queue(&mut p);
        if let Some(info) = info {
            hud::draw(&mut p, size, self.camera.view, &info);
        }

        self.draw_status(&mut p, size);
        drop(p);
        self.harness(ctx);
    }
}

impl TalonCoast {
    /// View switching, autopilot toggle, zoom and quit.
    fn handle_meta_keys(&mut self, ctx: &mut Context) {
        if ctx.input.key_pressed(Key::Escape) {
            ctx.quit();
        }

        let input = &ctx.input;
        let pad = input.first_gamepad();

        if input.key_pressed(Key::KeyC)
            || input.key_pressed(Key::KeyV)
            || pad.is_some_and(|g| g.button_pressed(Button::North))
        {
            self.camera.view = self.camera.view.next();
            self.camera.snap();
        }

        if input.key_pressed(Key::KeyP) || pad.is_some_and(|g| g.button_pressed(Button::West)) {
            self.autopilot = match self.autopilot {
                Some(_) => None,
                None => Some(Autopilot::new(&self.sim)),
            };
        }

        let scroll = input.scroll().1;
        if scroll != 0.0 {
            self.camera.zoom = (self.camera.zoom * (1.0 - scroll * 0.1)).clamp(120.0, 900.0);
        }
    }

    /// The player's controls for this frame: the autopilot's, or keyboard, mouse and
    /// gamepad combined.
    fn controls(&mut self, ctx: &Context) -> Controls {
        if let Some(ap) = self.autopilot.as_mut() {
            return ap.controls(&self.sim);
        }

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

    /// Runs as many fixed ticks as `dt` seconds of real time allow (capped).
    fn advance(&mut self, dt: f32, controls: Controls) {
        self.accumulator = (self.accumulator + dt).min(TICK * f32::from(MAX_TICKS_PER_FRAME));
        let mut c = controls;
        while self.accumulator >= TICK {
            self.sim.step(c);
            self.accumulator -= TICK;
            self.respawn();
            // Edge-triggered inputs fire once, not on every catch-up tick.
            c.missile = false;
            if let Some(ap) = self.autopilot.as_mut() {
                c = ap.controls(&self.sim);
            }
        }
    }

    /// Launches a replacement gunship from the base a few seconds after the player's was
    /// lost.
    fn respawn(&mut self) {
        if self.sim.player.is_some() {
            self.downed = 0.0;
            return;
        }

        self.downed += TICK;
        if self.downed > 4.0 {
            self.sim.spawn_player();
        }
    }

    /// The player's pose, or a viewpoint over the base when the player is gone.
    fn player_pose(&self) -> crate::sim::components::PoseData {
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
    fn flight_info(&self, cam: &CameraFrame, size: Vec2) -> Option<FlightInfo> {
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

    /// Title, view name, autopilot state, frame rate and the help line.
    fn draw_status(&self, p: &mut game_toolkit::prelude::Painter<'_>, size: Vec2) {
        let y = if self.camera.view == View::Cockpit {
            20.0
        } else {
            6.0
        };
        let x = if self.camera.view == View::Cockpit {
            50.0
        } else {
            8.0
        };
        hud::shadow_text(p, [x, y], "TALON COAST", Color::hex(0xff_d8_a0));
        let mode = format!(
            "{}{}  {:>3} FPS",
            self.camera.view.label(),
            if self.autopilot.is_some() {
                "  AUTOPILOT"
            } else {
                ""
            },
            self.fps.round()
        );
        hud::shadow_text(p, [x, y + 10.0], &mode, Color::hex(0xc0_c8_d8));
        if self.camera.view != View::Cockpit {
            hud::help_line(p, size, HELP);
        }
    }

    /// Screenshot capture and timed exit for unattended runs.
    fn harness(&mut self, ctx: &mut Context) {
        self.frame += 1;
        if let Some(path) = &self.options.screenshot {
            if self.frame == self.options.shot_frame {
                ctx.gfx.request_screenshot(path.clone());
            } else if self.frame >= self.options.shot_frame + 3 {
                ctx.quit();
            }
        }

        if self.options.exit_after.is_some_and(|n| self.frame >= n) {
            ctx.quit();
        }
    }
}

/// Fast-forwards the simulation by `secs` seconds before the first frame (for screenshots
/// of later moments).
fn warp(sim: &mut Sim, mut autopilot: Option<&mut Autopilot>, secs: f32) {
    let ticks = (secs / TICK).max(0.0);
    let mut i = 0.0;
    while i < ticks {
        let c = autopilot
            .as_deref_mut()
            .map_or_else(Controls::default, |ap| ap.controls(sim));
        sim.step(c);
        i += 1.0;
    }
}

/// A pixel count as a float.
fn px(v: u32) -> f32 {
    f32::from(u16::try_from(v).unwrap_or(u16::MAX))
}
