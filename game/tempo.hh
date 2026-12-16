#pragma once

#include <cstdint>
#include <memory>

struct _aubio_tempo_t;
namespace playback {
	struct TempoBlock;

	// Each detector lives entirely on the preview analysis thread.
#ifdef PERFORMOUS_CORE_ONLY
	struct Tempo {
		float detect(TempoBlock&) noexcept { return 0; }
		float last_beat() const noexcept { return 0; }
		float beat_period() const noexcept { return 0; }
	};
	inline std::unique_ptr<Tempo> make_tempo(std::uint32_t, std::uint32_t) { return {}; }
#else
	class Tempo final {
		std::unique_ptr<_aubio_tempo_t, void(*)(_aubio_tempo_t*)> handle;
	public:
		Tempo(std::uint32_t rate, std::uint32_t window);
		float detect(TempoBlock& block) noexcept;
		float last_beat() const noexcept;
		float beat_period() const noexcept;
	};
	std::unique_ptr<Tempo> make_tempo(std::uint32_t rate, std::uint32_t window);
#endif
}
