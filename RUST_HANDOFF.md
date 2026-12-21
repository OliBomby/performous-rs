# Performous Rust port handoff

Continue in the existing checkout at `/workspaces/performous` on
`rust-rewrite-2`. The user authorized incremental commits here. Keep the
local commits already made on this branch. The original
C++ comparison point is `d7ed6e21`. Read [PORTING.md](PORTING.md) for the
feature inventory, original measurements and known differences. Update it
as work advances. The user removed the six-hour reminder. Leave it off.

## User's requested outcome

Port the **entire native C++ project** to Rust. The web frontend may stay
web. Keep every feature, shape, position, color, animation, sound, input
and behavior identical. Only minor antialiasing differences are acceptable.
Match or beat the original's performance during actions as well as steady
play. Prefer safe Rust throughout. Song loading, playback and shutdown
must be stable. Deliver playable Linux, Windows and macOS builds. Continue
through implementation and verification. Keep the work focused on the
game port and avoid cybersecurity work per the user's explicit direction.

## Where to resume

Rust owns desktop startup, the session, rendering, audio, video and
shutdown. Standard 64-bit Linux, Windows and macOS games no longer build
CXX. Little-endian 32-bit Linux and Windows also use Rust for
ordering. Both MSVC and MinGW i686 desktop modules passed cargo check.
The MinGW i686 test executable linked without C++. No 32-bit Windows
desktop was linked or run.
The final .cc file in game was only gettext data. Keep Rust labels in
game/translation_keys.h for Poedit. It is never compiled into the game.
CMake saves separate game and scripted comparison archives under
cargo/game and cargo/testing, even with BUILD_TESTS=ON. Only tests and
optional compatibility builds need C++. The compatibility paths cover other standard libraries and ABIs.
Cross-platform verification is still outstanding.
Prioritize removing C++ dependencies and preserving correctness. Defer
discretionary performance work until the migration is complete. Focus
checks on changed behavior and build Windows packages less frequently.

The preview detector now uses the safe aubio binding and the existing
CMake library. Pango layouts, Cairo glyph painting and Pango font map
selection use pangocairo in Rust. Rust also owns the Fontconfig database
and registers the bundled fonts directly. JPEG decoding now uses libjpeg-turbo-rs. WebP calls
the installed library from Rust. SVG artwork uses Rust on librsvg 2.52+
and uses src/textures/legacy_svg.rs for older libraries.
The Windows ZIP includes these changes and the Rust label provider.

Since the a6eb86ede package, Rust owns Unix stderr capture, the exit hook, CRT
calendar access, live SDL joystick labels, PortMidi streams and retail
PortAudio discovery. Windows now uses Rust for console attachment,
roaming directory lookup and ISO locale fallback. Rust also owns Windows console output, CRT file stream setup
and the guard for native stderr redirection. Scripted tests supply their own audio catalogs. Rust now owns the PortAudio streams and callbacks.
cmake/portaudio.c lends the buffers as safer-ffi slices. The Windows ZIP
includes the stream migration.
The Windows package includes discovery and the ICU port below.

Rust owns ICU locale ID preparation, text converters, case mapping
and comparisons. Rust publishes both collation orders together and
owns search iterators and export keys in src/collation. The desktop
does not need C++ chart, locale or codec hosts. The remaining scripted
chart and search interfaces are in testing. The MSVC folder comparator
and parent-folder logic are in src/platform/paths.rs. The filesystem byte conversions are in src/platform/msvc.rs.
MSYS2 CLANG64 now selects libc++ in cmake/Modules/PerformousLibcxx.cmake.
Its folder and network media paths differ from GNU MinGW's. Both
rule sets ran in Windows core tests under Wine.

Rust reads macOS bundle resources and the first AppleLanguages entry
through Core Foundation. The process environment writes remain native.
Both Apple architectures passed a desktop Rust type check with CXX
disabled, using Linux media headers for preprocessing. The complete app
still needs an Apple SDK and a real macOS run.

The C++ SDL window adapter is removed. src/display/gl.rs owns GL
surface operations. cmake/epoxy.c only reads the current libepoxy
function pointers and is linked through performous_core. src/shader/driver.rs now owns the GL calls for shader compilation,
linking and vertex layout. Only scripted checks use testing/shaderhost.hh.
Rust now submits all draws and texture transfers in src/graph/painter.rs
and src/textures/driver.rs. No C++ GL renderer remains.
The Windows package includes these display changes.

Rust owns camera registration and selection as well as MPEG-1 recording
in src/av. The recorder shares FFmpeg field accessors in cmake/av.c.
The C++ webcam adapter is gone.
Rust now drives FFmpeg input, decoding, conversion and resampling from
src/av/decoder.rs. The C++ codec is removed. testing/codec.hh is the
scripted fault interface only. The Windows ZIP includes this change.

The 64-bit GNU Linux retail build now links without a direct C++ runtime
dependency. The plain Rust data definitions use crates/shared-types.
The scripted exception and console fixtures live under testing. The Rust
entry handles panic reporting, Windows CRT setup and macOS bundle settings.

Since the cache changes below, Rust owns stereo attachment storage
(20a765202), recording decisions (095527f7a), overlapping track commands
(6a050f8cc), more controller filters (12ffa5224), concurrent save names
(fc5bf3e17), and video cancellation through shutdown (1775bbb3d,
18eada161). The desktop and tests use Rust for translated counts and
dates (0cbb5fb60, 5ee0e3689) and GNU message catalogs (52cb2e097).
The desktop no longer needs fmt, Boost or CompactEncDet. The unhinted
chart detector lives in src/encoding/detector.rs. The desktop uses ICU's
C interface for legacy conversion, collation and case mapping. Rust owns
text buffers and the locale snapshot. Only tests use the ICU C++ API. Numeric punctuation and
article classification use Rust (1e4e8cb12). Custom article and device
expressions use the Rust matcher (1d5c590c6). Compile with native-tests
to include C++ references for comparison.

Mixer, MIDI, dance, artist and playlist ordering use target-specific
Rust algorithms on current GNU, MSVC and libc++ desktops. Only native
comparison and compatibility builds probe cmake/stdlib.cpp. Keep the Cargo reference tests
and the compatibility paths for other standard libraries and ABIs.

The current webcam uses Rust with FFmpeg libavdevice in place of
OpenCV. The Linux native tests exercise generated frames and MPEG-1
recording. Check device negotiation and shutdown on real hardware.
The Windows package includes libavdevice and no longer ships OpenCV.

