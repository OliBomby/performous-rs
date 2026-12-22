//! Gameplay and song loading shared by the desktop game and the replay tests.
//!
//! - [`library`] discovers songs and caches headers. [`charts`] parses the notes.
//! - [`game`] dispatches input to the active screen. [`sing`] runs a performance.
//! - [`playback`] supplies the song clock. [`guitar`], [`dance`] and [`vocals`]
//!   score performances against the chart. [`recording`] captures engine calls
//!   so tests can replay them without a window or an audio device.
//!
//! For example, a singer can match a note in another octave.
//!
//! ```
//! use performous::vocals::{frequency_to_note, pitch_difference};
//!
//! let sung = frequency_to_note(220.0, 440.0);
//! assert_eq!(pitch_difference(69.0, sung), 0.0);
//! ```
#![deny(unsafe_code)]

pub mod animation;
pub mod assets;
pub mod audio;

mod av;
pub mod browser;
mod calendar;
pub mod catalog;
pub mod charts;
pub mod cli;
mod collation;
pub mod dance;
pub mod database;
pub mod devices;
pub mod display;
pub mod encoding;
mod expression;
mod fields;

pub mod game;
mod gl;
pub mod graph;
pub mod guitar;
#[cfg(feature = "webserver")]
pub mod http;

mod icu;
pub mod image;
pub mod input;
pub mod instrument;
pub mod library;
pub mod logging;
pub mod menu;
pub mod midi;
mod number;
mod output;
pub mod platform;
pub mod playback;
pub mod playlist;
pub mod profiler;
pub mod profiles;
pub mod recording;
pub mod scores;

mod sdl;
pub mod settings;
pub mod shader;
pub mod sing;
pub mod textures;
pub mod vocals;
pub mod web;
mod xml;

#[cfg(test)]
mod replays;
