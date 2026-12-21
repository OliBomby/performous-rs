//! Gameplay and song loading shared by the desktop game and the replay tests.
#![deny(unsafe_code)]

// Only the scripted fixtures and standard library compatibility
// adapters can produce an exception across the host boundary.
#[cfg(performous_bridge)]
pub type HostError = cxx::Exception;
#[cfg(not(performous_bridge))]
pub type HostError = std::io::Error;

pub mod animation;
pub mod assets;
pub mod audio;
#[cfg(performous_desktop)]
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
#[cfg(feature = "native-tests")]
mod fixtures;
pub mod game;
mod gl;
pub mod graph;
pub mod guitar;
#[cfg(feature = "webserver")]
pub mod http;
#[cfg(performous_desktop)]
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
#[cfg(feature = "desktop-sdl")]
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
