#pragma once

#include <memory>
#include <string>
#include "controllers.hh"
#include "performous-core/src/game.rs.h"

#include "opengl_text.hh"
#include "graphic/window.hh"
#include "performous-core/src/playlist.rs.h"
#include "texture.hh"
#include "audio.hh"
#include "i18n.hh"
#include "performous-core/src/game/session.rs.h"

class Game {
  public:
	Game(Window& window);
	~Game();
	desktop::Desktop const& runtime() const { return *m_session->runtime; }
	desktop::Desktop& runtime() { return *m_session->runtime; }
	/// Reload OpenGL resources (after fullscreen toggle etc)
	void reloadGL() { runtime().reload_screen(); }

	/// Draw a loading progress indication
	void loading(rust::Str message, float progress);
	void flashSetting(rust::Str key);
	/// Create a new dialog message
	void dialog(std::string const& text);

	/// Show performous logo
	desktop::Banners& banners() noexcept { return *m_session->banners; }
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
