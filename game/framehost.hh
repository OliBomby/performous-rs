#pragma once

#include <cstdint>
#include "rust/cxx.h"
#include <memory>

namespace desktop_sdl { struct System; }
namespace menus { struct SharedPanel; struct Performance; }

namespace settings { struct Registry; struct Item; }
namespace playback { struct Output; }
namespace library { struct Progress; }

namespace desktop {
	enum class Layer: std::uint8_t;
	struct Desktop;
	struct InputBatch;
	struct Feedback;

	// The production host holds only the resources used by other
	// native consumers. All live window and frame state stays in Rust.
	struct LiveHost {
		virtual ~LiveHost() = default;
		virtual menus::SharedPanel shared_panel() noexcept = 0;
		virtual void ready() noexcept = 0;
		virtual void stop() noexcept = 0;
		virtual library::Progress const& library_progress() const noexcept = 0;
		virtual void sync_gpu() noexcept = 0;
	};

#ifdef PERFORMOUS_SCRIPTED_FRAMES
	struct FrameHost {
		virtual ~FrameHost() = default;
		virtual Feedback feedback() noexcept = 0;
		virtual bool scripted_draw(Layer) = 0;
		virtual Desktop const& views() const noexcept = 0;
		virtual void ready() noexcept = 0;
		virtual void stop() noexcept = 0;
		virtual library::Progress const& library_progress() const noexcept = 0;
		virtual void begin_frame() noexcept {} // Scripted input in test builds.
		virtual void sync_gpu() noexcept = 0;
		virtual Desktop& runtime() noexcept = 0;
		virtual InputBatch input_batch() noexcept = 0;
		virtual void screenshot() = 0;
		virtual void swap() noexcept = 0;
		virtual void resize() = 0;
	};
#endif
}
