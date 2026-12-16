//! Only the native decoder fixtures transfer individual readers by box.
use super::{AudioReader, Music, Output, Queue, VideoReader};
use crate::library::ffi::Chart;
use std::io;

pub(super) fn audio_reader(
    filename: &[u8],
    capacity: usize,
    rate: u32,
) -> io::Result<Box<AudioReader>> {
    AudioReader::open(filename, capacity, rate).map(Box::new)
}

pub(super) fn chart_video(chart: &Chart) -> io::Result<Box<VideoReader>> {
    VideoReader::from_chart(chart).map(Box::new)
}

pub(super) fn video_reader(filename: &[u8], gap: f64) -> io::Result<Box<VideoReader>> {
    VideoReader::open(filename, gap).map(Box::new)
}

pub(super) fn boxed_preview_beats(start: f64, has_beats: bool) -> Box<super::Preview> {
    Box::new(super::preview_beats(start, has_beats))
}

pub(super) fn queue() -> Box<Queue> {
    Box::default()
}

impl Music {
    #[expect(clippy::boxed_local, reason = "CXX transfers the opaque reader by box")]
    pub(super) fn attach(&mut self, name: String, reader: Box<AudioReader>) {
        self.attach_file(name, *reader);
    }
}

impl Output {
    #[expect(clippy::boxed_local, reason = "CXX transfers the opaque reader by box")]
    pub(super) fn load_sample(&self, name: String, reader: Box<AudioReader>, order: Vec<String>) {
        self.insert_effect(name, *reader, &order);
    }
}
