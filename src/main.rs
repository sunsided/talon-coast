//! Talon Coast launcher: parses options and runs the game window.

use game_toolkit::prelude::{AppConfig, Result, ScaleMode, run, wgpu};
use helicopter::cli::Options;
use helicopter::game::{OPTIONS, TalonCoast};

/// Parses the command line and opens the game window.
fn main() -> Result<()> {
    #[cfg(not(target_arch = "wasm32"))]
    env_logger::init();
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(o) => o,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let resolution = options.resolution;
    // Unattended runs must not wait for a vertical blank: with the display asleep a
    // vsynced present blocks for about a second per frame.
    let vsync = options.screenshot.is_none() && options.exit_after.is_none();
    OPTIONS.set(options).ok();

    run::<TalonCoast>(AppConfig {
        title: "Talon Coast".into(),
        width: resolution.0 * 2,
        height: resolution.1 * 2,
        depth_format: Some(wgpu::TextureFormat::Depth32Float),
        virtual_resolution: Some(resolution),
        scale_mode: ScaleMode::Fit,
        vsync,
        // The game generates everything it shows, so the web build has no assets to fetch.
        web_preload: Some(Vec::new()),
        canvas_id: Some("game".into()),
        ..Default::default()
    })
}