Rust clips offscreen dance and instrument
beats (db0fe8414, 01ead2948), preserves companion media selection and
warnings (e991961c2), and cancels in-progress cache I/O (d38601ac0).
Cache saves handle stale temporary files (3fd81c81d). Header writes
stream keys in native order (b631ac8c8) and reads use fixed field slots.
Rust now manages macOS bundle environment values (ced922d77), glyph
paths on borrowed Cairo canvases (9e6d38366) and both FFmpeg channel
layouts (e859a320e).

In the latest Windows build Rust cancels FFmpeg discovery and packet reads
when switching songs (f17cf768c), stops all stems before joining them
(4e7228bb5) and closes audio devices in order (af7beeda5). Rust drives
stereo drawing, texture uploads and JPEG row batches (b4a94bed8,
dc07ad454, c03eff8f1). Pitch cursors avoid rescanning long charts
(014f04a57). See the end of PORTING.md for focused comparisons.

The package also includes page-based audio seeks
(7bea5dd49) and sparse tempo snapshots (227cccb83). The Linux buffer
reset benchmark fell from 118 to 0.41 microseconds per stem.
Rust resolves MinGW media
paths and folder navigation (2aa602825, 5eda20e6b, 9bf89a581). The loader
copies shared rows outside the write lock (cb0e2662f). Standalone Cargo
tests leave out desktop-only bridges (767fd4c03). Stereo ramps use fixed
pairs (8e17f6ea8) and the article matcher covers counted groups (be364866b).
The Rust entry now receives CMake metadata directly (ce1bff124).
Rust sequences FFmpeg input opening and stream discovery (47ce940b1)
and matches variable-length song articles (b88e6fb0b). Microphones
have independent score textures, and silent duet parts keep score text
buffers for reuse (c37735597, 628a939bf).
The Rust launcher passes the title and audio probe to the session. SDL
receives only graphics drivers (d75d6f5d4). Desktop playback and mic
handles stay in Rust (d8e848ed0). A steady single backing track mixes
directly into the output buffer (bd9769dc7). Each singer retains the
textures for their current and next lines (4197f4be4), and idle display
updates skip the decoder lock (a44b94a10). The scanner and live folder
picker use Rust records (0882ac31f). Companion file filtering runs before
sorting (8a7b52acd).
Rust selects the packet stream (bf157f1f4), owns menus, playlists and
scripted controller input (f94635060) and matches libc++ mixer order
(9a4208dc1). Log labels and controller messages moved to Rust
(52f0e6a54, 4f5551c85). Chart text handles more legacy encodings and
article patterns directly (be0f98697, ca61c5990).
Start by checking the branch and working tree, then continue implementing.
Each screen action borrows one Rust panel host. It renders the display,
including nested loading frames, and borrows the browser under the frame
lock. Scripted launch fixtures have no live panels.
The launcher holds the session through fatal diagnostics so a failed
sample load cannot save an incomplete database (ae823a2a6). The session
starts SDL directly after opening the library and registering fonts.
Instrument fills and flames use batched drawing (da1d45703). Song search,
preview and score display share the chart locale (e87cd6a59). Rust
shuffles playlists and backgrounds (3d55737ff), mixes effects directly
(f82d25e20), optimizes steady song volume (5c0ed759f) and prepares mix
buffers during preload (d6ca5943f).
The launcher owns game::session::Live. Its Rust frame driver handles
input, screen transitions and SDL operations directly. The scripted
driver is confined to tests and embedded hosts. Keep Live's screens
and performance before the queue and library. Keep the SDL system
after them so the GL context survives the artwork queue. Only the
catalog, progress and playlist are shared with the optional list reader.
Take the frame lock before the catalog mutex and release both before
joining that reader. The scanner owns neither the UI nor the scorebook.
The shared queue drops before the library. Screen actions borrow the
browser only under its existing lock during the main loop. The joystick
diagnostic owns an SDL system directly with the same shader setup.
The production launcher uses a Rust host. Only scripted and embedded
launches accept cli::Application. The desktop holds the Windows console
through command-line parsing and teardown. Keep the Rust logger alive
after the game drops and terminate PortAudio after logging. The native
exception hook and Rust startup errors share one termination path.
The standalone Windows CLI tests link without live desktop adapters.
As of 59565e031 the
Songs wrapper only serves other list consumers. Rust handles catalog
indexing, sort buffers, paired drawing transforms, nested OpenGL labels,
direct text rasterization and controller startup. The decoder owns the
packet and resampling retry decisions (8f4f6cf8a, e2987799f).
The frame loop keeps FPS and display bindings, and the renderer submits
glyphs, dance batches and strips from Rust. Direct texture uploads borrow
the target while queued covers retain weak handles. The Rust worker
reuses a buffered file for raster covers and borrows each JPEG reader's
compressed input. Media workers keep native paths alive for FFmpeg.
Rust owns each texture, including stereo attachments, and shares glyphs
and covers. Each label keeps its compiled font, ink and family name.
Rust keeps drawing state inside the SDL system and reads desktop
settings directly for input, audio, launch and catalog operations.
Only Rust accesses controller state. The desktop entry and native fixtures use different
configuration sources. Configure BUILD_TESTS=OFF for a retail build.
For remaining compatibility code see cmake/compat, src/platform and build.rs.
The historical entries below describe individual steps. Later steps
supersede earlier boundaries.

* `5c326778` moved the decoder threads to Rust. The current reader
  constructs and destroys each codec on its worker. See the startup and
  shutdown tests in `testing/decoderreadertest.cc`. The desktop links the
  FFmpeg C libraries through CMake. Cargo alone builds the core without FFmpeg.
* `7aee9fa8` and `02dbd218` cover song timing, previews, duet selection,
  instrument and stage presentation and the browser high-score panel.
* `89852a2b` stores the library, reload state, cache index and snapshots
  in Rust. The loader still runs on a native thread and publishes native
  song objects. Keep the list and browser lock order intact.
* `ea0e5204`, `db0125ae`, `2d95d8a1`, `a35fc147` and `16db6822` cover
  search, translated prompts, path sorting, playlist options and timer,
  notification animation and folder selection. The reference returns
  the cover target directly because its easing song count stays zero.

* `698b5a14` creates the native codec on its reader thread and
  `3eb6fd4c` moves owned RGB rasters and upload fades to Rust.
  `07acb2fa` makes Ninja recheck C++ objects when Rust headers change.
* `c1b72758` moves preview timers and cover brightness to Rust.
  `6ea65c29` builds the main and settings menu pages in Rust.
  `d9bf573e` optimizes the sort implementations. `eb1dc10a` moves the
  vocal setup and pause menus to `src/sing/menu.rs`. Keep navigation and
  cursor changes together in Rust. The desktop duet replay exposed a
  mismatch when the host passed the command back to Rust to move the cursor.

