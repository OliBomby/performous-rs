#include "game.hh"

#include "audio.hh"
#include "configuration.hh"
#include "assets.hh"
#include "unicode.hh"
#include "rust/cxx.h"

Game::Game(Window& window):
  m_window(window),
  m_session(desktop::open_session(
      {portaudio::apis(), configLabels(), *config.live},
      UnicodeUtil::codecs(), input::ports(), TextRenderer{})) {}

void Game::loading(rust::Str message, float progress) {
	banners().load_message(message, progress);
	m_window.render(*this, desktop::Layer::Loading);
}

void Game::flashSetting(rust::Str key) {
	banners().flash_option(*config.live, key, configLabels());
}

void Game::dialog(std::string const& text) {
	banners().open_dialog(TextRenderer{}, assets::bytes(text));
}

Game::~Game() {
	runtime().close_screen();
}
