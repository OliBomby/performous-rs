#include "game/assets.hh"
#include "chartfixture.hh"
#include "game/configuration.hh"
#include "game/players.hh"
#include "game/song.hh"
#include "performous-core/src/catalog.rs.h"
#include "performous-core/src/animation.rs.h"
#include <chrono>
#include "game/unicode.hh"
#include "performous-core/src/encoding.rs.h"
#include "performous-core/src/game.rs.h"
#include "performous-core/src/browser.rs.h"
#include "performous-core/src/library.rs.h"
#include <algorithm>
#include <locale>
#include <gtest/gtest.h>

using namespace std::chrono_literals;

namespace {
	class SongCatalog: public testing::Test {
		Config original;
	protected:
		void SetUp() override {
			original.swap(config);
			auto& terms = config.live->setup_item("game/sorting_ignore");
			terms = settings::blank_item("string_list");
			terms.value.append(assets::bytes("The"));
		}
		void TearDown() override { original.swap(config); }

		SongPtr example() {
			auto song = std::make_shared<Song>(library::empty_chart(std::rand()));
			song->info.artist = "The Band";
			song->info.title = "Title";
			song->collate(assets::bytes("Band,The"), assets::bytes("Title"), {});
			return song;
		}
	};
}

TEST_F(SongCatalog, DuplicateIdsAndMatchingOrder) {
	auto items = catalog::song_index();
	EXPECT_EQ(items->add("The Band", "TITLE", false, true, 9, chartLocale()), 9u);
	EXPECT_EQ(items->add("Band,the", "Title", false, true, 2, chartLocale()), 2u);
	EXPECT_EQ(items->add("Other", "Track", false, true, 9, chartLocale()), 10u);
	EXPECT_EQ(items->add("Third", "Track", false, false, 0, chartLocale()), 11u);
	EXPECT_EQ(items->lookup(*example(), chartLocale()).id, 2u);
	EXPECT_EQ(items->label(9u), "Band,The - TITLE");
	EXPECT_TRUE(items->label(0u).empty());
	EXPECT_FALSE(items->live(2u));
}

TEST_F(SongCatalog, LiveSongAndBrokenStateSurviveRescan) {
	auto items = catalog::song_index();
	auto first = example();
	items->link(first, chartLocale());
	EXPECT_EQ(items->identify(first), 0u);
	items->set_broken(first, true);
	EXPECT_TRUE(first->is_broken());
	auto second = example();
	items->link(second, chartLocale());
	EXPECT_EQ(items->count(), 1u);
	EXPECT_EQ(items->live(0), second);
	EXPECT_TRUE(second->is_broken());
	EXPECT_THROW(items->identify(first), rust::Error);
	EXPECT_EQ(items->label(0u), "The Band - Title");
}

TEST_F(SongCatalog, SavedOrderAndLiveFlag) {
	auto items = catalog::song_index();
	items->add("Other", "Title", false, true, 14, chartLocale());
	items->add("The Band", "Title", false, true, 7, chartLocale());
	auto song = example();
	items->link(song, chartLocale());
	items->set_broken(song, true);
	saved::Records records;
	records.songs = items->saved_songs();
	auto decoded = saved::decode(records.xml());
	ASSERT_EQ(decoded.songs.size(), 2u);
	EXPECT_EQ(decoded.songs.at(0).id, 7u);
	auto loaded = catalog::song_index();
	loaded->restore({decoded.songs.data(), decoded.songs.size()}, chartLocale());
	auto replacement = example();
	loaded->link(replacement, chartLocale());
	EXPECT_TRUE(replacement->is_broken());
	EXPECT_EQ(loaded->identify(replacement), 7u);
	EXPECT_EQ(loaded->count(), 2u);
}