* `daf68930` moves the browser playlist popup and removes native menu
  callbacks from the path picker and playlist viewer. The Rust instrument
  panel in `1544e133` replaces the last native Menu instances.
  Keep the replay generation patch in sync with instrument and stage changes.
* In `fa813a9a` Rust owns live scalar values, both defaults, enum
  names and option selection. The C++ adapter still exposes mutable typed
  references and UI descriptions. Live strings moved in `42fa88f6`.

* `467d077a` snapshots both song folder lists before starting the loader.
  `685f84d8` prepares literal articles for sorting in Rust. Keep the
  ECMAScript fallback for custom expressions. In `4ac8826c` the audio ring wakes
  a producer only when a read crosses below half capacity or requests
  a seek. Stop also wakes the decoder at EOF.

* `89a74100` selects the macOS targets for Cargo and merges universal
  archives. In `08233cde` the Rust desktop owns each native screen with
  its registered name. Lookup returns a borrowed view for callbacks.

* `e85699cf` moves profiler checkpoints and reporting to Rust. In `8c086db1`
  song tempos and beat arrays move to `song.timeline` alongside section and
  preview data. Keep the tempo conversion through f32 for cache entries.

* In `9a3e912b` the music preload queue, decoder lifetimes and mono
  preview buffers move to `src/playback/queue.rs`. Keep worker shutdown off the audio
  callback. The host still determines the native hash iteration order
  and runs aubio on the resulting mono buffer. In `83be57b5` the effect
  bank owns its readers. It releases the bank lock before joining a reader.
* In `22f3876e` instrument event delivery and device claims now happen in the Rust
  input router. Keep queue producers and consumers on the desktop event
  thread. Releasing the last handle lets the next event start a fresh queue.
  In `bbd570dd` Rust takes over profile selection and assignment caching. Keep the
  ECMAScript fallback for custom filters and default expressions.
  In `8a1d1e88` the input router owns keyboard modes and chord state.
* In `3c0094a8` vocal tracks retain normalized notes and one UTF-8 string in
  `charts::VocalLine`. The duration, pitch, scoring and guide data come
  from that line. Feedback uses `vocals::Highlights`. The staff cursor,
  opacity, placement and freestyle geometry are in `src/graph.rs`.

* In `756bea0e` `src/charts/parts.rs` owns the singer IDs, display names, ranges,
  live notes and cached placeholder tracks. The duet menu reads the
  same collection. Finish parsing before borrowing tracks for gameplay.

* In `334dcab4` `src/graph/staff.rs` replaces the C++ note graph scaler classes.
  Lyrics and the staff now read the song's normalized notes directly.
  The six scaling modes matched the reference on a 20-semitone chart.

* In `f475355e` `src/playback/singers.rs` owns the current players, their pitch
  histories, score labels and animation. Apply pending scoring ticks
  before removing inactive singers. The two-mic replay uses a single
  shared part and compares the score and wave overlays.

* In `525cc1ee` all draws use Rust vertex data. The pitch wave mesh stores ranges for
  strips longer than three vertices. The two-mic comparison matched
  all 267,562 staff vertices, including colors and texture coordinates.

* In `acb83f78` `src/display/uniforms.rs` defines the shader blocks, driver-dependent
  offsets and per-thread OpenGL diagnostic context. Keep the GL error
  read at each original scope boundary and checkpoint.

* In `0a68b5c3` each window owns its projection, model and color stacks in
  `src/display/transforms.rs`. Preserve the full eye-space product.
  Skipping zero terms changes the sign bit in centered shader uploads.

* In `8f4af9b4` scene transforms and lyric color conversion now live in `src/display`.
  The desktop and its packages no longer require GLM. Keep the two
  normalizations of the RGB diagonal for the main menu's color rotation.

* In `dd4cfe90` `src/library/chart.rs` holds the live chart, cache restoration and
  note teardown. Use `/tmp/infotimeline` for the chart probe. The chart change passed 276 Rust tests on
  Linux, 271 on Wine and all 301 desktop tests on Linux, Linux with
  sanitizers and Wine. Both macOS Rust slices built.

* `9fa6ce7f` moved file logging to Rust. A denied Windows rename no longer
  aborts launch. `1e945490` added the missing Windows package dependencies
  and enabled MIDI, webcam and web support in the Linux cross preset.
  The portable folder and ZIP in the project root are build products.
  Keep them out of source control.
* In `06fc0208` live charts also carry format, status, random order, timestamp,
  warning text and flags for broken tracks and Big Rock Endings.
  Rebuild the sort probe with `python /tmp/statebench.py ''` before
  using `/tmp/bs5`.

* In `6ede8e57` Rust handles stderr line assembly and severity. The host
  still owns the stderr descriptors. At `b1893bba` Rust also owns the
  asynchronous worker, record formatting and profiler routing. Test unavailable log files with the CTest case
  `Logging.StartupWithUnavailableFiles`. Keep the Windows log sharing test
  in `tests/assets.rs` running on a Windows target.

* In `f208c53e` `src/library/chart.rs` builds sort keys from the two converted fields
  and the native filename. Preserve native bytes for sorting, including
  invalid UTF-8. Use `bash /tmp/withdisplay 107 bash /tmp/compareexport`
  to compare the exported XML, player database and cache.

* `382c1756`, `c907543f` and `9b83c1a4` cover the negative countdown,
  missing AVI timestamps, end-of-stream fade and frame buffer reuse.
  The two supplied AVIs were removed at the user's request after the
  ca6e22b0 Windows package. Use testing/replays/reordered.avi for the
  timing regression and synthetic test patterns for longer playback.
  Neither user video was committed or packaged.
* `e2fba520` moves the frame sequence to `src/game/frames.rs`. Keep the
  browser lock on the host. `8be64ed4` passes joystick and MIDI input
  directly to the Rust router and formats the diagnostic strings in Rust.

* At `a7af4917`, `099324c2` and `02b15e55`, the chart holds the stem list and
  media paths. Keep the two separate file orders in `src/library/media.rs`.
  MIDI header and gameplay import are in `src/midi.rs`. The INI adapter
  supplies converted text. Use `bash /tmp/musicmix` for the playback probe.

* `920ec458` and `e6d97dec` move texture upload policy and worker lifetime
  to Rust. The desktop keeps the individual image decoders and GL calls.
  `2b4bf2f3` assembles live chart data in `src/library/import.rs`. Compare
  using `bash /tmp/infotimeline` and the export command above.

