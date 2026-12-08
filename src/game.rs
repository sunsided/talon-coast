//! The game-toolkit [`Game`]: screens, input, the fixed-step simulation clock, rendering
//! and the screenshot harness.
//!
//! ```mermaid
//! stateDiagram-v2
//!     Title --> Briefing: mission chosen
//!     Briefing --> Flying: launch
//!     Flying --> Debrief: won or lost
//!     Flying --> Title: escape
//!     Debrief --> Title: continue
//!     Debrief --> Briefing: autoplay, next mission
//! ```

mod flight;

use std::sync::{Arc, OnceLock};

use game_toolkit::prelude::{Button, Color, Context, Frame, Game, Key, Painter, Result};
use glam::Vec2;

use crate::audio::Sounds;
use crate::cli::Options;
use crate::render::camera::{Camera, View};
use crate::render::{Renderer, hud, screens};
use crate::sim::Sim;
use crate::sim::TICK;
use crate::sim::autopilot::{Autopilot, Task};
use crate::sim::controls::Controls;
use crate::sim::mission::{MISSIONS, Objective, Outcome, Sortie};
use crate::terrain::Terrain;

/// Options parsed in `main`, read once by [`TalonCoast::init`] (the toolkit's `init` takes
/// no arguments).
pub static OPTIONS: OnceLock<Options> = OnceLock::new();

/// Most simulation ticks run per rendered frame. On a slow machine the game then runs in
/// slow motion instead of spiralling into ever longer frames.
const MAX_TICKS_PER_FRAME: u8 = 4;

/// Key help shown along the bottom edge in flight.
const HELP: &str = "WASD CYCLIC  Q/E PEDALS  R/F COLLECTIVE  SPACE GUN  X ROCKETS  Z MISSILE  C VIEW  P AUTO  MOUSE LOOK";

/// Seconds autoplay lingers on the title, briefing and debrief screens.
const AUTOPLAY_PAUSE: f32 = 4.0;

/// Frame rate below which scenery detail is reduced.
const SLOW_FPS: f32 = 24.0;

/// Seconds the frame rate must stay low before each reduction.
const SLOW_PATIENCE: f32 = 3.0;

/// Seconds between the end of a sortie and the debrief.
const DEBRIEF_DELAY: f32 = 3.0;

/// Which screen is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    /// Game name and mission list, over a demo flight.
    Title,
    /// The chosen mission's briefing, over its world.
    Briefing,
    /// The player flies.
    Flying,
    /// Results of the sortie.
    Debrief,
}

/// Top-level game state.
pub struct TalonCoast {
    /// Command-line options.
    options: Options,
    /// The island all missions share.
    terrain: Arc<Terrain>,
    /// The simulation of the current mission (or the title demo).
    sim: Sim,
    /// Progress of the current mission.
    sortie: Sortie,
    /// GPU scene renderer.
    renderer: Renderer,
    /// View and follow smoothing.
    camera: Camera,
    /// Autopilot, flying while `Some`.
    autopilot: Option<Autopilot>,
    /// Sound effects and the rotor loop.
    sounds: Sounds,
    /// Which screen is showing.
    screen: Screen,
    /// Mission highlighted on the title screen.
    selected: usize,
    /// Seconds spent on the current screen.
    screen_time: f32,
    /// Unsimulated real time carried over to the next frame, in seconds.
    accumulator: f32,
    /// Frames rendered so far.
    frame: u64,
    /// Smoothed frames per second, for the HUD.
    fps: f32,
    /// Seconds the frame rate has stayed below [`SLOW_FPS`].
    slow_time: f32,
}

impl Game for TalonCoast {
    fn init(ctx: &mut Context) -> Result<Self> {
        let options = OPTIONS.get().cloned().unwrap_or_default();
        let seed = u32::try_from(options.seed & 0xffff_ffff).unwrap_or(1);
        let terrain = Arc::new(Terrain::generate(seed));
        let selected = options.mission.unwrap_or(0) % MISSIONS.len();
        let (sim, sortie) = Sortie::start(Arc::clone(&terrain), options.seed, selected);
        let mut renderer = Renderer::new(&ctx.gfx, &terrain);
        if !options.dither {
            renderer.posterize = 0.0;
        }

        // `--mission` skips the title; the title runs a demo flight on autopilot.
        let screen = if options.mission.is_some() {
            Screen::Flying
        } else {
            Screen::Title
        };
        let piloted = screen == Screen::Title || options.autoplay;
        let mut game = Self {
            camera: Camera::new(options.view),
            autopilot: piloted.then(|| Autopilot::new(&sim)),
            sounds: Sounds::new(),
            options,
            terrain,
            sim,
            sortie,
            renderer,
            screen,
            selected,
            screen_time: 0.0,
            accumulator: 0.0,
            frame: 0,
            fps: 60.0,
            slow_time: 0.0,
        };
        if let Some(look) = game.options.look {
            game.camera.hold_look(look);
        }

        game.warp(game.options.warp);
        Ok(game)
    }