TEST_F(SongCatalog, CachedHeaderRestoresTracksAndRebuildsCollation) {
	library::Header header{};
	header.folder = "Music";
	header.filename = "Music/song.ini";
	header.info.title = "Title";
	header.info.artist = "The Band";
	header.by_artist = "Old index";
	header.status = 1;
	header.music[0] = "song.ogg";
	header.music[9] = "cymbal.ogg";
	header.keyboard = true;
	header.guitars = true;
	header.drums = true;
	header.dance = true;
	header.vocals = 2;
	header.has_bpm = true;
	header.bpm = 120.0;
	auto song = header.restore_chart(35, chartLocale());
	EXPECT_EQ(song.random_index, 35);
	EXPECT_EQ(song.status, library::LoadStatus::Header);
	EXPECT_EQ(song.cache_header().artist_only.size(), 8u);
	EXPECT_EQ(assets::path(song.music.backing_audio()), fs::path("song.ogg"));
	auto const& stems = song.music.stems;
	auto cymbals = std::find_if(stems.begin(), stems.end(), [](auto const& stem) {
		return std::string(stem.name) == "Drums cymbals";
	});
	ASSERT_NE(cymbals, stems.end());
	EXPECT_EQ(assets::path({cymbals->file.data(), cymbals->file.size()}), fs::path("cymbal.ogg"));
	EXPECT_TRUE(song.vocals.tracks.size() > 1);
	EXPECT_TRUE(song.band.has_guitars());
	EXPECT_TRUE(!song.dance.tracks.empty());
	EXPECT_TRUE(song.band.has("Drums"));
	EXPECT_TRUE(song.band.has("Keyboard"));
	auto copy = song.cache_header();
	EXPECT_DOUBLE_EQ(copy.bpm, 120.0);
	EXPECT_EQ(copy.vocals, 2u);
	EXPECT_EQ(std::string(copy.music[9]), "cymbal.ogg");
	EXPECT_EQ(copy.artist_only, "Band,The");
	EXPECT_EQ(copy.by_artist, "Band,The__Title__Music/song.ini");
}

TEST_F(SongCatalog, BrowserSnapshotKeepsReplacedSongsAliveUntilReleased) {
	auto store = library::store();
	auto first = example();
	std::weak_ptr<Song> old = first;
	store->publish(first);
	store->publish(first);
	first.reset();
	ASSERT_TRUE(store->changed());
	auto view = store->read_changes();
	ASSERT_EQ(view.size(), 2u);
	EXPECT_EQ(view.at(0).song, view.at(1).song);
	EXPECT_FALSE(store->changed());

	store->clear();
	auto replacement = example();
	replacement->info.title = "New";
	store->publish(replacement);
	auto exported = store->snapshot();
	ASSERT_EQ(exported.size(), 1u);
	EXPECT_EQ(exported.at(0).song, replacement);
	EXPECT_TRUE(store->changed());
	EXPECT_EQ(view.at(0).song->info.title, "Title");
	EXPECT_FALSE(old.expired());
	view.clear();
	EXPECT_TRUE(old.expired());
}

static std::pair<std::string, std::string> articleKeys(std::string const& artist, std::string const& title) {
	std::pair<std::string, std::string> keys;
	encoding::sort_keys(UnicodeUtil::codecs(), *config.live, assets::bytes(artist), assets::bytes(title), keys.first, keys.second);
	return keys;
}

TEST_F(SongCatalog, ChangingLocaleRebuildsTheArticleTableWithoutChangingTheWords) {
	struct Lowercase final: std::ctype<char> {
		char do_tolower(char c) const override {
			return c == 'Z' ? 't' : std::ctype<char>::do_tolower(c);
		}
	};
	struct RestoreLocale {
		std::locale original;
		~RestoreLocale() { std::locale::global(original); }
	};
	auto keys = [] { return articleKeys("Zhe Band", "THE Title"); };
	auto original = keys();
	EXPECT_EQ("Zhe Band", original.first);
	{
		RestoreLocale restore;
		std::locale::global(std::locale(restore.original, new Lowercase));
		auto changed = keys();
		EXPECT_EQ("Band,Zhe", changed.first);
		EXPECT_EQ("Title,THE", changed.second);
	}
	EXPECT_EQ(original, keys());
}