* `8dbc6480` drives folder traversal and cache matching in Rust. The native
  visitor publishes the songs under the list lock on the native loader thread.
  `6738f40d` moves audio frame delivery and format-change retries into Rust.
  `51a40181` creates and uses the OpenCV source on the webcam worker.
  Check device behavior on native systems before claiming hardware parity.

* `c32c7f38` dispatches the desktop and command-line modes from Rust.
  `42fa88f6` keeps native path bytes and option lists in the Rust control,
  and applies folder picker edits against the live list. At `a4f2ad86`
  Rust selects devices and starts streams through a PortAudio adapter.
  Keep assignments after a failed start. A failed open leaves them free.

* `17b3a6cf` moves diagnostic pipe reading and shutdown to Rust.
  `cb46c964` dispatches controller events in the input router.
  `a872c259` owns the current preview and cover timing in the browser.
  Keep the original header stems before loading controller notes.
* `d509c1bf` coalesces window events. `900d88e8` coordinates the
  gameplay timer, status prompts and results around the drawing calls.

* `35ad15bf` replaces native chart parser dispatch and file selection.
  `0b97315b` recycles skipped movie frames and `8a9aea58` moves image
  and text pixels to Rust rasters. `dfddec8a` isolates MIDI test files.
* `f4525151` handles remote control commands and responses in Rust.
  `1c32a097` centralizes language options and saves. `1040cb7a` drives
  the cache, song scan, export and cancellation sequence in Rust.

* `1075540f` fixes rejected AVI packets and moves timing policy into Rust.
  `fa0baa61` moves platform defaults and audio device reports. `11aefa25`
  imports profiles and high scores in Rust and protects the catalog's
  broken-song flag when rescan and gameplay overlap.
* `661004c3` retains OpenGL texture filters between movie uploads.
  `79cfc21f` removes the native event and queue copies. Use the shared
  Rust input actions and device claims for screen and instrument tests.

* `5bd9dac6` and `8f53d6f5` move aubio beat detection and downmixing
  off the audio callback. `6b9f9270` opens music stems in Rust. Keep
  native stem order for identical floating-point accumulation.
* `ddfc64c9` preloads alternate fretboard artwork and `43805c4b`
  batches controller log bursts. `c7113f2c` separates parallel song.ini
  test files after one case read a chart during another case's write.

* `bfe7812d` skips unchanged transform uploads. `cc091c4c` moves
  performance shortcuts into Rust. `69cf49b2` owns the preview in
  the browser and passes the chart to both movie constructors.
* `08c108e1` retires duplicated numeric helpers. `b8fba2ce` moves
  source detection, parsing and warnings into one Rust operation.
  Use `bash /tmp/verifychartframes` for the updated video constructor.

* `cbb1d80f` caches translated stage tracks and shares their command
  names with the output queue. `39411e11` handles timing-track selection,
  pause and duet actions, section navigation and guide tones in Rust.
  `bash /tmp/mixbank/mix` compares the guide using the new shortcut handler.
  `bash /tmp/stageduetverify` uses input actions in duet and pause menus.
* `ab22c848` keeps scan events, timestamp decisions and asset discovery
  messages in Rust. `2fb2ee15` reads the chart directly for instrument
  icons, cover fallbacks and category filters. Use `bash /tmp/filterframes`
  for search and navigation after rebuilding the desktop.

* `41f7cc3c` edits the live playlist under its queue lock.
  `cd11fe1e` and `c9838917` keep end-of-song results and high-score
  admission in Rust. `eab2351d` handles an empty sorting-ignore list.
  `850f72a0` removes the native player model. The adapter in players.cc
  resolves pictures and uses ICU for filtering. In this workspace
  `python /tmp/boardprobe.py TAG` and `python /tmp/pickplayerprobe.py TAG`
  build temporary score-window and name-entry probes in /tmp. Run them
  with `bash /tmp/withdisplay 116 bash /tmp/recordboard TAG` or
  `bash /tmp/withdisplay 116 bash /tmp/recordplayer TAG` using fresh tags.
  Compare against /tmp/podiumframesold and /tmp/pickplayerframesbefore.

* `b7eb7a95` prepares guitar and drum notes in Rust. `fc97dfa0` prepares
  dance geometry and judgments. `5f9c2419` and `f8802256` replaced the
  dance and guitar engine adapters with Rust sessions. The graphs still
  draw, localize, play samples and supply the shared platform RNG.

* `0780f734` filters and sorts song snapshots. `fad5f5ec` and `e369798f`
  move lyric caching and text style preparation to Rust. `16b7590b`
  handles instrument overlays and the score animation in Rust.
* `bfb14b7e` and `8af99420` own live settings and save decisions in Rust.
  `1edf41b2` keeps stable resource path snapshots for loaders. The native
  configuration map and the device and translation callbacks remain.

* `543ad47d` and `6334015c` handle stage shortcuts, post-join decisions
  and instrument menu layout. `dc3200d3` moves GL context selection and
  anaglyph geometry to Rust. `14cd8e62` owns the joystick utility loop.
  `4a3a148c` owns the desktop session in Rust. `a142eb1a` batches loading
  squares, song icons and instrument effects in reusable Rust buffers.

* `de72acc3` and `1e7a6609` remove the C++ microphone, ring buffer and
  singing engine adapters. The PortAudio callback hands the interleaved
  signal and stereo block to Rust. Scoring lives in Rust Singers.
  `b048a68b` shares the preview decoder's original duration with the chart.

* `cddebc11` and `091b9a0e` put chart source paths and header replacement
  in Rust. `fec44fc6` delivers classified input and borrowed text to
  the screens. `0aa8384d` moves the live song snapshot, search fallback
  and selection across reloads into the Rust browser.
* `100c36c8`, `ad85f7f2` and `cd4d6b50` move MIDI input setup, polling,
  joystick identification and profile installation into Rust. Custom
  expressions now use the Rust byte matcher in src/expression.rs.
* `200f08d9` and `c73eefc3` move automatic previews and live browser
  navigation into Rust. `45d2cf10` updates the replay recorder.
  `e020f2bb` checks all players on every recorded frame in Rust,
  including frames where the audio clock has yet to start.
* `a4bf1152` links charts to persistent IDs in Rust. `95d027d9`
  gives the Rust scorebook the profiles, high scores and database
  lifecycle. Keep the failed-load flag set after a partial import.
* `333f4781` puts readiness on the singing stage. The recorder and
  any temporary desktop probes should use `m_stage->ready()`.
  `4a71a8bf` connects the vocal parts, live scoring and score board.
  The deterministic pitch probe can add its temporary method before
  `select_parts` in the playback bridge.
