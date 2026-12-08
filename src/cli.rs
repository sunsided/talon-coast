//! Command-line options: start view, autoplay and the screenshot harness used to check
//! rendering without a human at the keyboard.

use crate::render::camera::View;

/// Usage text printed for `--help` and on bad arguments.
pub const USAGE: &str = "\
talon-coast [options]
  --view cockpit|chase|top   start in this camera view (default chase)
  --autoplay                 let the autopilot fly and fight
  --mission N                skip the title and fly mission N (1-based)
  --seed N                   world seed (default 1)
  --res WxH                  internal render resolution (default 640x360)
  --no-dither                disable the posterised pixel look
  --screenshot PATH          save a screenshot (at --shot-frame) and quit
  --shot-frame N             frame to capture (default 240)
  --exit-after N             quit after N frames
  --warp SECONDS             simulate this many seconds before the first frame";

/// Parsed options.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// Camera view at start.
    pub view: View,
    /// Whether the autopilot flies from the start.
    pub autoplay: bool,
    /// Zero-based mission to fly straight away, skipping the title screen.
    pub mission: Option<usize>,
    /// World seed.
    pub seed: u64,
    /// Internal render resolution.
    pub resolution: (u32, u32),
    /// Whether the posterise/dither pass is on.
    pub dither: bool,
    /// Where to save a screenshot, if anywhere.
    pub screenshot: Option<String>,
    /// Frame on which the screenshot is taken.
    pub shot_frame: u64,
    /// Quit after this many frames.
    pub exit_after: Option<u64>,
    /// Seconds to fast-forward the simulation before the first frame.
    pub warp: f32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            view: View::Chase,
            autoplay: false,
            mission: None,
            seed: 1,
            resolution: (640, 360),
            dither: true,
            screenshot: None,
            shot_frame: 240,
            exit_after: None,
            warp: 0.0,
        }
    }
}

impl Options {
    /// Parses `args` (without the program name).
    ///
    /// # Errors
    ///
    /// Returns a message naming the offending argument for unknown flags, missing values
    /// and values that do not parse.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut o = Self::default();
        let mut it = args.into_iter();
        while let Some(arg) = it.next() {
            let mut value = || it.next().ok_or_else(|| format!("{arg} needs a value"));
            match arg.as_str() {
                "--view" => o.view = View::parse(&value()?).ok_or("unknown view")?,
                "--autoplay" => o.autoplay = true,
                "--mission" => o.mission = Some(number::<usize>(&value()?)?.saturating_sub(1)),
                "--seed" => o.seed = number(&value()?)?,
                "--res" => o.resolution = resolution(&value()?)?,
                "--no-dither" => o.dither = false,
                "--screenshot" => o.screenshot = Some(value()?),
                "--shot-frame" => o.shot_frame = number(&value()?)?,
                "--exit-after" => o.exit_after = Some(number(&value()?)?),
                "--warp" => o.warp = number(&value()?)?,
                "--help" | "-h" => return Err(USAGE.to_owned()),
                other => return Err(format!("unknown argument {other}\n{USAGE}")),
            }
        }

        Ok(o)
    }
}

/// Parses a number, naming the bad text on failure.
fn number<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("not a number: {s}"))
}

/// Parses `WxH` with both sides between 64 and 4096.
fn resolution(s: &str) -> Result<(u32, u32), String> {
    let (w, h) = s
        .split_once('x')
        .ok_or_else(|| format!("expected WxH, got {s}"))?;
    let (w, h): (u32, u32) = (number(w)?, number(h)?);
    if !(64..=4096).contains(&w) || !(64..=4096).contains(&h) {
        return Err(format!("resolution out of range: {s}"));
    }

    Ok((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<Options, String> {
        Options::parse(s.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn parses_harness_flags() {
        let o = parse("--view top --autoplay --res 320x180 --screenshot a.png --exit-after 9")
            .expect("valid");
        assert_eq!(o.view, View::TopDown);
        assert!(o.autoplay);
        assert_eq!(o.resolution, (320, 180));
        assert_eq!(o.screenshot.as_deref(), Some("a.png"));
        assert_eq!(o.exit_after, Some(9));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse("--res 10x10").is_err());
        assert!(parse("--seed").is_err());
        assert!(parse("--bogus").is_err());
    }
}