TEST_F(SongCatalog, ChangingIgnoredWordsReplacesThePreviousRules) {
	auto& terms = config.live->setup_item("game/sorting_ignore");
	auto keys = [] { return articleKeys("The Band", "LA Song"); };
	auto original = keys();
	EXPECT_EQ("Band,The", original.first);
	EXPECT_EQ("LA Song", original.second);
	terms.value.text.clear();
	terms.value.append(assets::bytes("La"));
	auto changed = keys();
	EXPECT_EQ("The Band", changed.first);
	EXPECT_EQ("Song,LA", changed.second);
	terms.value.text.clear();
	terms.value.append(assets::bytes("T.e"));
	terms.value.append(assets::bytes("L[Aa]"));
	auto expression = keys();
	EXPECT_EQ("Band,The", expression.first);
	EXPECT_EQ("Song,LA", expression.second);
	terms.value.text.clear();
	auto unchanged = keys();
	EXPECT_EQ("The Band", unchanged.first);
	EXPECT_EQ("LA Song", unchanged.second);
	terms.value.text.clear();
	terms.value.append(assets::bytes("The"));
	EXPECT_EQ(original, keys());
}

TEST_F(SongCatalog, OldSelectionCannotMarkReplacementBroken) {
	auto items = catalog::song_index();
	auto playing = example();
	items->link(playing, chartLocale());
	auto next = example();
	items->link(next, chartLocale());
	items->set_broken(playing, true);
	EXPECT_TRUE(playing->is_broken());
	EXPECT_FALSE(next->is_broken());
	saved::Records records;
	records.songs = items->saved_songs();
	ASSERT_EQ(records.songs.size(), 1u);
	EXPECT_FALSE(records.songs.at(0).broken);
	items->set_broken(next, true);
	saved::Records updated;
	updated.songs = items->saved_songs();
	EXPECT_TRUE(updated.songs.at(0).broken);
}

namespace {
	struct BrowserAccess final : browser::SongAccess, encoding::Search {
		BrowserAccess() {
			config.live->setup_item("songs/sort-order") = settings::blank_item("uint");
			config.live->setup_item("game/case-sorting") = settings::blank_item("bool");
			config.live->setup_item("game/difficulty") = settings::blank_item("uint");
		}
		rust::Box<library::Store> store = library::store();
		bool failSort = false;
		unsigned reloads = 0;
		settings::Registry const& settings() const noexcept override { ++settingsReads; return *config.live; }
		void reload() override { ++reloads; }
		library::Store const& library_store() const noexcept override { return *store; }
		std::string term;
		encoding::Search& matcher() noexcept override { return *this; }
		encoding::Codecs const& codecs() const noexcept override { return UnicodeUtil::codecs(); }
		void set_term(rust::Str text) override { term = std::string(text); }

		std::vector<std::string> queries;
		bool matches(rust::Slice<std::uint8_t const> text) override {
			queries.emplace_back(text.begin(), text.end());
			throw std::runtime_error("search failed");
		}
		mutable bool sensitive = false;
		void set_strength(bool caseSensitive) const override {
			sensitive = caseSensitive;
			if (failSort) throw std::runtime_error("sort failed");
		}
		rust::Box<highscores::Book> book = highscores::book({});
		highscores::Book const& score_book() const noexcept override { return *book; }
		mutable unsigned settingsReads = 0;
#if defined(_WIN32) && !defined(__MINGW32__)
		void sort_paths(rust::Slice<library::Live const>, rust::Slice<browser::Key>) const override {}
#endif
	};

	struct PreviewClock {
		std::chrono::nanoseconds elapsed{};
		PreviewClock() { animation::replay_time(0); }
		void advance(std::chrono::nanoseconds duration) {
			elapsed += duration;
			animation::replay_time(elapsed.count());
		}
		~PreviewClock() { animation::resume_time(); }
	};
}

