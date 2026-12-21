#pragma once

#include "game/assets.hh"
#include "game/song.hh"

inline void setSource(Song& chart, fs::path const& folder, fs::path const& file = {}) {
	chart.set_source(assets::bytes(folder.u8string()), assets::bytes(file.u8string()));
}

inline fs::path songFilename(Song const& song) {
	return assets::path({song.filename.data(), song.filename.size()});
}

inline library::Source readChart(Song& chart) {
	library::ParseReport report{};
	return chart.read_source(report);
}

inline void parseChart(Song& chart, charts::Format format, std::string_view bytes) {
	library::ParseReport report{};
	chart.parse_song(chartLocale(), format,
		{reinterpret_cast<std::uint8_t const*>(bytes.data()), bytes.size()}, report);
}
