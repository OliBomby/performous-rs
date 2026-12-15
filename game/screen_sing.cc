#include "screen_sing.hh"

#include "game.hh"
#include "performous-core/src/sing.rs.h"
#include "graphic/text_renderer.hh"
#include "song.hh"
#include "assets.hh"
#include "performous-core/src/scores.rs.h"
#include "fs.hh"
#include "config.hh"
#include "i18n.hh"
#include "menu.hh"
#include "util.hh"
#include "webcam.hh"
#include "songs.hh"

#include <stdexcept>
#include <utility>

#if 0 // Translation keys selected by the Rust results panel.
_("Perfect") _("Excellent") _("Great") _("Good") _("OK")
_("No player!") _("Hit singer") _("Lead singer") _("Maniac") _("Hoofer")
_("Virtuoso") _("Rocker") _("Rising star") _("Amateur") _("Loser") _("Tone deaf")
#endif

#if 0 // Translation keys selected by the Rust singing screen.
_("Initializing webcam...") _("Loading video...") _("Loading song...")
_("Loading menu...") _("Loading complete") _("Song contains broken tracks!")
_("Instrumental") _("Start") _("Start performing") _("Quit") _("Exit to song browser")
_("Duet mode") _("Normal mode") _("Switch between duet and regular singing mode")
_("Change vocal track") _("Resume") _("Back to performing!") _("Restart")
_("Start the song\nfrom the beginning") _("Skip") _("Skip current song") _("Abort")
_("Exit to song browser and mark song broken") _("   ENTER to skip instrumental break")
_("   Autoplay enabled") _("   Remember to wait for grading!")
_("   Prepare for the next song!") _("   Choose your next song!")
_("Press UP to join dance!") _("Step UP to join!") _("Press 1 to join guitar!")
_("Press GREEN to join!") _("Press SPACE to join drums!") _("KICK to join!")
#endif

struct ScreenSing final: sing::StageHost {
	Game& game;
	devices::Session& m_audio;
	highscores::Store& m_database;
	assets::Backgrounds& m_backgrounds;
	TextRenderer text;

	ScreenSing(Game& owner, highscores::Store& database, assets::Backgrounds& images):
	  game(owner), m_audio(owner.getAudio()), m_database(database), m_backgrounds(images) {}

	SongPtr const& song() const noexcept { return game.playing().stage_song(); }
	settings::Registry const& settings() const noexcept override { return *config.live; }

	sing::StageResources resources() noexcept override {
		return {text, *song(), m_audio, m_database, game.getCurrentPlayList(), game.banners(), configLabels()};
	}
	sing::StageCanvas canvas() noexcept override {
		return {text, game.getWindow(), chart(), m_backgrounds, m_audio, m_database};
	}
	sing::VocalScoring scoring() noexcept override { return {m_database.singers(), song()->vocals}; }
	sing::TimerInputs timer_inputs() const noexcept override {
		return {chart(), output(), settings(), m_audio.inputs().count()};
	}
	library::Chart const& chart() const noexcept override { return *song(); }
	playback::Output const& output() const noexcept override { return m_audio.output(); }
	void progress(rust::Str message, float value) override { game.loading(message, value); }
	bool camera_enabled() const noexcept override { return Webcam::enabled(); }
	sing::ChartLoad chart_load() noexcept override { return {*song(), chartLocale()}; }
	desktop::Desktop const& views() const noexcept override { return game.runtime(); }
	sing::MixInputs mix_inputs() noexcept override { return {*song(), output()}; }
	input::Router& router() noexcept override { return game.controllers().router(); }
	notegraph::Painter const& painter() const noexcept override { return text; }
	sing::BandCanvas band_canvas() override {
		return {game.getWindow(), {text, output(), chart(), chartLocale(), game.runtime(), game.banners(), VERSION}};
	}
	profiles::SongScores song_scores() noexcept override {
		return {m_database, game.playing(), chartLocale(), settings()};
	}
	playlist::NowPlaying& playing() noexcept override { return game.playing(); }
};

std::unique_ptr<sing::StageHost> makeStage(Game& game, highscores::Store& database, assets::Backgrounds& images) {
	return std::make_unique<ScreenSing>(game, database, images);
}