* `a698a27f` replaces native Dimensions and TexCoords with
  `textures::Layout` and `textures::Uv`. Use a value-initialized layout
  for a new element. Local alignment retains its existing screen origin.

* `994b7cd1` moves more lyric, singer and results placement to Rust.
  `49ed61a9` unifies XML loading. `6486019b` owns the controller state
  and reads the settings layers. `e9abe879` handles file selection and
  system promotion during saves.
* `d212b176` owns the live instruments in Rust. The desktop creates the
  concrete graphs and transfers ownership to `sing::Band`. In replay
  probes install custom graph behavior before calling `add`. Score
  collection removes low scores before sorting the remaining players.
* `6edd6f1c` handles event routing in Rust. Keep non-key activity on the
  browser, singing and player screens. The event check uses
  /tmp/eventpump/probe.py and /tmp/eventpump/test. `28a852e2` keeps the
  audio streams and callbacks in a Rust session. Stop all devices before
  closing any. The two AVI samples in the root belong to the user.
  Keep them out of commits and builds. They tested at 25 fps in the
  preview and gameplay intervals on Linux and under Wine.
* `632c83dd` and `0c3e3b83` move score entry to Rust. The display is
  invalidated on every edit, player change and new result. Keep the
  ICU search collator and recheck qualification after each award.
* `a29e45d5` and `824c138b` move header creation, path snapshots and
  reload completion into Rust. The browser lock is required for a repeat
  visit to a live song. The native thread transfers its request to
  `run_scan`. Dropping an accepted request publishes the completion
  unless shutdown has cancelled the scan. Use /tmp/comparechartscan
  for a cold and stale scan, and /tmp/hdrport/twice for overlapping
  folders with valid file times. Both take a unique tag and executable
  path and run under /tmp/withdisplay.
* `72b88ff6` and `852a1eb5` move SDL window setup and shader program
  lifetimes to Rust. The temporary backends in `surfacehost.hh` and
  `shaderhost.hh` perform individual SDL and OpenGL operations.
* `37757caa` and `c42be64c` move lyric textures, highlights and menu
  label caches to Rust. Keep keyboard hints anchored on their original
  edge and use the instrument theme for those labels.
* `2271a35f` owns the singer views and their lyric cursors in Rust.
  The staff replay used a temporary copy in /tmp/voiceroute. Apply
  /tmp/voiceviews/probe.py after inject.py there and use
  /tmp/voiceviews/staffcompare for the five staff positions.
  The duet and microphone replays use their existing clocks.

* `10deffe0` and `b756b1e9` own encoding selection, resource paths and
  display names. Keep the platform callbacks for ICU and CompactEncDet.
* `35031af6` and `b0faad82` handle screen registration, deferred capture,
  transitions and the logo, loading and dialog layers in Rust.
* `b17aeca9` opens music stems and effects in Rust. Keep the native
  floating point addition order. Use `bash /tmp/mixbank/mix` for the
  idle audio comparison. It understands single-file and multitrack calls.
* `22761202` moves texture dispatch and SVG cache recovery to Rust.
  Leave the C++ test decoder in testing/texturejobqueuetest.cc separate
  from the renderer. The tests inject pending, failed and cancelled jobs.
* `b8080ac9`, `a73b0c9e` and `06260e63` run stage entry, progress and
  timer text, and shortcut actions in Rust. Never keep a mutable stage
  borrow through a callback that can draw, take input or replace the
  chart. The stack adapter in game/stagehost.hh is temporary.
* `b75e346a` and `49ffe181` handle stage navigation, device joining and
  practice controls. `8e935bb6` owns the practice meters and draws
  microphone results. `18c51f28` draws instrument menu rows and keyboard
  hints. Their tests include 79 exact practice frames and 114 exact
  instrument menu frames.
* `65b971f8` finishes the result overlay and transitions in Rust.
  `8524bfc4` prepares the browser and jukebox labels. `43d513c8`
  moved keyboard dispatch and action delivery into the Rust event
  loop. Pass through releases on every screen. `e913574b` stores the
  singers and band in the Rust stage. Call clear_views before releasing
  the chart, in the same order as ScreenSing::exit. The autoplay patch
  now adds instruments on that stage.
* `44e55a46` schedules the stereo render passes. `378c9bac` moves
  artist ordering out of the locked song snapshot. `9b7a1691` drains
  guitar, drum and dance queues in their Rust sessions. The sessions
  yield to the graph between inputs for menu and track changes.
* `516f0990` dispatches instrument menu commands in Rust. `8cfd147f`
  drives the singing frame and its two pause reads. `3306f27c`
  delivers guitar and drum sound and popup feedback inside the input
  loop. `e440ef39` draws the fretboard from Rust through a temporary
  OpenGL painter. `03756153` fixes the Windows build of ScreenSing.
  The temporary live probes in /tmp/neckpaint use these interfaces.
  The staff, duet and sample capture scripts in /tmp/framepass use a
  separate deterministic clock in a temporary Rust build. Preserve the
  real audio clock in the checkout.
* `52236a87` drives the dance viewport, counters and instrument feedback.
  `40597392` refreshes playlist covers after drawing the old labels
  and applying pending edits. `ca6e22b0` moves the browser paint pass
  and video timing to Rust. Preserve separate clock reads around video
  uploads and the single queue snapshot for its reverse cover loop.
  The player replay in /tmp/browsepaint/freshrecord moves aside the
  previous final frame before waiting for a fresh recording.
* `e1b23f88` runs browser commands and preview replacement in Rust.
  Hold the previous preview until the new notes have loaded. `48d4589c`
  draws the main menu in Rust using the previous frame's title widths.
* `013fb4fb`, `eac6bbe0` and `7bd09462` move audio device setup, the
  folder picker, player portraits and score submission into Rust.
* `72edcaea` and `1e715e12` start the desktop game in game/main.rs.
  src/cli/desktop.rs owns the native application through shutdown. The host
  calls SDL_SetMainReady. Keep SDL2main out of the Windows link.
* `da5c444d`, `193c10b4` and `f684ae6b` move menu changes, theme, locale
  and audio backend choices, and checked settings access into Rust. Native
  screens now use settings::Item directly. The ConfigItem class is gone.

* Rust now snapshots the song cache, enumerates audio backends, cycles
  browser settings and converts signed PCM. The live mix runs in Rust.
