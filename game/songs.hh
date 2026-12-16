#pragma once

#include "fs.hh"
#include "song.hh"
#include "performous-core/src/browser.rs.h"

#include "performous-core/src/library.rs.h"
#include <cstddef>
#include <cstdint>
#include <memory>
#include <vector>

class Game;
namespace highscores { struct Store; }

/// songs class for songs screen
class Songs {
  public:
	Songs(const Songs&) = delete;
	const Songs& operator=(const Songs&) = delete;
	/// constructor
	explicit Songs(rust::Slice<std::uint8_t const> songlist);
	highscores::Store& database() noexcept { return *m_library->history; }
	assets::Backgrounds& backgrounds() noexcept { return *m_library->backgrounds; }
	/// updates filtered songlist
	void update();
	browser::Browser& editable() noexcept { return *m_library->view; }
	std::unique_ptr<browser::SongAccess> makeAccess();
	browser::Loader const& loader() const noexcept { return *m_library->loader; }
	/// array access
	SongPtr const& operator[](std::size_t pos) const { return view().rows().at(view().visible().at(pos)).song; }
	/// number of songs
	size_t size() const { return view().visible().size(); }
	/// true if empty
	bool empty() const { return view().visible().empty(); }
	browser::Browser const& view() const { return *m_library->view; }
	/// Match the query with the active ICU collator.
	void setFilter(rust::Str query);
	enum class SortChange : int { BACK = -1, RESET = 0, FORWARD = 1 };
	void typeChange(SortChange diff);
	bool doneLoading() const { return progress().done(); }
	void sortSpecificChange(unsigned short sortOrder, bool descending = false);
	library::Progress const& progress() const { return loader().progress(); }
	/// Keep a UI operation or a web query on a single view of the list.
	auto lockBrowser() const { return progress().browser_guard(); }

  private:
	struct SongAccess;

	rust::Box<browser::Library> m_library;
};
