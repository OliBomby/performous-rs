#include "webserver.hh"

#ifdef USE_WEBSERVER
#include "songs.hh"
#include "log.hh"
#include "unicode.hh"
#include <iterator>
#include "game.hh"

namespace {
	remote::Song snapshot(Song const& song, double duration = 0.0) {
		return remote::snapshot(song.info, song.status == library::LoadStatus::ParserError, duration);
	}
}

void WebServer::notify(rust::Str message) const {
	auto lock = m_songs.lockBrowser();
	m_game.notificationFromWebserver(std::string(message));
}

rust::Vec<std::uint8_t> WebServer::asset(rust::Str path) const {
	auto name = fs::path(std::string(path)).filename().string();
	auto lock = m_songs.lockBrowser();
	auto filename = findFile(name).u8string();
	rust::Vec<std::uint8_t> result;
	result.reserve(filename.size());
	for (auto byte: filename) result.push_back(static_cast<std::uint8_t>(byte));
	return result;
}

rust::Vec<remote::Song> WebServer::browse(rust::Str query, bool refresh, browser::WebOrder const& order) const {
	auto lock = m_songs.lockBrowser();
	m_songs.setFilter(query);
	if (refresh) {
		if (order.valid) m_songs.sortSpecificChange(static_cast<unsigned short>(order.order), order.descending);
		m_songs.update();
	}
	rust::Vec<remote::Song> items;
	items.reserve(m_songs.size());
	for (std::size_t i = 0; i < m_songs.size(); ++i) items.push_back(snapshot(*m_songs[i]));
	return items;
}

rust::Vec<remote::Song> WebServer::playlist() const {
	auto queue = m_game.getCurrentPlayList().snapshot();
	rust::Vec<remote::Song> items;
	auto entries = queue->items();
	items.reserve(entries.size());
	for (auto const& row: entries) {
		auto const& song = row.song;
		auto lock = m_songs.lockBrowser();
		items.push_back(snapshot(*song, song->duration_seconds()));
	}
	return items;
}

std::size_t WebServer::queue_size() const {
	return m_game.getCurrentPlayList().size();
}

remote::Added WebServer::add(remote::Song const& wanted) const {
	auto lock = m_songs.lockBrowser();
	m_songs.setFilter("");
	for (std::size_t i = 0; i < m_songs.size(); ++i) {
		auto const& song = m_songs[i];
		if (!wanted.matches(song->info)) continue;
		if (song->status == library::LoadStatus::ParserError) return remote::Added::Broken;
		SpdLogger::debug(LogSystem::WEBSERVER, "Adding {} - {} to the playlist.", song->info.artist, song->info.title);
		m_game.getCurrentPlayList().push(song);
		return remote::Added::Queued;
	}
	return remote::Added::Missing;
}

bool WebServer::remove_song(std::uint32_t index) const {
	return m_game.getCurrentPlayList().remove(index);
}

void WebServer::move_song(std::uint32_t index, std::uint32_t position) const {
	m_game.getCurrentPlayList().move_song(index, position);
}

void WebServer::edited() const {
	m_game.getCurrentPlayList().notify_edit();
}

rust::Vec<remote::Translation> WebServer::language() const {
	static const std::string keys[] = {
		translate_noop("Performous web frontend"),
		translate_noop("View database"),
		translate_noop("View playlist"),
		translate_noop("Search and add"),
		translate_noop("Sort by"),
		translate_noop("Artist"),
		translate_noop("Title"),
		translate_noop("Language"),
		translate_noop("Edition"),
		translate_noop("Creator"),
		translate_noop("Sort order"),
		translate_noop("Normal"),
		translate_noop("Inverted"),
		translate_noop("Update every 10 sec"),
		translate_noop("Refresh database"),
		translate_noop("Upcoming songs"),
		translate_noop("Refresh playlist"),
		translate_noop("Web interface by Niek Nooijens and Arjan Speiard, for full credits regarding Performous see /docs/Authors.txt"),
		translate_noop("Search"),
		translate_noop("Available songs"),
		translate_noop("Search for songs"),
		translate_noop("Yes"),
		translate_noop("No"),
		translate_noop("Move up"),
		translate_noop("Move down"),
		translate_noop("Set position"),
		translate_noop("Remove song"),
		translate_noop("Desired position of song"),
		translate_noop("Cancel"),
		translate_noop("Successfully removed song from playlist."),
		translate_noop("Failed removing song from playlist!"),
		translate_noop("Successfully changed position of song."),
		translate_noop("Failed changing position of song!"),
		translate_noop("Successfully moved song up."),
		translate_noop("Failed moving song up!"),
		translate_noop("Successfully moved song down."),
		translate_noop("Failed moving song down!"),
		translate_noop("Successfully added song to the playlist."),
		translate_noop("Failed adding song to the playlist!"),
		translate_noop("No songs found with current filter."),
		translate_noop("Has error")
	};
	auto lock = m_songs.lockBrowser();
	rust::Vec<remote::Translation> items;
	items.reserve(std::size(keys));
	for (auto const& key: keys)
		items.push_back({rust::String(UnicodeUtil::toLower(key)), rust::String(_(key))});
	return items;
}
#endif
