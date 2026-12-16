#include "tempo.hh"

#include "performous-core/src/playback.rs.h"
#include <aubio/aubio.h>
#include <stdexcept>

namespace playback {
	static constexpr auto hop = std::tuple_size_v<decltype(TempoBlock::samples)>;

	Tempo::Tempo(std::uint32_t rate, std::uint32_t window):
	  handle(new_aubio_tempo("default", window, hop, rate), del_aubio_tempo) {
		if (!handle) throw std::runtime_error("Cannot initialize preview tempo detection");
	}

	float Tempo::detect(TempoBlock& block) noexcept {
		smpl_t value = 0;
		fvec_t input{hop, block.samples.data()}, result{1, &value};
		aubio_tempo_do(handle.get(), &input, &result);
		return value;
	}

	float Tempo::last_beat() const noexcept { return aubio_tempo_get_last_s(handle.get()); }
	float Tempo::beat_period() const noexcept { return aubio_tempo_get_period_s(handle.get()); }

	std::unique_ptr<Tempo> make_tempo(std::uint32_t rate, std::uint32_t window) {
		if (rate == 0 || window < hop) throw std::invalid_argument("Invalid preview tempo settings");
		return std::make_unique<Tempo>(rate, window);
	}
}
