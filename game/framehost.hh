#pragma once

#include <cstdint>
#include "rust/cxx.h"
#include <memory>

namespace menus { struct PanelHost; }
namespace sing { struct StageHost; }

namespace input { struct ControllerState; }
namespace settings { struct Registry; struct Item; }
namespace playback { struct Output; }
namespace library { struct Progress; }

namespace desktop {
	struct Desktop;
	struct InputBatch;

	// All calls stay on the SDL thread. A recoverable failure skips the
	// remaining operations for this frame, including input processing.
	struct FrameHost {
		virtual ~FrameHost() = default;
		virtual void loading(rust::Str key, float progress) noexcept = 0;
		virtual void load_sample(rust::Str name, rust::Str file) noexcept = 0;
		virtual std::unique_ptr<sing::StageHost> make_stage() noexcept = 0;
		virtual std::unique_ptr<menus::PanelHost> make_panels() noexcept = 0;
		virtual Desktop const& views() const noexcept = 0;
		virtual void screenshot() = 0;
		virtual void screenshot_notice(rust::Str message) noexcept = 0;
		virtual void ready() noexcept = 0;
		virtual void save() noexcept = 0;
		virtual library::Progress const& library_progress() const noexcept = 0;
		virtual void loaded(std::size_t count) noexcept = 0;
		virtual settings::Registry const& begin_frame() noexcept = 0;
		virtual void draw() = 0;
		virtual void sync_gpu() noexcept = 0;
		virtual void swap() noexcept = 0;
		virtual void flash(rust::Str text) = 0;
		virtual Desktop& runtime() noexcept = 0;
		virtual InputBatch input_batch() noexcept = 0;
		virtual void flash_setting(rust::Str key) = 0;
		virtual void close_dialog() noexcept = 0;
		virtual void resize() = 0;
	};
}
