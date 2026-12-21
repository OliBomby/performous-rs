#include "performous-core/src/playback.rs.h"
#include "capture.hh"
#include "texturedecode.hh"

std::unique_ptr<playback::Codec> playback::make_codec(rust::Slice<std::uint8_t const>, playback::DecoderStop const&) {
    return {};
}

bool textures::decode_other(Bytes, Raster&) { return false; }
bool textures::scripted_camera() { return false; }
std::unique_ptr<textures::FrameSource> textures::open_device(std::int32_t) { return {}; }
