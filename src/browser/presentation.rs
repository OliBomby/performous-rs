//! Geometry, captions and the song snapshot used to paint one browser frame.
use super::{
    Browser,
    native::{Book, Output, Text},
};
use crate::playlist::Queue;

#[derive(Copy, Clone, Default, Debug)]
pub struct Cover {
    pub index: usize,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub angle: f32,
    pub brightness: f32,
}
#[derive(Default)]
pub struct Carousel {
    pub current: usize,
    pub total: usize,
    pub height: f32,
    pub seconds: f64,
    pub controllers: bool,
    pub quarter: f64,
}
#[derive(Default)]
pub struct Covers {
    pub entries: [Cover; 8],
    pub count: usize,
    pub queue_brightness: f32,
}
#[derive(Copy, Clone, Default, Debug)]
pub struct Icon {
    pub sprite: u8,
    pub x: f32,
}
#[derive(Default)]
pub struct Icons {
    pub entries: [Icon; 8],
    pub count: usize,
}
#[derive(Default, Debug)]
pub struct Labels {
    pub no_search: String,
    pub no_filter: String,
    pub no_songs: String,
    pub website: String,
    pub search: String,
    pub songs: String,
    pub options: String,
    pub sort: String,
    pub filter: String,
    pub scores: String,
    pub jukebox: String,
    pub start: String,
    pub open: String,
    pub kinds: [String; 7],
    pub orders: [String; 11],
    pub playlist: [String; 5],
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CoverArt {
    Cover,
    Background,
    Dance,
    Band,
    Instrument,
    Singing,
}
pub struct Background {
    pub zoom: bool,
    pub scale: f32,
    pub left: f32,
    pub right: f32,
}
#[derive(Copy, Clone, Debug, Default)]
pub struct Context {
    pub empty: bool,
    pub filtered: bool,
    pub playlist_empty: bool,
}
// The browser lock pins these sources for the entire draw. Holding
// references avoids making a native call for each cover or beat.
pub struct Frame<'a> {
    pub songs: &'a Browser,
    pub output: &'a Output,
    pub queue: &'a Queue,
    pub book: &'a Book,
    pub locale: &'a Text,
}
