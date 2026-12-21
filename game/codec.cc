#include "ffmpeg.hh"

std::unique_ptr<playback::Codec> playback::make_codec(rust::Slice<std::uint8_t const> filename, playback::DecoderStop const& stop) {
	return std::make_unique<FFmpeg>(filename, stop);
}

#ifdef PERFORMOUS_SCRIPTED_FRAMES
#include "capture.hh"
#include "texturedecode.hh"
bool textures::decode_other(Bytes, Raster&) { return false; }
bool textures::scripted_camera() { return false; }
std::unique_ptr<textures::FrameSource> textures::open_device(std::int32_t) { return {}; }
#endif
