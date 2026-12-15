#pragma once

#include "rust/cxx.h"
#include "song_fwd.hh"
#include <array>
#include <memory>
#include <cstddef>
#include <cstdint>

namespace notegraph { struct Painter; }
namespace browser { struct PickerFrame; }
namespace assets { struct Backgrounds; }
namespace playlist { struct Queue; struct NowPlaying; }
namespace devices { struct Session; }
namespace desktop { struct Banners; struct Desktop; }
namespace profiles { struct EntryFrame; struct SongScores; }
namespace settings { struct Registry; struct Labels; struct LocaleHost; }

namespace menus {
	struct PracticeAccess;
	struct PanelSetup;
	struct PanelFrame;
	struct Preferences;

	struct PanelHost {
		virtual ~PanelHost() = default;
		virtual notegraph::Painter const& painter() const noexcept = 0;
		virtual PanelSetup panel_setup() noexcept = 0;
		virtual PanelFrame panel_frame() noexcept = 0;
		virtual browser::PickerFrame browse() = 0;
		virtual playlist::Queue const& queue() const noexcept = 0;
		virtual playlist::NowPlaying& playing() noexcept = 0;
		virtual desktop::Desktop const& views() const noexcept = 0;
		virtual double duration(std::shared_ptr<Song> const&) const = 0;
		virtual void progress(rust::Str, float) = 0;
		virtual bool camera_enabled() const noexcept = 0;
		virtual Preferences& options() noexcept = 0;
		virtual devices::Session& audio_mut() noexcept = 0;
		virtual profiles::EntryFrame entry_frame() = 0;
		virtual profiles::SongScores song_scores() noexcept = 0;
		virtual PracticeAccess practice_access() noexcept = 0;
		virtual void rescan() = 0;
		virtual desktop::Banners& banners() noexcept = 0;
		virtual devices::Session const& audio() const noexcept = 0;
		virtual std::uint32_t ticks() const noexcept = 0;
		virtual rust::Vec<std::uint8_t> status_text() = 0;
	};

	struct Preferences {
		virtual ~Preferences() = default;
		virtual settings::Registry const& settings() const noexcept = 0;
		virtual settings::Labels const& labels() const noexcept = 0;
		virtual std::unique_ptr<settings::LocaleHost> catalog() = 0;
		virtual void reset_shaders() = 0;
		virtual void save_config(bool system) = 0;
		virtual void flash(rust::Str key) = 0;
		virtual void pause() = 0;
		virtual void activate(rust::Str name) = 0;
		virtual void finish() = 0;
	};
}