    fn update(&mut self, ctx: &mut Context, dt: f32) {
        // `dt` is capped for the simulation; timers and the frame rate use real time.
        let real = ctx.time.delta.as_secs_f32();
        self.screen_time += real;
        match self.screen {
            Screen::Title => self.title_input(ctx),
            Screen::Briefing => self.briefing_input(ctx),
            Screen::Flying => self.flying_input(ctx),
            Screen::Debrief => self.debrief_input(ctx),
        }

        // The world holds still while the briefing is read.
        if self.screen != Screen::Briefing {
            let controls = self.controls(ctx);
            self.advance(dt, controls);
        }

        self.sounds.play(ctx.audio.as_mut(), real);
        self.track_frame_rate(real);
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
        self.draw_overlay(&mut p, size, info.as_ref());
        drop(p);
        self.harness(ctx);
    }
}

impl TalonCoast {
    /// Title screen: pick a mission, launch its briefing, or quit.
    fn title_input(&mut self, ctx: &mut Context) {
        let input = &ctx.input;
        let n = MISSIONS.len();
        if input.key_pressed(Key::ArrowDown) || input.key_pressed(Key::KeyS) {
            self.selected = (self.selected + 1) % n;
        }

        if input.key_pressed(Key::ArrowUp) || input.key_pressed(Key::KeyW) {
            self.selected = (self.selected + n - 1) % n;
        }

        if confirm(ctx) || self.autoplay_due() {
            self.brief(self.selected);
        } else if ctx.input.key_pressed(Key::Escape) {
            ctx.quit();
        }
    }

    /// Briefing: launch on confirmation (or after a pause in autoplay).
    fn briefing_input(&mut self, ctx: &Context) {
        if confirm(ctx) || self.autoplay_due() {
            self.set_screen(Screen::Flying);
            if !self.options.autoplay {
                self.autopilot = None;
            }
        } else if ctx.input.key_pressed(Key::Escape) {
            self.set_screen(Screen::Title);
        }
    }

    /// Flight: view and autopilot keys, escape to the title, debrief once it is over.
    fn flying_input(&mut self, ctx: &Context) {
        if ctx.input.key_pressed(Key::Escape) {
            self.set_screen(Screen::Title);
            self.autopilot = Some(Autopilot::new(&self.sim));
            return;
        }

        self.handle_meta_keys(ctx);
        let (dx, dy) = ctx.input.mouse_delta();
        let width = px(ctx.gfx.size().0);
        let real = ctx.time.delta.as_secs_f32();
        self.camera.look_around(Vec2::new(dx, dy), width, real);
        if self.sortie.outcome == Outcome::Running {
            self.screen_time = 0.0;
        } else if self.screen_time > DEBRIEF_DELAY {
            self.set_screen(Screen::Debrief);
        }
    }

    /// Debrief: back to the title, or (autoplay) straight on to the next mission.
    fn debrief_input(&mut self, ctx: &Context) {
        let next = if self.sortie.outcome == Outcome::Won {
            (self.sortie.index + 1) % MISSIONS.len()
        } else {
            self.sortie.index
        };
        if self.autoplay_due() {
            self.brief(next);
        } else if confirm(ctx) || ctx.input.key_pressed(Key::Escape) {
            self.selected = next;
            self.set_screen(Screen::Title);
        }
    }

    /// Smooths the frame rate and, while it stays below [`SLOW_FPS`], draws trees over a
    /// shorter range, down to none.
    /// Frames longer than a quarter second (a hidden or stalled window) are ignored, so
    /// they cannot strip the trees; the range is never raised again.
    fn track_frame_rate(&mut self, real: f32) {
        if real <= 0.0 || real > 0.25 {
            return;
        }

        self.fps += (1.0 / real - self.fps) * 0.05;
        self.slow_time = if self.fps < SLOW_FPS {
            self.slow_time + real
        } else {
            0.0
        };
        if self.slow_time > SLOW_PATIENCE && self.renderer.tree_range > 0.0 {
            self.slow_time = 0.0;
            let range = self.renderer.tree_range * 0.5;
            self.renderer.tree_range = if range < 500.0 { 0.0 } else { range };
        }
    }

    /// Whether autoplay should leave the current screen on its own.
    fn autoplay_due(&self) -> bool {
        self.options.autoplay && self.screen_time > AUTOPLAY_PAUSE
    }

    /// Builds the world of mission `index` and shows its briefing.
    fn brief(&mut self, index: usize) {
        let terrain = Arc::clone(&self.terrain);
        let (sim, sortie) = Sortie::start(terrain, self.options.seed, index);
        self.sim = sim;
        self.sortie = sortie;
        self.selected = self.sortie.index;
        self.autopilot = Some(Autopilot::new(&self.sim));
        self.accumulator = 0.0;
        self.camera.snap();
        self.set_screen(Screen::Briefing);
    }

    /// Switches to `screen` and restarts its timer.
    fn set_screen(&mut self, screen: Screen) {
        self.screen = screen;
        self.screen_time = 0.0;
    }

