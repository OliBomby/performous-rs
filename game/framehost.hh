#pragma once

#include <cstdint>
#include "rust/cxx.h"
#include <memory>

namespace desktop_sdl { struct System; }
namespace menus { struct PanelAdapter; struct Performance; }

namespace settings { struct Registry; struct Item; }
namespace playback { struct Output; }
namespace library { struct Progress; }

namespace desktop {
	enum class Layer: std::uint8_t;
	struct Desktop;
	struct InputBatch;
	struct Feedback;
	struct Drawing;

	// All calls stay on the SDL thread. A recoverable failure skips the
	// remaining operations for this frame, including input processing.
	struct FrameHost {
		virtual ~FrameHost() = default;
		virtual Feedback feedback() noexcept = 0;
		virtual Drawing drawing() noexcept = 0;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		virtual bool scripted_draw(Layer) { return false; }
#endif
		virtual std::unique_ptr<menus::PanelAdapter> make_panels() noexcept = 0;
		virtual Desktop const& views() const noexcept = 0;
		virtual void ready() noexcept = 0;
		virtual void stop() noexcept = 0;
		virtual library::Progress const& library_progress() const noexcept = 0;
		virtual void begin_frame() noexcept {} // Scripted input in test builds.
		virtual void sync_gpu() noexcept = 0;
		virtual Desktop& runtime() noexcept = 0;
		virtual InputBatch input_batch() noexcept = 0;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		// Scripted launch fixtures have no SDL window.
		virtual void screenshot() = 0;
		virtual void swap() noexcept = 0;
		virtual void resize() = 0;
#else
		virtual desktop_sdl::System& window_system() noexcept = 0;
#endif
	};
}