TEST_F(SongCatalog, LibraryReleasesImageWorkerOnFailedStartup) {
	auto open = [&] {
		browser::open_library(*config.live, chartLocale(), profiles::resources(), UnicodeUtil::codecs(), {});
	};
	{
		auto display = textures::display_loader();
		try {
			open();
			FAIL() << "Second display loader started";
		} catch (rust::Error const& error) {
			EXPECT_STREQ(error.what(), "Texture Loader initialized twice. There can be only one.");
		}
	}
	// The fixture has no installed data paths. A failure after the worker
	// starts must still join it and let the next session take ownership.
	EXPECT_THROW(open(), rust::Error);
	EXPECT_NO_THROW(textures::display_loader());
}

TEST_F(SongCatalog, CollectionValidatesSongPathsBeforeLaunchingAScan) {
	auto index = catalog::song_index();
	auto& order = config.live->setup_item("songs/sort-order");
	order = settings::blank_item("uint");
	order.set_count(2);
	config.live->setup_item("paths/system-songs") = settings::blank_item("string_list");
	config.live->setup_item("paths/songs") = settings::blank_item("string");
	EXPECT_THROW(browser::collection(*config.live, *index, {}), rust::Error);
}

TEST_F(SongCatalog, SearchStripsOneSignatureAndPreservesTheEntireQuery) {
	BrowserAccess source;
	auto view = browser::new_browser(0);
	std::string name("a\0b", 3);
	std::string bom = "\xef\xbb\xbf";
	view->search(source, bom + name);
	EXPECT_EQ(source.term, name);
	view->search(source, bom + bom + name);
	EXPECT_EQ(source.term, bom + name);
}

TEST_F(SongCatalog, RefreshAndSearchKeepTheCurrentSongUntilASuccessfulReplacement) {
	BrowserAccess source;
	auto view = browser::new_browser(1);
	EXPECT_FALSE(view->selected());
	EXPECT_TRUE(view->rows().empty());
	auto first = example();
	auto second = example();
	source.store->publish(first);
	source.store->publish(second);
	view->refresh(source);
	view->navigate(1, false);
	ASSERT_EQ(view->selected(), second);

	// A failed ICU search falls back to a complete, fresh snapshot.
	source.store->clear();
	source.store->publish(second);
	source.store->publish(first);
	view->search(source, "title");
	view->search(source, "title");
	ASSERT_EQ(source.queries.size(), 1u);
	EXPECT_EQ(source.queries.front(), "Title\nThe Band\n\n\n<blank>");
	ASSERT_EQ(view->visible().size(), 2u);
	EXPECT_EQ(view->target(), 0u);
	EXPECT_EQ(view->selected(), second);
	view->sort_view(source, true);
	EXPECT_EQ(view->target(), 1u);
	EXPECT_EQ(view->selected(), second);

	source.store->clear();
	std::weak_ptr<Song> old = second;
	second.reset();
	source.failSort = true;
	EXPECT_THROW(view->refresh(source), rust::Error);
	EXPECT_THROW(view->sort_view(source, false), rust::Error);
	EXPECT_FALSE(old.expired());
	EXPECT_EQ(view->selected(), old.lock());
	source.failSort = false;
	view->refresh(source);
	EXPECT_TRUE(old.expired());
	EXPECT_FALSE(view->selected());
}

