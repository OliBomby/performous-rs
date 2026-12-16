#include "game.hh"

#include "audio.hh"
#include "configuration.hh"
#include "rust/cxx.h"

Game::Game(Window& window, rust::Slice<std::uint8_t const> songlist):
  m_window(window),
  m_session(desktop::open_session(
      {portaudio::apis(), configLabels(), *config.live},
      window, songlist, input::ports(), TextRenderer{})),
  m_songs(*m_session->library) {}

Game::~Game() {
	runtime().close_screen();
}
