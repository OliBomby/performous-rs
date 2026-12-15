#include "menu.hh"
#include "assets.hh"
#include "players.hh"
#include "audio.hh"
#include "controllers.hh"
#include "performous-core/src/scores.rs.h"
#include "game.hh"
#include "i18n.hh"
#include "opengl_text.hh"
#include "songs.hh"
#include "performous-core/src/browser.rs.h"
#include "webcam.hh"
#include "performous-core/src/playlist.rs.h"
#include <SDL_timer.h>

#if 0 // Translation keys used in the Rust panels
_("Settings saved as system defaults.") _("Settings saved.")
_("Song load status is error. Please check what's wrong with it.")
_("No audio devices found!")
_("It seems you have some manual configurations\nincompatible with this user interface.\nSaving these settings will override\nall existing audio device configuration.\nYour other options changes will be saved too.")
_("Some devices failed to open!")
_("Perform") _("Start performing!")
_("Practice") _("Check your skills or test the microphones.")
_("Configure") _("Configure audio and game options.")
_("Quit") _("Leave the game.")
_("Ctrl + S to save, Ctrl + R to reset defaults")
_("No playback devices could be used.\n") _("\nPlease configure some before playing.")
_("Use arrow keys to configure. Hit Enter/Start to save and test or Esc/Select to cancel. Ctrl + R to reset defaults")
_("For advanced device configuration, use command line parameter --audio (use --audiohelp for details).")
_("Hide hidden folders") _("Show hidden folders")
_("Add this folder") _("Add current folder to song folders")
_("Remove this folder") _("Remove current folder from song folders")
_("..") _("Go to parent folder") _("Open folder")
_("No Players found!") _("Enter a name to create a new player.")
_("Press enter to create player!") _("No players worth mentioning!")
_("Change player with arrow keys.") _("Name:")
_("Type text to filter or create a new player.") _("Search Text:")
#endif

#if 0 // Translation keys selected by the Rust playlist.
_("Continue") _("Continue playing")
_("Add songs") _("Open the song browser to add more songs")
_("Shuffle") _("Randomize the order of the playlist")
_("Clear and exit") _("Remove all the songs from the list")
_("Start the song already!")
_("Play first") _("Ignore the playlist's order and play this song first")
_("Remove") _("Remove this song from the list")
_("Move up") _("Move this song up the list")
_("Move down") _("Move this song down the list")
_("Back") _("Back to playlist viewer")
_("View more options")
_("Initializing webcam...") _("Loading song timestamps...")
#endif

#if 0 // Translation keys selected by the Rust song browser.
_("Sorry, no songs match the search!") _("Sorry, no songs match the filter!")
_("No songs found!") _("Visit performous.org for free songs")
_("<type in to search>") _("songs") _("options") _("sort order: ") _("type filter: ")
_("hiscores") _("jukebox mode") _("start a playlist with this song!") _("open the playlist menu")
_("show all songs") _("has dance") _("has vocals") _("has duet") _("has guitar")
_("drums or keytar") _("full band")
_("random order") _("sorted by song") _("sorted by artist") _("sorted by edition")
_("sorted by genre") _("sorted by path") _("sorted by language") _("sorted by score")
_("sort by most sung") _("sort by file time") _("sorted by creator")
_("Play") _("Shuffle") _("View playlist") _("Clear playlist") _("Back")
#endif

class ScreenPanels final: public menus::PanelHost, private menus::Preferences,
                          private profiles::EntryHost, private playlist::ScreenHost,
                          private browser::PickerHost, private browser::Controls {
	Game& game;
	Songs& songs;
	inline static TextRenderer const renderer{};
	std::unique_ptr<browser::SongAccess> access;
	menus::PanelSetup panel_setup() noexcept override {
		return {*this, renderer, portaudio::apis(), configLabels()};
	}
	menus::PanelFrame panel_frame() noexcept override {
		return {*this, renderer, game.getWindow(), songs.backgrounds()};
	}

	menus::Preferences& options() noexcept override { return *this; }
	settings::Labels const& labels() const noexcept override { return configLabels(); }
	std::unique_ptr<settings::LocaleHost> catalog() override { return i18n::catalog(); }
	void reset_shaders() override { game.getWindow().resetShaders(); }
	void save_config(bool system) override { writeConfig(game, system); }
	void flash(rust::Str key) override { game.banners().notice(assets::bytes(_(std::string(key)))); }
	void finish() override { game.runtime().finish(); }
	devices::Session& audio_mut() noexcept override { return game.getAudio(); }
	menus::PracticeAccess practice_access() noexcept override {
		return {game.runtime(), game.controllers().router(), game.getAudio()};
	}
	void rescan() override { songs.reload(); }
	desktop::Banners& banners() noexcept override { return game.banners(); }
	devices::Session const& audio() const noexcept override { return game.getAudio(); }
	std::uint32_t ticks() const noexcept override { return SDL_GetTicks(); }
	rust::Vec<std::uint8_t> status_text() override {
		rust::Vec<std::uint8_t> bytes;
#ifdef USE_WEBSERVER
		auto message = game.subscribeWebserverMessages();
		auto text = std::string(_("Webserver active!\n connect to this computer\nusing: ")) + message;
		bytes.reserve(text.size());
		for (auto ch : text) bytes.push_back(ch);
#endif
		return bytes;
	}

	browser::PickerHost& picker_host() noexcept override { return *this; }
	browser::PickerFrame browse() override {
		if (!access) access = songs.makeAccess();
		return {songs.editable(), *access, *this, game.getAudio(), chartLocale(), profiles::resources()};
	}
	notegraph::Painter const& painter() const noexcept override { return renderer; }
	void notice(rust::Str message) override { game.dialog(_(std::string(message))); }
	void logo(bool show) override { game.banners().show_logo(show); }
	void load_notes(SongPtr const& song) override {
		if (!song) throw std::logic_error("No song to load");
		song->load_song(chartLocale(), library::LoadPass::Notes, true);
	}

	playlist::ScreenHost& playlist_host() noexcept override { return *this; }
	playlist::Queue const& queue() const noexcept override { return game.getCurrentPlayList(); }
	void progress(rust::Str message, float value) override { game.loading(_(std::string(message)), value); }
	bool camera_enabled() const noexcept override { return Webcam::enabled(); }
	void update(playlist::Art& art, playlist::ArtUpdate change) override { art.apply(change, renderer); }
	settings::Registry const& settings() const noexcept override { return *config.live; }
	double duration(SongPtr const& song) const override { return song->duration_seconds(); }
	rust::String translate(rust::Str key) const override { return _(std::string(key)); }
	bool has_stage() const override { return game.runtime().has_stage(); }
	browser::Browser const& reset_filter() override {
		songs.setFilter("");
		return songs.view();
	}
	playlist::NowPlaying& playing() noexcept override { return game.playing(); }

	profiles::EntryHost& entry_host() noexcept override { return *this; }
	profiles::EntryFrame entry_frame() override {
		auto const& song = game.playing().score_song();
		if (!song) throw std::logic_error("Missing song for player selection");
		return {songs.database(), profiles::resources(), song->vocals, game.getAudio()};
	}
	profiles::SongScores song_scores() noexcept override {
		return {songs.database(), game.playing(), chartLocale(), *config.live};
	}
	void activate(rust::Str name) override { game.activateScreen(name); }

	void pause() override { game.getAudio().toggle_pause(); }

public:
	ScreenPanels(Game& owner, Songs& library): game(owner), songs(library) {}
};

std::unique_ptr<menus::PanelHost> makePanels(Game& game, Songs& songs) {
	return std::make_unique<ScreenPanels>(game, songs);
}
