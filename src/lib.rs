//! Talon Coast: a procedural attack-helicopter game.
//!
//! The crate splits into a headless, deterministic [`sim`] (ECS world, flight models,
//! weapons, AI, missions) and a [`render`]er plus [`game`] shell on top of game-toolkit.
//! Every model, texture and sound is generated at start-up; the game ships no asset files.

pub mod audio;
pub mod cli;
pub mod game;
pub mod noise;
pub mod render;
pub mod sim;
pub mod terrain;
