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
    OPTIONS.set(options).ok();

    run::<TalonCoast>(AppConfig {
        title: "Talon Coast".into(),
        width: resolution.0 * 2,
        height: resolution.1 * 2,
        depth_format: Some(wgpu::TextureFormat::Depth32Float),
        virtual_resolution: Some(resolution),
        scale_mode: ScaleMode::Fit,
        ..Default::default()
    })
}
