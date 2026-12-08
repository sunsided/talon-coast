//! The effects, rendered from noise, sine waves and envelopes.

use std::f32::consts::TAU;

/// Every effect as mono PCM in `-1..=1`.
pub struct Bank {
    /// Gatling or flak report.
    pub gun: Vec<f32>,
    /// Rocket launch whoosh.
    pub rocket: Vec<f32>,
    /// Missile launch roar.
    pub missile: Vec<f32>,
    /// Small explosion.
    pub blast: Vec<f32>,
    /// Large explosion.
    pub boom: Vec<f32>,
    /// One second of rotor thump that loops seamlessly.
    pub rotor: Vec<f32>,
    /// One second of steady lock-warning beeps that loops seamlessly.
    pub lock: Vec<f32>,
    /// One second of fast two-tone missile alarm that loops seamlessly.
    pub alarm: Vec<f32>,
}

impl Bank {
    /// Renders every effect at `rate` samples per second.
    #[must_use]
    pub fn render(rate: u32) -> Self {
        let mut voice = Voice::new(rate);
        Self {
            gun: voice.render(0.09, Voice::gun),
            rocket: voice.render(0.6, Voice::rocket),
            missile: voice.render(1.3, Voice::missile),
            blast: voice.render(0.9, |v, t| v.explosion(t, 0.6, 0.5)),
            boom: voice.render(2.0, |v, t| v.explosion(t, 1.0, 0.18)),
            rotor: voice.render(1.0, Voice::rotor),
            lock: voice.render(1.0, |_, t| lock(t)),
            alarm: voice.render(1.0, |_, t| alarm(t)),
        }
    }
}

/// A tiny noise synthesizer: white noise through a one-pole low-pass filter.
struct Voice {
    /// Samples per second.
    rate: f32,
    /// Xorshift state for the noise.
    state: u32,
    /// Low-pass filter memory.
    low: f32,
}

impl Voice {
    /// A voice at `rate` samples per second.
    fn new(rate: u32) -> Self {
        Self {
            rate: f32::from(u16::try_from(rate).unwrap_or(u16::MAX)),
            state: 0x9e37_79b9,
            low: 0.0,
        }
    }

    /// Renders `seconds` of `f(self, t)` and normalises the peak to 0.9.
    fn render(&mut self, seconds: f32, f: impl Fn(&mut Self, f32) -> f32) -> Vec<f32> {
        self.low = 0.0;
        let mut out = Vec::new();
        let mut t = 0.0;
        while t < seconds {
            out.push(f(self, t));
            t += 1.0 / self.rate;
        }

        let peak = out.iter().fold(0.0_f32, |m, s| m.max(s.abs())).max(1e-6);
        for s in &mut out {
            *s *= 0.9 / peak;
        }

        out
    }

    /// White noise in `-1..=1`.
    fn noise(&mut self) -> f32 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 17;
        self.state ^= self.state << 5;
        f32::from(u16::try_from(self.state >> 16).unwrap_or(0)) / 32_768.0 - 1.0
    }

    /// Noise low-passed with a cutoff of about `hz`.
    fn rumble(&mut self, hz: f32) -> f32 {
        let a = (TAU * hz / self.rate).min(1.0);
        let n = self.noise();
        self.low += (n - self.low) * a;
        self.low
    }

    /// A sharp crack with a short thump under it.
    fn gun(&mut self, t: f32) -> f32 {
        let crack = self.noise() * (-t * 70.0).exp();
        let thump = (TAU * 95.0 * t).sin() * (-t * 35.0).exp();
        crack * 0.6 + thump
    }

    /// A rushing hiss that swells and fades.
    fn rocket(&mut self, t: f32) -> f32 {
        let envelope = (t * 40.0).min(1.0) * (-t * 5.0).exp();
        self.rumble(2500.0) * envelope
    }

    /// A long roar whose pitch climbs as the motor burns.
    fn missile(&mut self, t: f32) -> f32 {
        let envelope = (t * 12.0).min(1.0) * (-t * 2.2).exp();
        self.rumble(700.0 + 1600.0 * t) * envelope
    }

    /// A blast that decays at `decay` per second, with a sub-bass punch of `weight`.
    fn explosion(&mut self, t: f32, weight: f32, decay: f32) -> f32 {
        let body = self.rumble(900.0 * (-t * 2.0).exp() + 120.0) * (-t * 3.0 / (decay + 0.5)).exp();
        let sub = (TAU * 48.0 * t).sin() * (-t * 4.0).exp() * weight;
        body * 3.0 + sub
    }

    /// Blade slap 18 times a second over a low hum; whole cycles, so the loop is seamless.
    fn rotor(&mut self, t: f32) -> f32 {
        let phase = (t * 18.0).fract();
        let slap = self.rumble(400.0) * (-phase * 18.0).exp();
        let hum = (TAU * 36.0 * t).sin() * 0.25;
        slap * 4.0 + hum
    }
}

/// A sine at `hz` with a little third harmonic, so small speakers carry it.
fn tone(hz: f32, t: f32) -> f32 {
    (TAU * hz * t).sin() + 0.3 * (TAU * 3.0 * hz * t).sin()
}

/// An on/off envelope at `phase` in `0..1`: on for the first `duty` of the cycle, with
/// 5 ms ramps so the beeps do not click.
fn gate(phase: f32, duty: f32) -> f32 {
    let ramp = 0.02;
    (phase / ramp).min((duty - phase) / ramp).clamp(0.0, 1.0)
}

/// Four short 1 kHz beeps a second; whole cycles, so the loop is seamless.
fn lock(t: f32) -> f32 {
    tone(1000.0, t) * gate((t * 4.0).fract(), 0.4)
}

/// A warble between 1.2 and 0.9 kHz eight times a second, never silent; whole
/// cycles, so the loop is seamless.
fn alarm(t: f32) -> f32 {
    let high = (t * 8.0).fract() < 0.5;
    tone(if high { 1200.0 } else { 900.0 }, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_effect_is_audible_and_in_range() {
        let b = Bank::render(22_050);
        for (name, s) in [
            ("gun", &b.gun),
            ("rocket", &b.rocket),
            ("missile", &b.missile),
            ("blast", &b.blast),
            ("boom", &b.boom),
            ("rotor", &b.rotor),
            ("lock", &b.lock),
            ("alarm", &b.alarm),
        ] {
            assert!(!s.is_empty(), "{name} empty");
            assert!(
                s.iter().all(|v| v.is_finite() && v.abs() <= 1.0),
                "{name} clips"
            );
            let mean = s.iter().map(|v| v * v).sum::<f32>()
                / f32::from(u16::try_from(s.len()).unwrap_or(u16::MAX));
            let rms = mean.sqrt();
            assert!(rms > 0.02, "{name} too quiet: {rms}");
        }
    }
}
