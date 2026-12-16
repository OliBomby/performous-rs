#include "songs.hh"
#include "performous-core/src/scores.rs.h"

browser::SongAccess Songs::access() noexcept {
	return {progress().songs(), database().history(), chartLocale()};
}

void Songs::update() {
	m_library.view->update(access());
}

void Songs::setFilter(rust::Str query) {
	m_library.view->search(access(), query);
}

void Songs::typeChange(SortChange diff) {
	m_library.view->filter_kind(access(), static_cast<int>(diff));
}

void Songs::sortSpecificChange(unsigned short sortOrder, bool descending) {
	m_library.view->sort_specific(access(), sortOrder, descending);
}