TEST_F(SongCatalog, PreviewDefersRefreshAndRestartsEqualFilesOnlyAtEnd) {
	PreviewClock clock;
	BrowserAccess source;
	auto view = browser::new_browser(1);
	auto picker = browser::screen();
	auto output = playback::output();
	auto first = example();
	auto second = example();
	for (auto const& song : {first, second}) {
		song->music.set_track("MAIN", assets::bytes("shared.ogg"));
		source.store->publish(song);
	}
	view->refresh(source);
	auto preview = [&] { return view->preview(*picker, source, *output); };
	clock.advance(299ms);
	EXPECT_FALSE(preview().replace);
	clock.advance(1ms);
	auto start = preview();
	ASSERT_TRUE(start.replace);
	EXPECT_EQ(start.song, first);
	EXPECT_FALSE(start.notes);
	view->navigate(1, false);
	EXPECT_FALSE(preview().replace);
	output->pause(true);
	clock.advance(800ms);
	EXPECT_FALSE(preview().replace);
	EXPECT_EQ(view->selected(), second);
	output->pause(false);
	auto restart = preview();
	EXPECT_TRUE(restart.replace);
	EXPECT_EQ(restart.song, first);
	source.store->clear();
	clock.advance(200ms);
	EXPECT_FALSE(preview().replace);
	EXPECT_TRUE(source.store->changed());
	clock.advance(300ms);
	auto silence = preview();
	EXPECT_TRUE(silence.replace);
	EXPECT_FALSE(silence.song);
	EXPECT_FALSE(source.store->changed());
	EXPECT_FALSE(preview().replace);
}

TEST_F(SongCatalog, RankingKeepsTimestampTiesAndUnknownSongsInSourceOrder) {
	BrowserAccess source;
	auto first = example();
	auto second = example();
	auto third = example();
	auto root = fs::temp_directory_path() /
		("performous_ranking_" + std::to_string(std::chrono::steady_clock::now().time_since_epoch().count()));
	ASSERT_TRUE(fs::create_directory(root));
	struct Cleanup {
		fs::path const& path;
		~Cleanup() { std::error_code ec; fs::remove_all(path, ec); }
	} cleanup{root};
	auto older = root / "older";
	auto newer = root / "newer";
	ASSERT_TRUE(fs::create_directory(older));
	ASSERT_TRUE(fs::create_directory(newer));
	fs::last_write_time(older, fs::last_write_time(newer) - 4s);
	setSource(*first, older);
	setSource(*second, newer);
	setSource(*third, newer);
	for (auto song: {first, second, third}) source.store->publish(song);
	auto view = browser::new_browser(static_cast<std::uint16_t>(browser::Order::FileTime));
	view->refresh(source);
	EXPECT_EQ(view->selected(), second);
	view->sort_view(source, true);
	EXPECT_EQ(view->selected(), second);
	EXPECT_EQ(view->target(), 2u);
	EXPECT_EQ(view->visible()[0], 0u);
	EXPECT_EQ(view->visible()[1], 2u);
	EXPECT_EQ(source.settingsReads, 0u);
	for (auto order: {browser::Order::MostSung, browser::Order::Score}) {
		auto ranks = browser::new_browser(static_cast<std::uint16_t>(order));
		ranks->refresh(source);
		ASSERT_EQ(ranks->visible().size(), 3u);
		EXPECT_EQ(ranks->selected(), first);
		EXPECT_EQ(ranks->visible()[1], 1u);
	}
	EXPECT_EQ(source.settingsReads, 2u);
}

TEST_F(SongCatalog, SortWritesTheOrderBeforeLookingUpCaseSensitivity) {
	BrowserAccess source;
	auto view = browser::new_browser(0);
	source.store->publish(example());
	view->refresh(source);
	config.live->setup_item("game/case-sorting") = settings::blank_item("uint");
	EXPECT_THROW(view->sort_specific(source, 1, false), rust::Error);
	EXPECT_EQ(config["songs/sort-order"].ui(), 1u);
	EXPECT_NO_THROW(view->sort_specific(source, 0, false));
	EXPECT_EQ(config["songs/sort-order"].ui(), 0u);
	config.live->setup_item("game/case-sorting") = settings::blank_item("bool");
	config.live->setup_item("game/case-sorting").set_flag(true);
	view->sort_specific(source, 1, false);
	EXPECT_TRUE(source.sensitive);
	config.live->setup_item("game/case-sorting").set_flag(false);
	view->sort_view(source, false);
	EXPECT_FALSE(source.sensitive);
}

