#pragma once

#include "fs.hh"
#include "song_fwd.hh"
#include "i18n.hh"
#include "log.hh"
#include "notes.hh"
#include "performous-core/src/library.rs.h"

#include <cstdint>
#include <memory>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

// Render borrowed UTF-8 directly. Rust strings need no temporary C string
// or heap allocation for a frame label or a parser diagnostic.
template <>
struct fmt::formatter<rust::String>: formatter<std::string_view> {
	template <typename FormatContext>
	auto format(rust::String const& value, FormatContext& ctx) const {
		return formatter<std::string_view>::format({value.data(), value.size()}, ctx);
	}
};

#if 0 // Translation keys used by Rust track selection
_("Guitar") _("Coop guitar") _("Rhythm guitar") _("Bass") _("Drums") _("Vocals") _("Harmonic 1") _("Harmonic 2") _("Harmonic 3")
#endif

using SongPtr = std::shared_ptr<Song>;
fs::path songFolder(Song const& song);
library::ChartText const& chartLocale() noexcept;
