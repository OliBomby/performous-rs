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
	Game(rust::Box<playlist::Queue> queue, rust::Box<browser::Library> library):
	    m_library(std::move(library)), m_queue(std::move(queue)) {}
	browser::Library& library() noexcept { return *m_library; }
	browser::Library const& library() const noexcept { return *m_library; }
	playlist::Queue const& getCurrentPlayList() const { return *m_queue; }
#ifdef USE_WEBSERVER
	void notificationFromWebserver(std::string message) { m_webserverMessage = message; }
	std::string subscribeWebserverMessages() { return m_webserverMessage; }
#endif

private:
	// Release queued song references before stopping the artwork worker.
	rust::Box<browser::Library> m_library;
	rust::Box<playlist::Queue> m_queue;
#ifdef USE_WEBSERVER
	std::string m_webserverMessage = "Trying to connect to webserver";
#endif
};