TEST_F(SongCatalog, NavigationUsesLiveSelectionAndPersistsOnlyExplicitSortChanges) {
	BrowserAccess source;
	auto view = browser::new_browser(1);
	auto picker = browser::screen();
	auto first = example();
	auto second = example();
	source.store->publish(first);
	source.store->publish(second);
	view->refresh(source);
	using Button = input::NavButton;
	auto press = [&](Button button) {
		return view->control(*picker, source, button, input::NavMenu::NONE, true);
	};
	press(Button::END);
	EXPECT_EQ(view->selected(), second);
	desktop::ScreenInput key{};
	key.pressed = true;
	key.code = 43;
	EXPECT_TRUE(view->key_input(*picker, source, key));
	EXPECT_EQ(config["songs/sort-order"].ui(), 2u);
	EXPECT_EQ(view->selected(), second);
	key.code = 21;
	EXPECT_FALSE(view->key_input(*picker, source, key));
	EXPECT_EQ(source.reloads, 0u);
	key.modified = true;
	EXPECT_FALSE(view->key_input(*picker, source, key));
	EXPECT_EQ(source.reloads, 1u);
	key.code = 65;
	EXPECT_FALSE(view->key_input(*picker, source, key));
	EXPECT_EQ(view->kind(), 1u);
	EXPECT_TRUE(view->visible().empty());
	press(Button::CANCEL);
	EXPECT_EQ(view->kind(), 0u);
	EXPECT_EQ(view->visible().size(), 2u);
	EXPECT_EQ(press(Button::START).action, browser::Action::Play);
	EXPECT_EQ(config["songs/sort-order"].ui(), 2u);
}

TEST_F(SongCatalog, RestoredUnicodeKeysUseWholeFieldsAndLowestMatchingId) {
	auto items = catalog::song_index();
	saved::Records rows;
	rows.songs.push_back({19, "The É__cho", "AB__C", false});
	rows.songs.push_back({3, "É__CHO,THE", "ab__c", true});
	rows.songs.push_back({3, "É__CHO,THE", "ab__d", false});
	items->restore({rows.songs.data(), rows.songs.size()}, chartLocale());
	auto song = example();
	song->info.artist = "The é__cho";
	song->info.title = "AB__c";
	song->collate(assets::bytes("é__cho,The"), assets::bytes("AB__c"), assets::bytes("test.txt"));
	ASSERT_EQ(items->lookup(*song, chartLocale()).id, 3u);
	items->link(song, chartLocale());
	EXPECT_EQ(items->identify(song), 3u);
	EXPECT_TRUE(song->is_broken());
	EXPECT_EQ(items->label(20u), "É__CHO,THE - ab__d");
	EXPECT_EQ(items->count(), 3u);
}

namespace {
	struct PickerControls final : browser::Controls {
		rust::Box<playlist::Queue> queued = playlist::new_queue();
		rust::Box<playlist::NowPlaying> selected = playlist::now_playing();
		mutable unsigned settingsReads = 0;
		unsigned starts = 0, errors = 0, saves = 0;
		std::string screen;
		bool showLogo = false;
		playlist::Queue const& queue() const noexcept override { return *queued; }
		void notice(rust::Str message) override {
			EXPECT_EQ(std::string(message), "Song load status is error. Please check what's wrong with it.");
			++errors;
		}
		bool has_stage() const override { return true; }
		playlist::NowPlaying& playing() noexcept override {
			++starts;
			return *selected;
		}
		void activate(rust::Str name) override { screen = std::string(name); }
		void save_config(bool system) override { EXPECT_FALSE(system); ++saves; }
		void logo(bool show) override { showLogo = show; }
		void load_notes(SongPtr const&) override { FAIL() << "Unexpected notes"; }
		settings::Registry const& settings() const noexcept override { ++settingsReads; return *config.live; }
		notegraph::Painter const& painter() const override { throw std::logic_error("Unexpected preview artwork"); }
	};
}

