//! The one input format every pilot produces: player, autopilot and AI alike.

/// Stick, pedals, collective and triggers for one simulation tick.
///
/// Axes are in `[-1, 1]`. The flight model interprets them per aircraft type; ground units
/// only use the triggers.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Controls {
    /// Collective (helicopter) or throttle (jet): up is positive.
    pub collective: f32,
    /// Cyclic fore/aft: positive pushes the nose down to fly forward.
    pub pitch: f32,
    /// Cyclic left/right: positive banks right.
    pub roll: f32,
    /// Pedals: positive yaws right.
    pub yaw: f32,
    /// Fire the gun this tick.
    pub gun: bool,
    /// Fire a rocket salvo this tick.
    pub rockets: bool,
    /// Launch a guided missile at the locked target this tick.
    pub missile: bool,
}

impl Controls {
    /// Clamps every axis into `[-1, 1]` and replaces non-finite values by zero, so no input
    /// source can feed NaN into the flight model.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let clean = |v: f32| {
            if v.is_finite() {
                v.clamp(-1.0, 1.0)
            } else {
                0.0
            }
        };
        Self {
            collective: clean(self.collective),
            pitch: clean(self.pitch),
            roll: clean(self.roll),
            yaw: clean(self.yaw),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_clamps_and_drops_nan() {
        let c = Controls {
            collective: f32::NAN,
            pitch: 3.0,
            roll: -9.0,
            yaw: 0.5,
            ..Controls::default()
        }
        .sanitized();
        assert!(c.collective.abs() < f32::EPSILON);
        assert!((c.pitch - 1.0).abs() < f32::EPSILON);
        assert!((c.roll + 1.0).abs() < f32::EPSILON);
        assert!((c.yaw - 0.5).abs() < f32::EPSILON);
    }
}
