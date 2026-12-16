#include "webserver.hh"

#ifdef USE_WEBSERVER
#include "configuration.hh"
#include "game.hh"
#include "log.hh"
#include "songs.hh"

WebServer::WebServer(Game& game, Songs& songs): m_game(game), m_songs(songs) {
	auto access = config["game/webserver_access"].ui();
	if (!access) {
		SpdLogger::notice(LogSystem::WEBSERVER, "Not starting webserver.");
		return;
	}
	try {
		m_listener.emplace(remote::listener(access == 1, config["game/webserver_port"].ui(),
			config["game/webserver_fallback_port"].ui()));
		m_dispatch = std::thread([this] { (*m_listener)->dispatch(*this); });
	} catch (std::exception const& e) {
		m_listener.reset();
		SpdLogger::error(LogSystem::WEBSERVER, "Error starting webserver. Exception={}.", e.what());
	}
}

WebServer::~WebServer() {
	if (m_listener) (*m_listener)->stop();
	if (m_dispatch.joinable()) m_dispatch.join();
}

#endif