    /// View switching, autopilot toggle and zoom.
    fn handle_meta_keys(&mut self, ctx: &Context) {
        let input = &ctx.input;
        let pad = input.first_gamepad();
        if input.key_pressed(Key::KeyC)
            || input.key_pressed(Key::KeyV)
            || pad.is_some_and(|g| g.button_pressed(Button::North))
        {
            self.camera.view = self.camera.view.next();
            self.camera.snap();
            self.camera.reset_look();
        }

        if input.key_pressed(Key::KeyP) || pad.is_some_and(|g| g.button_pressed(Button::West)) {
            self.autopilot = match self.autopilot {
                Some(_) => None,
                None => Some(Autopilot::new(&self.sim)),
            };
        }

        let scroll = input.scroll().1;
        if scroll != 0.0 {
            self.camera.zoom = (self.camera.zoom * (1.0 - scroll * 0.1)).clamp(150.0, 1400.0);
        }
    }

    /// The player's controls: the autopilot's, or the manual input.
    fn controls(&mut self, ctx: &Context) -> Controls {
        self.autopilot_controls()
            .unwrap_or_else(|| flight::manual_controls(ctx))
    }

    /// The autopilot's controls for the current objective, if it is flying.
    fn autopilot_controls(&mut self) -> Option<Controls> {
        let ap = self.autopilot.as_mut()?;
        ap.set_task(task(&self.sortie));
        Some(ap.controls(&self.sim))
    }

    /// Runs as many fixed ticks as `dt` seconds of real time allow (capped).
    fn advance(&mut self, dt: f32, controls: Controls) {
        self.accumulator = (self.accumulator + dt).min(TICK * f32::from(MAX_TICKS_PER_FRAME));
        let mut c = controls;
        while self.accumulator >= TICK {
            self.step(c);
            self.accumulator -= TICK;
            // Edge-triggered inputs fire once, not on every catch-up tick.
            c.missile = false;
            if let Some(next) = self.autopilot_controls() {
                c = next;
            }
        }
    }

    /// One simulation tick plus mission bookkeeping.
    fn step(&mut self, controls: Controls) {
        self.sim.step(controls);
        self.sortie.update(&mut self.sim);
        let listener = self.player_pose().pos;
        self.sounds.collect(&self.sim, listener);
    }

    /// Fast-forwards the simulation by `secs` seconds before the first frame (for
    /// screenshots of later moments).
    fn warp(&mut self, secs: f32) {
        let ticks = (secs / TICK).max(0.0);
        let mut i = 0.0;
        while i < ticks {
            let c = self.autopilot_controls().unwrap_or_default();
            self.step(c);
            i += 1.0;
        }
    }

    /// The HUD in flight, the screen overlays otherwise.
    fn draw_overlay(&self, p: &mut Painter<'_>, size: Vec2, info: Option<&hud::FlightInfo>) {
        match self.screen {
            Screen::Title => screens::title(p, size, self.selected, self.options.autoplay),
            Screen::Briefing => {
                screens::briefing(p, size, self.sortie.index, self.sortie.mission());
            }
            Screen::Debrief => screens::debrief(p, size, &self.sortie),
            Screen::Flying => {
                if let Some(info) = info {
                    hud::draw(p, size, self.camera.view, info);
                }

                let cockpit = self.camera.view == View::Cockpit;
                screens::objectives(p, size, &self.sortie, if cockpit { 20.0 } else { 6.0 });
                self.draw_status(p, size);
            }
        }
    }

    /// Title, view name, autopilot state, frame rate and the help line.
    fn draw_status(&self, p: &mut Painter<'_>, size: Vec2) {
        let cockpit = self.camera.view == View::Cockpit;
        let (x, y) = if cockpit { (50.0, 20.0) } else { (8.0, 6.0) };
        hud::shadow_text(p, [x, y], "TALON COAST", Color::hex(0xff_d8_a0));
        let auto = if self.autopilot.is_some() {
            "  AUTOPILOT"
        } else {
            ""
        };
        let fps = self.fps.round();
        let mode = format!("{}{auto}  {fps:>3} FPS", self.camera.view.label());
        hud::shadow_text(p, [x, y + 10.0], &mode, Color::hex(0xc0_c8_d8));
        if !cockpit {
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

/// What the autopilot should work on for the sortie's current objective.
fn task(sortie: &Sortie) -> Task {
    match sortie.objective() {
        Some(Objective::Destroy(_, kinds)) => Task::Destroy(kinds),
        Some(Objective::Return) => Task::Return,
        None => Task::Patrol,
    }
}

/// Whether the player confirmed: Enter, Space or the gamepad's south button.
fn confirm(ctx: &Context) -> bool {
    let input = &ctx.input;
    input.key_pressed(Key::Enter)
        || input.key_pressed(Key::Space)
        || input
            .first_gamepad()
            .is_some_and(|g| g.button_pressed(Button::South))
}

/// A pixel count as a float.
fn px(v: u32) -> f32 {
    f32::from(u16::try_from(v).unwrap_or(u16::MAX))
}
