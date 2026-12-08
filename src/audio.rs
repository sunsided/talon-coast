//! Procedural sound: a few effects rendered to PCM once at start-up, triggered by the
//! simulation's events, plus the rotor's looping thump.
//!
//! Sound is optional. Without an audio device the game runs muted, and nothing here
//! touches the simulation.

mod bank;

use game_toolkit::prelude::{Audio, PlayOptions, SoundHandle};
use glam::Vec3;

use crate::sim::Sim;
use crate::sim::battlefield::Event;
use crate::sim::components::WeaponKind;

use bank::Bank;

/// Sample rate of every rendered effect.
const RATE: u32 = 22_050;

/// Most effects playing at once; extra cues are dropped.
const VOICES: usize = 14;

/// Seconds between two gun sounds; the gatling fires far faster than that.
const GUN_INTERVAL: f32 = 0.07;

/// Distance in metres at which an effect is at half volume.
const HALF_VOLUME_AT: f32 = 400.0;

/// Volume of the rotor loop.
const ROTOR_VOLUME: f32 = 0.35;

/// A sound the game wants to play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cue {
    /// A short burst of the gatling or a flak gun.
    Gun,
    /// A rocket leaving its pod.
    Rocket,
    /// A missile launch.
    Missile,
    /// A small blast: rocket or shell impact.
    Blast,
    /// A big blast: a destroyed unit.
    Boom,
}

/// Effect bank, the rotor loop and the cues collected since the last frame.
pub struct Sounds {
    /// Rendered effects.
    bank: Bank,
    /// The rotor loop, once audio has started.
    rotor: Option<SoundHandle>,
    /// Effects still playing, for the voice cap.
    voices: Vec<SoundHandle>,
    /// Cues and their volumes, collected tick by tick.
    pending: Vec<(Cue, f32)>,
    /// Seconds until the next gun sound may play.
    gun_cooldown: f32,
}

impl Default for Sounds {
    fn default() -> Self {
        Self::new()
    }
}

impl Sounds {
    /// Renders the effect bank. Takes a few milliseconds.
    #[must_use]
    pub fn new() -> Self {
        Self {
            bank: Bank::render(RATE),
            rotor: None,
            voices: Vec::new(),
            pending: Vec::new(),
            gun_cooldown: 0.0,
        }
    }

    /// Collects the cues of the tick `sim` just ran, heard from `listener`. Call after
    /// every tick: the event log only holds the latest one.
    pub fn collect(&mut self, sim: &Sim, listener: Vec3) {
        for event in &sim.log {
            let (cue, pos) = match *event {
                Event::Fired { kind, pos } => (fired(kind), pos),
                Event::Explosion { pos, size, .. } => {
                    (if size > 12.0 { Cue::Boom } else { Cue::Blast }, pos)
                }
                _ => continue,
            };
            let volume = 1.0 / (1.0 + pos.distance(listener) / HALF_VOLUME_AT);
            self.pending.push((cue, volume));
        }
    }

    /// Plays the collected cues (the loudest gun sound at most once per interval), keeps
    /// the rotor going, and forgets finished voices. `dt` is the frame time in seconds.
    pub fn play(&mut self, audio: Option<&mut Audio>, dt: f32) {
        let pending = std::mem::take(&mut self.pending);
        self.gun_cooldown = (self.gun_cooldown - dt).max(0.0);
        let Some(audio) = audio else {
            return;
        };

        self.start_rotor(audio);
        self.voices.retain(SoundHandle::is_playing);
        let gun = pending
            .iter()
            .filter(|(c, _)| *c == Cue::Gun)
            .map(|&(_, v)| v)
            .fold(0.0, f32::max);
        if gun > 0.0 && self.gun_cooldown == 0.0 {
            self.gun_cooldown = GUN_INTERVAL;
            self.start(audio, Cue::Gun, gun);
        }

        for &(cue, volume) in pending.iter().filter(|(c, _)| *c != Cue::Gun) {
            self.start(audio, cue, volume);
        }
    }

    /// Starts the rotor loop the first time audio is available.
    fn start_rotor(&mut self, audio: &mut Audio) {
        if self.rotor.is_some() {
            return;
        }

        let options = PlayOptions::looped().volume(ROTOR_VOLUME);
        self.rotor = audio
            .play_samples_with(&self.bank.rotor, RATE, options)
            .ok();
    }

    /// Plays one effect unless every voice is busy.
    fn start(&mut self, audio: &mut Audio, cue: Cue, volume: f32) {
        if self.voices.len() >= VOICES || volume < 0.03 {
            return;
        }

        let samples = match cue {
            Cue::Gun => &self.bank.gun,
            Cue::Rocket => &self.bank.rocket,
            Cue::Missile => &self.bank.missile,
            Cue::Blast => &self.bank.blast,
            Cue::Boom => &self.bank.boom,
        };
        let options = PlayOptions::default().volume(volume);
        if let Ok(handle) = audio.play_samples_with(samples, RATE, options) {
            self.voices.push(handle);
        }
    }
}

/// The cue for a weapon firing.
fn fired(kind: WeaponKind) -> Cue {
    match kind {
        WeaponKind::Rockets => Cue::Rocket,
        WeaponKind::Missile | WeaponKind::SamMissile | WeaponKind::AirMissile => Cue::Missile,
        WeaponKind::Gatling | WeaponKind::Flak => Cue::Gun,
    }
}
