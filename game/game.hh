#pragma once

#include <memory>
#include <string>
#include "performous-core/src/game.rs.h"

#include "opengl_text.hh"
#include "graphic/window.hh"
#include "performous-core/src/playlist.rs.h"
#include "texture.hh"
#include "performous-core/src/browser.rs.h"
#include "audio.hh"
#include "i18n.hh"
#include "performous-core/src/game/session.rs.h"

class Game {
  public:
	Game(Window& window, rust::Slice<std::uint8_t const> songlist):
	  m_window(window), m_session(window.openSession(songlist)) {}
	browser::Library& library() noexcept { return *m_session->library; }
	browser::Library const& library() const noexcept { return *m_session->library; }
	desktop::Desktop const& runtime() const { return *m_session->runtime; }
	desktop::Desktop& runtime() { return *m_session->runtime; }
	/// Reload OpenGL resources (after fullscreen toggle etc)
	void reloadGL() { runtime().reload_screen(); }

	/// Show performous logo
	desktop::Banners& banners() noexcept { return *m_session->banners; }
	desktop::BannerArt& bannerArt() noexcept { return *m_session->art; }
	menus::Performance& performance() noexcept { return *m_session->performance; }
	playlist::NowPlaying& playing() noexcept { return performance().playing(); }
	playlist::Queue const& getCurrentPlayList() const { return *m_session->queue; }
#ifdef USE_WEBSERVER
	void notificationFromWebserver(std::string message) { m_webserverMessage = message; }
	std::string subscribeWebserverMessages() { return m_webserverMessage; }
#endif

	Window& getWindow() { return m_window; }

private:
	Window& m_window;
	rust::Box<desktop::GameSession> m_session;
#ifdef USE_WEBSERVER
	std::string m_webserverMessage = "Trying to connect to webserver";
#endif
};