* `0b2a58d8`, `2529d7d2` and `5cd2a665` put SDL startup, window and
  GL context lifetime, joysticks and event polling in Rust. Enable
  `desktop-sdl` for direct Cargo tests of this code. CMake does this
  for the game. Keep SDL2 after the core archive on MinGW (`35311a38`).
* `b251a3a3` moves the final log drain and SDL error dialog into Rust.
  The C++ terminate hook preserves the original throw stack.
* `95ffb359` and `262c3876` put MIDI streams, polling, audio sessions and
  device restarts in Rust. PortMidi and PortAudio calls still use native adapters.
* `9c37165e` through `73948de2` share Rust charts and song IDs across
  the scanner, scorebook, browser and gameplay. Rust owns publication,
  cancellation, export and worker teardown. Keep the browser guard alive
  across drawing and release it before the song store is destroyed.
* `20d0c874` moves the playlist and its per-frame snapshots into Rust.
  Platform shuffle still uses the native random engine.
* `26f84632` and `693925a4` move texture upload dispatch, decoder startup,
  version reporting and codec locking to Rust. Preserve AVI timestamp
  handling and the zero-rate duration probe.
* `87de9304`, `d086289f` and `19139579` move popup painting, live setting
  bindings and ordered saves into Rust. After an audio restart, find the
  next setting by key. A restart can add a new device setting.
* `8c2e095f` puts frame locks on the Rust stack. Keep the browser free
  during swap, texture uploads and frame pacing.
* `2b2b4927` and `07620f5f` build themes, lyric highlighting, labels,
  scores and instrument text in Rust. Keep graphics resources on the
  display thread. The desktop still draws through OpenGL and Pango.
* `7cadc30e` through `50185e90` move playlist transitions, practice,
  progress bars, results, shared popup menus, singer layouts and stage
  graphics into Rust. Retain the graphics reload path during play.
* `ef53a417` and `de2a9bc3` move instrument menus, score displays and
  dance lane rendering to Rust. Preserve animated dimension reads and
  platform ordering for simultaneous dance steps.
* `58481a20` through `cfcef1ea` move guitar and drum lanes, the intro,
  browser, profile, device and folder screens to Rust. The captured
  frames and selection or score data matched the C++ reference.
* `2b065f4e`, `cb9f40d2` and `cacdc799` move overlays, keyboard instrument
  settings, fullscreen and stereo decisions to Rust. The controlled
  animation and stereo recordings matched 30 and 59 frames respectively.
* `00e9fc44` through `556861aa` move playlist drawing and queue actions,
  frame dispatch, settings labels, ranking and media presentation into
  Rust. The browser now borrows its sources for the whole frame. Keep
  duration probes ahead of chart field borrows and recycle pixels only
  after the GL upload. The two generated AVI patterns still delivered
  every measured frame in preview and play.
* `786df8f0` moves texture loader ownership, cancellation tickets and
  alternate fretboard prefetch to Rust. Drop the loader on the display
  thread after screens release their artwork.
* `ff3c6579` and `6d5f9993` move the remaining instrument players into
  `src/instrument/player.rs`. The stage owns them in join order. The
  old graph classes are gone. Use the updated autoplay patch in an
  isolated copy for new reports. The inputs stay on the original song
  clock through dance stops. Use the Rust player for any new probes.
* `e36eaf8c` moves song media, voice setup, result panels and exit order
  to the Rust stage. Release singer and lane resources before dropping
  chart notes. Keep the autoplay message alternation across songs.
* `92749856` moves the singing background transform and layer order
  into Rust. The playlist shares the camera draw path. Instrument
  `runtime().media().prepare` for the stage clock in temporary probes.
* `793c58fe` through `190204e6` move locale fallback, path diagnostics,
  theme resource lookup and scanner labels into Rust. Browser queries
  reuse a text buffer and resolved folder prefixes. Preserve narrow
  native path bytes for Windows logs and lexical chart basenames.
* `73d29508` and `78e25d77` select and register fonts from Rust using
  the Fontconfig and Pango adapters in game/fonts.cc. `c69a4eb2`
  shares the same theme paths for effects, menu and practice music.
* `121623da` opens preview media from the Rust browser. The desktop
  holds the selected chart through beat collection and note loading.
* `79ba2c55` moves text measurement into Rust using a stack-owned
  Pango layout. `829958e0` loads shader files using the same Rust
  installation search as theme artwork. `21125daa` passes the complete
  vocal frame to the renderer from Rust.
* `5e9b31e7` and `530ab4e5` move screenshot saving, viewport dimensions,
  profile pictures and the score threshold into Rust.
* `00d69aa4` and `d3378e77` move folder locations and stereo rendering
  scopes to Rust. The display test now exercises failed second-eye draws.
* `c1a3999a` and `49e921e1` move audio device screen state, backend
  selection and restart validation to Rust. Keep the two backend lookups
  at startup. The first uses an API type and the second a menu index.
* `ecb207ff` draws playlist layers in Rust. `03fd7846` initializes the
  browser and loader together. The scanner still joins before releasing
  the browser. `ffe009a1` makes Rust own the intro theme.

* `9cdfe90e` and `a231f57f` move MIDI stream lifetimes and launch
  overrides into Rust. Keep the native device traversal order.
* `379f3efc`, `481e7fa6` and `251b2a1c` move SVG sizing, stereo buffer
  cleanup and text image ownership into Rust.
* `5de669d6` keeps the preview chart in Rust through delayed selection
  changes. `f01474d4` initializes the browser prompts and `fa10393b` reads
  the playlist settings. `f75934ef` caches article rules per reader.
* `bfbc892a` passes disjoint borrows to the Rust stage for mixing and
  vocal scoring. End each borrow before another screen callback.

* `d26b610b`, `e4a8adf3` and `44b8ac20` move GL program ownership,
  full texture placement and RGB row layout into Rust.
* `a6bf6842`, `c5a4370f`, `0e111ceb`, `4dba68ab` and `13013e80`
  give the Rust panel enum all screens except singing. Graphics reloads
  retain the intro state and practice audio. The browser updates the
  preview before borrowing the visible rows for drawing.
* `03d633f9` keeps results and profiles together until the live score
  store saves on drop. Preserve the sticky error after a failed restore.
* `6370a244` and `fdb4401d` run singing draws and updates through
  `src/sing/pass.rs`. Return the borrowed chart before loading progress
  can dispatch input or replace the song. `995ca60a` owns the current and
  player entry charts in `playlist::NowPlaying`.
* `9b84dca7` and `a6157df6` resolve stream parameters and backend IDs
  in Rust. `283842a2` and `91c71993` own launch order and audio help.
  `637f21b2` keeps padded screenshot pixels with their dimensions.

