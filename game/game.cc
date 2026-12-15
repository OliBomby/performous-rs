#include "game.hh"

#include "audio.hh"
#include "configuration.hh"
#include "unicode.hh"
#include "rust/cxx.h"

Game::Game(Window& window):
  m_window(window),
  m_session(desktop::open_session(
      {portaudio::apis(), configLabels(), *config.live},
      UnicodeUtil::codecs(), input::ports(), TextRenderer{})) {}

Game::~Game() {
	runtime().close_screen();
}
