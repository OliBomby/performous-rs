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
	~Game() { runtime().close_screen(); }
	desktop::Desktop const& runtime() const { return *m_session->runtime; }
	desktop::Desktop& runtime() { return *m_session->runtime; }
	/// Reload OpenGL resources (after fullscreen toggle etc)
	void reloadGL() { runtime().reload_screen(); }

	/// Show performous logo
	desktop::Banners& banners() noexcept { return *m_session->banners; }
	desktop::BannerArt& bannerArt() noexcept { return *m_session->art; }
	///global playlist access
	playlist::NowPlaying& playing() noexcept { return *m_session->playing; }
	playlist::Queue const& getCurrentPlayList() const { return *m_session->queue; }
#ifdef USE_WEBSERVER
	void notificationFromWebserver(std::string message) { m_webserverMessage = message; }
	std::string subscribeWebserverMessages() { return m_webserverMessage; }
#endif

	input::ControllerState& controllers() noexcept { return *m_session->controllers; }
	Window& getWindow() { return m_window; }
	devices::Session& getAudio() { return *m_session->audio; }

private:
	Window& m_window;
	rust::Box<desktop::GameSession> m_session;
#ifdef USE_WEBSERVER
	std::string m_webserverMessage = "Trying to connect to webserver";
#endif
};