TEST_F(SongCatalog, BrowserChecksNormalPlayButAppendsDirectlyFromThePlaylistMenu) {
	BrowserAccess source;
	PickerControls host;
	auto view = browser::new_browser(1);
	auto picker = browser::screen();
	auto output = playback::output();
	auto song = example();
	source.store->publish(song);
	view->refresh(source);
	browser::Labels labels{};
	labels.playlist[0] = "Play queue";
	picker->enter(std::move(labels));
	using Button = input::NavButton;
	using Menu = input::NavMenu;
	auto press = [&](Button button, Menu menu = Menu::NONE) {
		view->dispatch(*picker, source, host, *output, button, menu);
	};
	press(Button::PAUSE);
	EXPECT_TRUE(output->paused());
	press(Button::PAUSE);
	EXPECT_FALSE(output->paused());
	press(Button::NONE, Menu::B_NEXT);
	press(Button::START);
	ASSERT_EQ(host.queued->size(), 1u);
	EXPECT_EQ(host.queued->snapshot()->items[0].song, song);
	EXPECT_EQ(host.starts, 0u);
	song->status = library::LoadStatus::ParserError;
	press(Button::START);
	EXPECT_EQ(host.errors, 1u);
	EXPECT_EQ(host.starts, 1u);
	EXPECT_EQ(host.selected->stage_song(), song);
	EXPECT_FALSE(host.selected->score_song());
	host.selected->begin_entry();
	EXPECT_EQ(host.screen, "Sing");
	EXPECT_TRUE(host.queued->empty());
	host.screen.clear();
	auto earlier = example();
	host.queued->push(earlier);
	press(Button::NONE, Menu::B_NEXT);
	press(Button::START);
	press(Button::START);
	EXPECT_EQ(host.errors, 1u);
	EXPECT_EQ(host.starts, 2u);
	EXPECT_EQ(host.screen, "Sing");
	EXPECT_EQ(host.selected->stage_song(), earlier);
	EXPECT_EQ(host.selected->score_song(), song);
	ASSERT_EQ(host.queued->size(), 1u);
	EXPECT_EQ(host.queued->snapshot()->items[0].song, song);
	press(Button::NONE, Menu::B_PREV);
	press(Button::NONE, Menu::A_NEXT);
	EXPECT_EQ(host.saves, 1u);
}

TEST_F(SongCatalog, BrowserRetainsPreviewUntilIdleAndReleasesItOnLibraryClear) {
	PreviewClock clock;
	BrowserAccess source;
	PickerControls host;
	auto view = browser::new_browser(1);
	auto picker = browser::screen();
	auto output = playback::output();
	auto previous = example();
	std::weak_ptr<Song> preview = previous;
	previous->music.set_track("MAIN", assets::bytes("old.ogg"));
	picker->select_preview(browser::Preview::Restart, previous->music);
	config.live->setup_item("audio/suppress_center_channel") = settings::blank_item("bool");
	auto art = browser::browser_art();
	art->replace_preview(std::move(previous));
	auto update = [&] { view->update_player(*picker, source, host, *output, *art); };
	clock.advance(299ms);
	update();
	EXPECT_TRUE(host.showLogo);
	EXPECT_FALSE(preview.expired());
	EXPECT_EQ(host.settingsReads, 0u);
	clock.advance(1ms);
	update();
	EXPECT_TRUE(preview.expired());
	EXPECT_EQ(host.settingsReads, 1u);
	update();
	EXPECT_EQ(host.settingsReads, 1u);
}

TEST_F(SongCatalog, BrowserCloseReleasesThePlayingSongAndForgetsItsFiles) {
	auto picker = browser::screen();
	auto art = browser::browser_art();
	auto song = example();
	std::weak_ptr<Song> preview = song;
	song->music.set_track("MAIN", assets::bytes("old.ogg"));
	picker->select_preview(browser::Preview::Restart, song->music);
	art->replace_preview(std::move(song));
	EXPECT_FALSE(preview.expired());
	art->close(*picker);
	EXPECT_TRUE(preview.expired());
	EXPECT_TRUE(picker->playing().stems.empty());
}
