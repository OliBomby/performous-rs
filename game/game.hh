#pragma once

#include <memory>
#include <string>
#include "performous-core/src/game.rs.h"

#include "opengl_text.hh"
#include "performous-core/src/playlist.rs.h"
#include "texture.hh"
#include "performous-core/src/browser.rs.h"
#include "audio.hh"
#include "i18n.hh"
#include "performous-core/src/game/session.rs.h"

class Game {
  public:
	explicit Game(rust::Box<desktop::DesktopSession> session): m_session(std::move(session)) {}
	browser::Library& library() noexcept { return *m_session->game.library; }
	browser::Library const& library() const noexcept { return *m_session->game.library; }
	desktop::Desktop const& runtime() const { return *m_session->game.runtime; }
	desktop::Desktop& runtime() { return *m_session->game.runtime; }
	desktop::Banners const& banners() const noexcept { return *m_session->game.banners; }
	desktop::BannerArt const& bannerArt() const noexcept { return *m_session->game.art; }
	desktop::Drawing drawing() noexcept {
		return {banners(), bannerArt(), system(), runtime(), painter()};
	}
	menus::Performance& performance() noexcept { return *m_session->game.performance; }
	playlist::NowPlaying& playing() noexcept { return performance().playing(); } // Replay generator
	playlist::Queue const& getCurrentPlayList() const { return *m_session->game.queue; }
#ifdef USE_WEBSERVER
	void notificationFromWebserver(std::string message) { m_webserverMessage = message; }
	std::string subscribeWebserverMessages() { return m_webserverMessage; }
#endif

	notegraph::Painter const& painter() const noexcept { return m_session->painter; }
	desktop_sdl::System& system() noexcept { return *m_session->system; }

private:
	rust::Box<desktop::DesktopSession> m_session;
#ifdef USE_WEBSERVER
	std::string m_webserverMessage = "Trying to connect to webserver";
#endif
};