* `6abd4e5e` starts the window and initializes shader defaults from
  Rust. The GL adapter receives the viewport and program directly so
  it does not reborrow the SDL system during initialization.

* `ed5c2e7c`, `d986899b` and `5922444e` give Rust the song load
  diagnostics, desktop theme selection, screen routing and exit decision.
  `22222dd8`, `4b75af77` and `10656dbf` cache converters per thread,
  build collation keys and reuse UTF-8 input. `3a23a1be` owns text bitmap
  allocation and paint parameters. Pango and Cairo still measure and draw.

* `77029ea7` keeps the audio clock, lyrics and guitar on the same
  platform RNG. `8d94471b` drains the native log pipe in Rust.
  `44d5d8fd` selects panel messages and playlist updates. `f355070f`
  paces frames and recovers after runtime errors in Rust.
* `4bb34d02` uses one PortAudio adapter from detection to open.
  `0a2f61c0` applies backend changes during settings saves. Keep the
  repeated restart on exit after a manual save, as observed in C++.
  `ca12c51a` shares the ICU adapter between XML and chart decoding.

* Rust now owns chart linking, score submission, frame profiling and
  texture upload settings. See `ae4fb3c6`, `b49473ea`, `45999180` and
  `45263e1f`. Screen and loading layers share one stereo draw path.
* `18bca5e5` keeps packet timing and seek choices with the Rust reader.
  Use the generated `testing/replays/reordered.avi` for the AVI regression.
* `beb3caf6` and `e548760e` move 39 desktop cases into Rust. Filter library
  tests by `instrument::band::tests` and `dance::tests`. The report cases
  use `--test recording`. The old C++ test filters no longer run them.
* `2e658965` and `036e11b9` keep device bindings and MIDI preferences in
  Rust. Button IDs now live in `src/input/buttons.rs`.
* `01074442`, `c72fa0d0` and `29f91765` keep the binary sort keys in
  one Rust allocation, read the browser settings in Rust and choose the
  next random song by visible position. An empty view consumes no draw.
* `f10a0234`, `f2eb70d3` and `5fe8b788` move the canvas, controller polling,
  frame timestamps and notice timing into Rust. The temporary Linux
  loader comparison in /tmp/performous-sdl/portchart.py hooks the first
  controller state access of a frame.
* `d0431798` exercises the real audio startup path in the CLI audio help
  fixture. `bdcf52f6` delivers decoded artwork through weak image handles.
  The display and desktop queue tests use the same Rust loader.

* `ad32c6a8` puts stereo framebuffer reuse and eye parameters in Rust.
  `44de7125` configures optional camera recording from Rust. The Windows
  package includes these changes and `d83800c0` for chart filename handling.
* After that build, `6b50354e` shared ICU search between songs and players.
  `7848494d` applies stage shortcuts and groups live settings in Rust.
  `e6ac47aa` removes the abstract C++ Screen class. Desktop owns views in
  `src/game/views.rs`. Screen callbacks may queue transitions through a
  shared desktop reference. Keep window, audio and chart borrows local
  to each operation. Loading draws only banners while entering a screen.
* Rust now owns the singing stage, startup language selection, monotonic
  frame clock, loading swaps and GL buffers. See `src/game/session.rs` for
  game startup and `src/browser.rs` for library startup. The desktop closes
  the active view while all resources are live. The library then joins the
  scanner before saving the database and releases artwork last. Keep the
  field drop order when changing the CXX session and library types.

* The launcher owns the platform, logging and audio handles. Startup
  registers the views once. Use shared desktop access for subsequent
  transitions and event processing. `src/game/events.rs` tests input
  ordering and `src/game/frames.rs` tests recovery. The settings registry
  now owns the live values. Use a short-lived binding guard when updating
  settings, and release it before actions that reload or save them.

* The game uses one native adapter for all Rust screens. See
  `src/game/views.rs` and `src/sing/host.rs`. Stage passes now draw
  directly from Rust. The seven former launch tests for stage behavior
  are in `src/sing/stage_tests.rs`. Playlist and settings lifecycle
  cases are now in `src/playlist/screen.rs` and `src/menu/preferences.rs`.
  Preserve the order of callbacks when changing a screen or saving.

* Rust now closes the active screen from the frame loop after the final
  save. Microphone feedback lives on Singers and score entry reads the
  retained chart. Keep the shader layout on each context. Use the small
  reordered AVI fixture for packet, seek and delayed-frame checks.

* Rust library::Song owns the shared chart in the browser, playlist,
  stage and scores. Limit read guards to the current operation and drop
  them before expanding or releasing a chart. The scripted replay patch
  selects a song through the Rust browser. Native test fixtures can edit
  a draft only before publishing it.

* The current build keeps chart parsing, MIDI events, vocal graph ranges,
  instrument parts and profile selection in Rust. Shader bindings now live
  alongside the linked handles. Reset the binding before compilation and
  preserve the diagnostic order when changing the draw passes.

* The audio callback skips idle effects and searches ordered guide notes
  by end time. The linear fallback preserves out-of-order notes. On song
  scans, each valid cache row still consumes a random index after the full
  JSON file parses. Zero timestamps require a fresh read. Repeated roots
  use the live chart after publication.

* Rust now owns the player screen, picker layout, pitch tables, stereo
  target, texture upload preparation and decoder channels. The native
  fixtures use Cargo feature `native-tests` in CMake test builds. With
  BUILD_TESTS=OFF the game omits the replay clock override and individual
  decoder constructors for C++. Keep the safe Rust path independent of
  those fixtures. See the latest sections of PORTING.md for measurements.

Keep tests focused on changed code and space out Windows packages, as
requested. The desktop game now uses the Rust session, drivers and
screen implementations. Keep comparison headers in testing. Preserve
the web frontend. Check remaining cross-platform behavior and
verify packaging and native runs on all three platforms. Do not remove
the reference inputs or substitute approximations to reach a line count.

## Verification and local resources

The current Windows 11 x64 ZIP and portable directory in the project
root report `10d08a80c`. This release was built with CXX pointing to a
missing executable. Both Windows GPU
preference exports were verified. A generated 642 by 360 H.264 AVI
showed all seven test bars in both preview and vocal gameplay.
All 698 runtime files matched staging. Under Wine 10 configured for
Windows 11 the game opened the menu, loaded the bundled fonts, switched
to the Fontconfig map and exited normally. With a previous log in place,
the game rotated it to infolog.1.txt without changing a byte.
The earlier `341abb492` package reached the vocal stage and exited normally.
The test used drive-relative paths to 曲/Zoë.ogg and 曲/vidéo-🎤.avi.
Both preview and gameplay opened the music, and the gameplay capture
included all seven bars of the generated H.264 fixture. Revision 06148a421 built both macOS
Rust core slices and entry objects. Extracting arm64 and x86_64 from
the combined archive and entry object reproduced both inputs exactly.
This cross-build does not link a macOS application.
The MinGW song clock matched the native file clock on all eleven
test paths. A prior release played all 10,212 frames of the two user
AVIs under Wine. Those clips have since been removed at user request.
Use generated fixtures for further playback work. Physical Windows
and macOS device testing is outstanding.

For incremental Windows builds use `PERFORMOUS_WINDOWS_DEPS_DIR=/tmp/w11sdk`
with the `windows-x64-linux` preset, build directory `/tmp/w11build` and
install prefix `/tmp/w11stage` when available. The dependency cache in
this environment needed the pinned PortMidi package added
to a temporary copy. On a fresh checkout use `mise run windows:build`.
That preset builds the game with the C compiler. For cross-compiled
comparison tests add the optional G++ and GoogleTest packages with
`python win32/mingw64/linux-deps.py --with-tests` and configure with
`-DBUILD_TESTS=ON`.

Earlier scene changes passed 274 Rust tests on stable, release and 1.88.
Clippy passed with warnings denied. All 301 desktop tests passed on Linux,
Linux with ASan/UBSan on the C++ side, and Windows x64 under Wine. The
nine decoder tests passed 100 consecutive sanitizer repetitions. The
Windows Rust suite passed 269 tests under Wine. A full desktop run of the
changing-format song completed. Six 620-block playback captures matched all
1,904,640 reference samples. Median callback p95 fell from 47.08 to 2.31 µs.
At `8f4af9b4` the software-rendered intro frame median was 6.285 ms
versus 6.175 ms on the original. The singing draw median was 4.254 ms
versus 4.180 ms. Miri was unavailable.
Wine is partial coverage. The later 512-song benchmark improved all eleven sort
orders at the median and p95. Live preview beats can differ when the
audio callback receives different amounts of preloaded data. Rapid
effect retriggers matched when paced. Unpaced retriggers differed even
between two reference runs. Native Windows and macOS, long sessions,
all visuals and end-to-end action latency remain open.

The CMake module cross-built the Rust desktop archive for Apple Silicon,
Intel and universal macOS using Rust 1.88. Both extracted slices matched.
See PORTING.md for the toolchain limitation and commands.

Use the reproducible commands in PORTING.md. These additional temporary
resources are available only if the workspace host persists. Inspect scripts
before use and adapt them to changed interfaces.

* Source `~/.cargo/env` and use `CARGO_TARGET_DIR=/tmp/rs` for direct
  Cargo checks. Use `/tmp/msrv` for Cargo +1.88.0. CMake has its own target
  directories. `/tmp/b` is the Linux release tree and `/tmp/newasan` the
  instrumented build. `/tmp/ref` and `/tmp/b0` hold the original C++ source
  and release build. `/tmp/win` is MinGW x64.
* `bash /tmp/checkfinal` runs the Rust and Linux suites.
  `bash /tmp/checkasan` runs the instrumented build and a variable-resolution
  video with seeking and restarting. `bash /tmp/withdisplay 105 bash /tmp/wpl`
  builds and runs the Windows desktop tests and a song through Wine.
* `bash /tmp/qformattest` exercises changing AAC channels and rates.
  `bash /tmp/effectmix` compares audio blocks. `bash /tmp/infotimeline`
  compares 26,449 lines of chart data. `bash /tmp/ctrlinstreplay` checks guitar,
  drums and dance frames, scores and events. `bash /tmp/checkscreens`
  checks 215 menu and browser frames. `bash /tmp/rechecklyrics` regenerates
  the vocal comparison and `bash /tmp/progscore` then checks 48 results
  frames. Check the actual equality counts in the output files. Different
  stages of audio preload or asynchronous texture upload can cause a
  mismatch. Compare the same readiness state using the original as oracle.
* `bash /tmp/introframes` checks 177 intro, folder and playlist frames.
  `bash /tmp/configrecord` checks saving and resetting settings.
  `bash /tmp/testzero` and `bash /tmp/queuepaired` check browser clocks.
  `bash /tmp/verifychartframes` checks video pixels and `bash /tmp/compareorders`
  runs the paired sort benchmark. Run benchmarks without background builds.
  `bash /tmp/dlgbuild` checks notifications and `bash /tmp/codecstress`
  runs the sanitizer suite, video playback, repeated decoder tests and
  concurrent local song queries during reloading. The desktop tests
  require the factory linked by CMake.
* `bash /tmp/ctrlcheckkeys` compares SDL keyboard delivery and device queues.
  Copy /tmp/keyframes0/devices to /tmp/keyreference before running
  `bash /tmp/keytiming` or `bash /tmp/keysingle`. The earlier direct
  keyboard injection scripts predate removal of the native keyboard class.
  The first half of /tmp/ctrlinstreplay checks the menus. The guitar and
  drum comparison now injects synthetic effects into a temporary copy
  of the Rust core. See /tmp/bandsynth/run.py and /tmp/bandsynth/check.
  Rebuild the temporary copy before using these scripts.
  `bash /tmp/ctrlcheckmappedinput` injects hardware names and compares assignments
  with and without a custom controllers.xml.
* `bash /tmp/packedbuild` compares a 575-note test song. Run
  `bash /tmp/voicetimes` afterward without background builds for timing.
  `bash /tmp/asanvoices` runs the same load and release cycle 1,005 times.
  `bash /tmp/staffcompare` compares five singer positions and seeks.
  `bash /tmp/voiceroute/playtest`, `bash /tmp/multicmp`, `bash /tmp/duetverify`
  and `bash /tmp/mixbank/mix` compare other singing frames and the mix
  with guide tones and rests. Recreate the temporary desktop Rust build
  under /tmp/voiceroute using a fresh copy of the core and its inject.py
  script for the deterministic pitch tests. Keep all injections out of
  the checkout. The first two tests depend on that archive. The device
  screen replay uses /tmp/voiceroute/dev.py and /tmp/voiceroute/record dev.
* `bash /tmp/transformdesktop` rebuilds the temporary desktop probes,
  including the two-microphone vertex and uniform captures. Keep the
  same order because the later scripts reuse the earlier link commands.
* Keep `git apply --check testing/replays/generate/autoplay.patch` passing
  when changing audio, screens and instrument code. Check formatting,
  test the final desktop and commit coherent increments on this branch.
