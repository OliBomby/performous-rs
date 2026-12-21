# Native Rust migration

The desktop game runs in Rust on Linux, Windows and macOS. CMake links
the Rust entry point and game archive with the native media libraries.
The web frontend and game assets stay in place. The native test executable
links a separate archive with comparison fixtures. The original
reference is commit `d7ed6e21`. Do not remove the remaining desktop code until
the corresponding paths can be exercised in Rust.

## Acceptance

Replay the same timestamped inputs against the same song, configuration,
clock and randomness. Compare per-frame state, notifications, rendered frames
(minor antialiasing differences only), audio samples, file outputs, errors and
network responses. Compare release builds on the same hardware for frame
times and latency distributions during load, input, seek and transitions.
Exercise malformed files, cancellation, restarts and device changes under
sanitizers and with long play sessions on all three platforms. Undefined
behavior, invalid memory access and crashes are never required outcomes.

The two graph classes and the replay driver consume the instrument engines.
The two MIDI song parser paths consume the MIDI file reader. Vocal scoring
is consumed by Player and song normalization. Keep the existing GoogleTest
cases and recordings as independent inputs. Their historical wall-clock
tolerance for sustain scores is a regression check only. Passing it cannot
establish exact equivalence or certify the rest of the application.

## Building and testing this checkout

Install the native build dependencies linked in the README and a Rust toolchain
with Cargo (Rust 1.88 or newer). Use a Rust host matching the target architecture.
For a release game without a C++ compiler, use `-DBUILD_TESTS=OFF` on
little-endian Linux and Windows (32-bit or 64-bit) or 64-bit macOS with
the standard package settings.
Use `-DPERFORMOUS_NATIVE_STDLIB=ON` for custom C++ standard libraries.
The comparison tests require a C++ compiler.
For 64-bit MinGW install the GNU target with
`rustup target add x86_64-pc-windows-gnu`. For 32-bit GNU MinGW install
`i686-pc-windows-gnu`. For MSVC use the MSVC Rust host.
Run from the repository root with a C++ compiler on PATH.

```sh
cargo test --locked --all-features
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cmake -S . -B build -DBUILD_TESTS=ON -DCMAKE_BUILD_TYPE=Release
cmake --build build --config Release
ctest --test-dir build -C Release --output-on-failure
```

CMake invokes Cargo and links the release library into both executables.
Cargo alone builds the library and core tests. Use the existing CMake install
or packaging procedure for the desktop executable, dependencies and data.

On macOS, CMake passes the deployment target and requested architectures
to Cargo. Leave `CMAKE_OSX_ARCHITECTURES` unset for the host default. For
a universal build, install both targets and use dependencies compiled for
both architectures. The Rust archives are combined with `lipo`.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cmake -S . -B build-mac -DCMAKE_OSX_ARCHITECTURES="arm64;x86_64"
cmake --build build-mac --target performous_cargo
lipo -archs build-mac/cargo/universal/libperformous_core.a
```

## Migration boundaries

* Rust owns the dance, guitar, bass and drum rules, vocal scoring, animation
  interpolation, microphone FFT and pitch analysis, audio buffering and mixing
  primitives, playlist mutations, karaoke note scaling and geometry. Rust also
  computes the dance and fretboard geometry and owns decoded RGB buffers,
  the video queue, presentation timing and seek coordination. Singer
  layout, lyric timing, syllable animation and line ranks are in Rust.
  A live vocal track keeps one Rust string and byte offsets for its
  normalized notes. Rust prepares the scorer, guide tones, stage timings,
  note geometry, scrolling, per-note power and microphone stars.
  Rust handles join timing, inactivity, countdowns, pause menu transitions,
  popup animation, score display and instrument menu layout. It routes
  dance and band events, filters instrument tracks, selects difficulties
  and chooses neck textures, miss sounds and scoreboard labels. Rust
  binds menu items to settings and keeps MIDI lanes in the
  same storage from parsing through difficulty changes and report export.
  Rust also owns StepMania tracks and stops from header loading through
  recording. Rust reproduces the order of simultaneous step endings
  for the standard GNU, MSVC and libc++ packages. Optional compatibility
  builds can use the native sorter on other standard libraries.
* Rust computes practice notation, captions and meter positions. It selects
  drum samples, parses device strings, matches and assigns audio devices,
  builds the device grid and verifies opened channels. Rust enumerates
  PortAudio hardware and opens the streams. Rust synchronizes the playback
  clock and mixes the tracks, crossfades and effects. Rust separates
  interleaved microphone channels into independent analysis and monitor
  rings. The Rust scoring worker owns its microphone handles, session and
  playback position reader. It wakes and joins on shutdown without keeping
  references to C++ players, hardware or the current song. Each decoder and
  mixer share a bounded PCM buffer. The render and scoring threads can
  seek or query the clock without borrowing the mixer's working buffers.
  Rust handles the playback queue, crossfade order, command batches, pause,
  effect triggers, guides and retirement. Rust checks pending decoders,
  produces mono preview buffers for aubio and drops expired reader groups
  on the loading thread. Rust calls aubio directly. The callback
  never joins an FFmpeg worker. Rust owns the audio
  and video reader threads, selects packets, drains frames, retries sends
  and handles seeks, cancellation, errors and EOF. Rust drives FFmpeg and owns
  the frame conversion and resampling contexts.
* Rust stores the song catalog, player profiles and score history. It
  handles song ID allocation, live song links, filtered player selection,
  score admission, queries, winner selection, awards and bar placement.
  Rust handles score entry, Unicode editing, timeout and avatar placement.
  Rust reads and writes the XML database, resolves picture paths and
  draws the results. Rust calls ICU for collation and search.
* Rust walks song directories, lists folders, reads and writes the JSON
  header cache and controls browser selection, category filters, sort
  order, input, jukebox transitions, idle preview changes, cover selection,
  background animation, cover motion and instrument sprites. The browser
  and playlist use the Rust navigation events directly.
  Rust owns the live metadata and handles both Windows path orderings.
  Each preview publishes detected beats to its own Rust timeline. The
  audio callback no longer accesses the screen or edits the selected song.
* Rust owns the desktop entry, command-line options, help, diagnostics,
  keyboard and joystick tests, main loop and shutdown. CMake supplies
  build metadata to the Rust entry. The build no longer links
  Boost.Program_options.
* Rust handles global shortcuts, screen transitions, loading and
  notification timing. It owns menu selection paths, intro animation,
  scrolling layouts and navigation for the intro and folder picker.
  Rust handles playlist input, auto-advance, timestamp captions,
  cover spacing, translated options, menu actions and drawing.
* Rust reads chart files, detects formats, parses TXT, INI, SingStar XML,
  StepMania and streamed MIDI data, resolves companion media, builds beat
  and instrument tracks and normalizes vocals. A Rust timeline keeps XML and
  MIDI sections in file order, selects section seeks and timer captions,
  and controls preview offsets and duration caching. Rust constructs
  shared songs and probes duration through the FFmpeg adapter. ICU and
  gettext supply native text conversion and translated labels.
* Rust records instrument events and writes version-one game reports.
  It filters note lanes by difficulty, fingerprints note files and streams
  the event list into numbered reports from the original notes and
  live options. Both the game and replay tests use serde_json.
* Rust translates keyboard, MIDI and joystick events, parses controller
  definitions, maps axes and hats, filters duplicate values, owns player
  event queues and handles device claims, navigation and repeat timing.
  Rust selects profiles, caches assignments and routes each claimed
  queue to its instrument graph. It calls PortMidi, reads raw joystick
  names and handles fallback ECMAScript filters.
* Rust controls singing-screen navigation, participation rules, breaks,
  shortcuts, results and outro timing, track levels and lane placement.
  It assigns duet parts to microphones, chooses the visible vocal lines and
  timing track, runs stage countdowns and places borders and overlay menus.
  Rust handles configuration layers and XML output, including song lists,
  and parses the text templates used by the SVG themes. Rust calculates
  text placement, zoom, tab stops and font parameters. The build no
  longer needs libxml++. Pango, Cairo and librsvg are still in use.
* Rust handles HTTP, JSON, asset delivery and the web API. The native
  dispatcher takes snapshots of live song metadata, resolves translations
  and applies commands. Worker threads read live audio and timeout settings
  through atomic values. Playlist changes no longer access the screen
  manager from the web thread.
* Rust handles installation discovery, theme lookup, background scanning,
  PNG decoding and encoding, image signatures, mesh loading, texture jobs, pixel ownership
  and camera frame exchange. Rust resolves resource paths. A Windows
  adapter locates the roaming directory. Rust handles JPEG and WebP,
  modern librsvg and the OpenGL upload calls.
* Rust selects and expands shader sources and formats driver diagnostics.
  Rust compiles, links and binds them. Shader handles enter
  the cleanup list before compilation, including on driver errors.
* Rust handles window placement, aspect limits, viewport and stereo mode
  selection, per-eye channel mixing and perspective matrices. Minimized
  windows keep a nonzero drawable extent. The host skips OpenGL cleanup
  when window creation failed before buffers were allocated.
* Rust creates the vertex strips used for textures, dance arrows, pad icons,
  necks, tails, drum fills, flames and accuracy meters. Rust issues draw
  calls and shares the platform C random sequence between whammy and
  the audio clock.
* C++ is confined to the comparison fixtures and optional standard
  library compatibility paths. The web frontend is unchanged.
* Rust owns the replaceable animation clock and shared song references.
  Rust denies unsafe code by default. The game uses typed C declarations
  and library bindings. The reader sends owned filename bytes
  to its worker, which constructs and drops the native codec on that same
  thread. Miri was unavailable on the installed
  stable toolchain and cannot exercise FFmpeg calls. Extremely large MIDI beat
  grids are rejected before expansion to prevent unbounded memory use
  (8,388,608 beat entries, 64 MiB). The video queue holds up to 20 frames
  with a 512 MiB pixel budget. Individual RGB frames above that size and
  invalid dimensions are rejected. The converter follows mid-stream format
  changes. MPEG-TS seeks skip predictive frames until the next keyframe.
  Sustain and fill tessellation limits interior rows to 65,536 to stop
  malformed timestamps from producing unbounded loops.
  Cache entries requesting more than 65,536 vocal tracks are skipped.
  Beat extrapolation before the first detection is bounded by the number
  of analysis hops in the preview. Invalid playlist durations contribute
  zero seconds to later timestamps.
* The replay unit test uses the repository's recorded games and deterministic
  timestamps. It checks hashes of the original engine's frame-by-frame score,
  streak, longest streak and instrument meter. Run it alongside the native
  tests to exercise both the Rust rules and their callers.

## Local comparison with the reference

The following are observations from this migration on Linux x86-64. The
reference is `d7ed6e21` and the mixed build is `f4ad4ca4`. Both used the
same dependencies, GCC release flags `-O2 -DNDEBUG` and the same assets.
The additional comparison drivers were temporary local builds. The Rust
tests and native replay suite are in the repository.

* All 20,939 recorded frame states from 14 games matched exactly. Comparing
  parsed chart data from 100 synthetic UltraStar cases and four generated
  band/dance songs produced 26,245 identical output lines.
* The microphone comparison used 1,500 blocks across 11,025, 22,050, 44,100,
  48,000 and 96,000 Hz. Peak levels, detected tones and harmonics, selected
  frequencies and monitor samples matched the reference output. This
  comparison was repeated after moving the scoring thread. All 79 practice
  frames, 28 simulated vocal frames and 48 synchronized results frames
  matched. In one silent run the first sampled frame differed by 107
  pixels on the progress bar. It matched the C++ frame with audio still
  preloading exactly. A second run matched all 28 silent frames.
* Geometry comparisons covered 240,000 karaoke bar vertices, 30,000 star
  placements, 225,248 pitch-wave vertices, 50,000 fret heads and 730,385
  sustain rows. All compared values matched.
* A virtual audio device and Xvfb exercised song entry, guide synth, vocal
  suppression, seeking, restart, reload and shutdown, including a video that
  switched from 318×178 to 642×360. Linux native tests also ran with AddressSanitizer
  and UndefinedBehaviorSanitizer on the C++ side. Leak detection was disabled
  for the graphical run.

### CPU measurements

These measurements use five alternating runs pinned to one logical CPU. Each
run replayed 14 games 31 times with the JSON loaded before timing. A separate
instrumented pass timed individual calls using the steady clock. The table
shows medians across the five runs of each call's median and 95th percentile.
The clock resolution and call overhead matter at these timescales. Guitar
measurements include bass and drums.

| Operation | Original median | Mixed median | Original p95 | Mixed p95 |
| --- | ---: | ---: | ---: | ---: |
| Dance input | 40 ns | 30 ns | 260 ns | 60 ns |
| Guitar input | 40 ns | 40 ns | 450 ns | 340 ns |
| Dance update | 70 ns | 20 ns | 190 ns | 30 ns |
| Guitar update | 100 ns | 40 ns | 220 ns | 90 ns |
| Dance chart change | 10.91 µs | 7.26 µs | 21.19 µs | 12.67 µs |
| Guitar chart change | 7.03 µs | 4.39 µs | 12.24 µs | 9.58 µs |

For 155 timed passes, the median time per set of 14 games was 15.23 ms
original and 14.70 ms mixed. Tail latency varied widely on this shared host.
The last p95 was 45.07 ms original and 17.16 ms mixed, while an earlier
build measured 25.68 ms and 37.75 ms respectively. Median time per 15,000
microphone blocks was 0.841 s original and 0.708 s mixed. These CPU results
exclude graphics and physical input/output latency.

### Desktop measurements

Two Linux runs per build on a 640×360 virtual display used the built-in
frame profiler with the same song, background, keyboard sequence and virtual
audio device. The sequence included vocal suppression, synth, forward and
backward seeks, restart and reload. Median frame times were 4.62 and 4.38 ms
original, 4.55 and 4.44 ms mixed. The corresponding 95th percentiles were
6.94 and 6.67 ms original, 6.52 and 6.41 ms mixed. The slowest event batches
in the mixed build took 569 and 573 ms versus 562 and 561 ms in the reference.
The tests do not establish equal or better action latency in every case.

A separate fixed-clock comparison read RGBA from OpenGL at two intro and
26 singing frames. With virtual microphone capture running freely, 16 singing
frames differed around the score and pitch display. All 28 frames matched
byte-for-byte with the same scripted pitch inputs delivered in two 10 ms
ticks per frame. A second set of 28 matched with the microphone disabled.
These cover only one song and one display configuration.

### Rechecks at `97da8102`

All 42 Rust tests passed on Rust 1.88 and the installed stable toolchain.
All 281 native tests passed on Linux in release and sanitizer builds, and
in the Windows x64 build under Wine. Linux song entry, seeks, restart and
reload with the changing-resolution video completed under the sanitizers.
The Windows build entered the singing screen and exited normally under Wine.
MinGW emitted `-Wmaybe-uninitialized` warnings in generated CXX bindings.

The recorded-game, chart, microphone and geometry comparisons above were
repeated with matching outputs. Both 28-frame checks matched again. A third
run with scripted tones continued through a 45-second song and the results
animation. All 48 sampled 640×360 RGBA frames matched exactly, including 16
frames with the score window visible. The three runs sample some of the
same frames.

### Database and profile checks at `97da8102`

Ten new native tests ran against both the original and the mixed build.
These cover song ID collisions, rescanning, broken-song flags, score ties,
query limits, profile selection, accented searches and XML round trips.
The reference reuses zero when its only player ID is zero, so a second
implicit insertion leaves the first profile in place. The Rust implementation
preserves this. A separate regression test exercises an empty picture
element, which the original loader could dereference as a null text node.

A temporary C++ driver used the same seeded inputs on each build. It compared
250 queries across 8,000 score submissions. All 20,277 lines of output matched,
including the record counts, query lengths, ordered rows and lookup checksum.
The table gives median elapsed times for five alternating runs pinned to one
logical CPU on a shared host. These operations exclude file I/O and drawing.

| Batch | Original | Mixed |
| --- | ---: | ---: |
| Construct and link 1,000 synthetic songs | 16.738 ms | 12.434 ms |
| Look up 100,000 live song IDs | 461.614 ms | 7.331 ms |
| Submit 8,000 scores | 92.660 ms | 1.900 ms |
| Read 4,000 best scores | 78.640 ms | 0.149 ms |

### Song library and menu checks through `f1690168`

Temporary Linux comparison drivers replayed scripted events against
`d7ed6e21` and the mixed build. OpenGL readbacks at 640×360 matched byte
for byte in each of these fixed-clock runs.

| Screen and inputs | Matching RGBA samples |
| --- | ---: |
| Intro, game and graphics submenus, setting changes and back navigation | 59/59 |
| Folder picker, hidden folders, add, remove, scrolling and opening a child | 59/59 |
| Playlist with 12 songs, moving and removing songs, scrolling and overlay menus | 59/59 |
| Browser, song navigation, sorting, filters and playlist popup | 38/38 |

These are samples and include repeated frames. The drivers fixed the
playlist background and excluded the web server notice. The browser test
waited for textures and held the idle timer below the preview threshold.
With unsynchronized previews and texture loading, early frames varied
even between runs of the reference. Separate comparisons covered 100,000
beat pulses and 517,750 cover transforms. The earlier singing and results
comparisons also matched again after preview isolation.

On a 32-song library, 20 sorted or filtered web responses matched as
parsed JSON, 100 concurrent searches returned the expected results and
the cache files were identical. Injecting six damaged cache entries into
the mixed build still produced the reference cache after a rescan.
The web frontend was unchanged.

### Browser latency at `cbf9f5c2`

A temporary driver used 512 generated UltraStar songs. It compared all
11 orders in both directions, seven filter states and eight queries.
All 13,365 lines of song titles and selection state matched. Each process
ran on logical CPUs 4 and 5. The driver changed to a different order
before timing each call to `sortSpecificChange` with a steady clock.
Five paired runs alternated launch order, with nine measurements per
order per run. Values are median and nearest-rank p95 in microseconds
over 45 calls. They exclude config saving, input polling and drawing.

| Order | Original median | Mixed median | Original p95 | Mixed p95 |
| --- | ---: | ---: | ---: | ---: |
| Random | 23.41 | 14.61 | 30.32 | 18.27 |
| Title | 28.26 | 25.21 | 34.59 | 35.47 |
| Artist | 20.31 | 21.01 | 27.55 | 26.45 |
| Edition | 33.61 | 16.77 | 41.54 | 26.62 |
| Genre | 8.44 | 7.28 | 8.65 | 10.39 |
| Path | 168.39 | 171.23 | 238.18 | 247.21 |
| Language | 31.36 | 14.84 | 46.69 | 20.40 |
| Score | 1,271.26 | 60.36 | 5,280.82 | 125.91 |
| Most sung | 1,229.83 | 45.02 | 5,275.70 | 60.44 |
| File time | 11,239.54 | 11,321.49 | 17,626.57 | 15,705.16 |
| Creator | 24.86 | 28.18 | 39.77 | 43.29 |

Artist, path, file time and creator sorts had slower medians. Title,
genre, path and creator had slower p95 values. File time includes hundreds
of filesystem calls and debug messages and varied considerably between
runs. Repeat on dedicated hardware with representative real libraries.

### Stability checks at `f1690168`

All 66 Rust tests passed on Linux with Rust 1.88 and the installed stable
toolchain. The Windows build passed 64 Rust tests under Wine on a full
rerun after a Wine connection reset during the first run. Two filesystem
tests are Unix-only. All 282 native tests passed on Linux in release and
sanitizer builds. The Windows executable passed 282 native tests under
Wine, entered singing and exited normally. The Linux GUI checks used Xvfb
and virtual audio, with address and undefined behavior sanitizers on the
native host and leak detection disabled for GUI runs.

* The changing-resolution video test entered singing, toggled the synth
  and vocals, sought in both directions, restarted, reloaded and quit.
* Resetting the path configuration while the Remove option was visible
  and then selecting it completed without an invalid iterator access.
* The final stress run completed 360 web requests during 59 music starts,
  rapid navigation and two library reloads. No sanitizer errors were
  reported. Earlier checks identified an invalid stream cast in cpprest
  replies. The host now sends typed byte streams. Quitting with an occupied
  server port interrupted the retry wait and exited normally.

### Chart, input and XML checks through `34ab2be9`

* A local reference driver compared 26,245 output lines from 100 generated
  TXT charts and four band and dance charts. It compared song fields, lyric
  text, timing, note pitches, previous pitches, score factors and instrument
  lanes. All lines matched the C++ reference.
* On the same two Linux CPUs, three paired runs with six measurements each
  parsed 512 TXT charts per batch. At `41b58c73` median header time went
  from 60.7 ms to 27.1 ms, and note loading from 70.0 ms to 31.0 ms.
  Each batch produced 28,160 notes. These timings include companion file
  lookup and exclude audio decoding, collation, rendering and user input.
* A local SDL driver compared all 512 scancodes across 16 instrument masks
  and eight modifier combinations, chords during mode switches, axes,
  diagonal hats, duplicate events, controller latency and repeats across
  frame stalls. Both builds emitted identical 14,935-line traces.
* Saved configuration and database files matched the reference, including
  decimal commas, legacy integral settings, Unicode, escaped characters,
  tied scores and optional fields. The 32-song export, cover link, XML
  database and JSON cache matched as well.
* A failed chart load now returns to the browser before initializing the
  performance. Removing a chart after indexing and starting it twice
  produced two load errors followed by a normal exit under ASan and UBSan.
  A database that fails to load is preserved on shutdown. This avoids
  replacing a damaged file with a partial database. A failed write leaves
  the prior file intact. Invalid empty option lists retain the prior choices.

### Screen and playback comparisons through `f01be937`

* With matching clocks and inputs, all RGBA bytes matched in 215 sampled
  menu, playlist, path and browser frames, 59 frames of tabbed high-score
  text, and 28 singing frames each with silence and synthetic pitch.
* In some runs the first sampled results frame differed in the top 90
  rows. Both builds initially draw a 1×1 placeholder while the 1200×900
  score panel loads. The same image was ready in different frames.
  With the test driver waiting for both uploads, all 48 samples matched.
  The normal asynchronous loading path still has a timing difference.
* The practice replay compared 79 frames with two microphones, including
  silence, sharps, tones below middle C and changes of lead microphone.
  The score-entry replay compared 43 frames including filters, deletion
  and creating a Unicode name. The audio settings replay compared 59
  frames with 16 simulated devices. Every sampled frame matched. The
  score databases matched for a fixed song after excluding wall timestamps.
* A deterministic audio clock test checks 24,576 positions against a
  reference hash from `d7ed6e21`. Adding both durations in nanoseconds
  before converting the sum to seconds preserves the reference rounding.
* A Linux driver played a 48 kHz stereo WAV and a 44.1 kHz stereo Vorbis
  track together. It varied track levels, switched center suppression and
  faded out. All 251,392 float samples matched byte for byte. Across 491
  blocks of 256 stereo frames, median mixing time was 14.81 µs for C++
  and 11.83 µs for the mixed build. The 95th percentiles were 27.16 and
  22.31 µs respectively. This was one run after decoder prebuffering.
  It excludes the hardware callback, UI latency and song loading.
* The host publishes the microphone list only once initialization finishes.
  Opening the device screen with an empty list now shows a message and
  returns to the intro. Malformed input counts are rejected before
  allocating channels. Large counts in device strings no longer allocate
  a correspondingly large list of empty microphone names.

### Band difficulty changes

A local Linux driver alternated through four levels of a synthetic guitar
chart with 9,200 notes. Each call to the native engine entry point built
2,300 chords. Over three runs of 120 switches per build on the same CPUs,
median selection time fell from 368.4 µs to 35.5 µs. The 95th percentiles
were 467.9 and 83.4 µs. This excludes menu rendering and device latency.
The 26,245-line chart comparison and all 300 sampled instrument frames,
scores and report events still matched after removing the C++ note maps.

### Output callback comparison

A local Linux driver mixed two 12-second clips, 48 kHz stereo WAV and
44.1 kHz stereo Vorbis, with pauses, replacement during preload, track
volume changes, center suppression, effects, crossfades and fadeout.
The entire 620-block output matched the original C++ callback byte for
byte (317,440 float samples). One paired run measured median callback
times of 34.8 µs in C++ and 31.7 µs in the mixed build. The 95th percentiles
were 65.9 and 55.8 µs. The slowest block took 179 and 198 µs respectively.
These are local observations with background builds running and exclude
device latency. They do not establish end-to-end performance parity.

A 1.5-second stereo WAV failed to start in both the C++ reference and
the first Rust version. After 500 callbacks both were still preloading
with zero non-silent blocks. A decoder waiting at EOF cannot supply more
samples. Accepting its final buffer at EOF produced 281 non-silent blocks
and completed playback. A new seek clears the old EOF state. The longer
620-block comparison still matched byte for byte after this change.

A second run using two Vorbis streams with track normalization enabled
matched all 317,440 samples. The decoder selected R128 over ReplayGain
when both were present and applied ReplayGain to the other stream.
Rust now calculates gain, seek targets, presentation times and stereo
sample indices. It ignores truncated gain values and values that would
produce infinite mixer gains. The host still calls libav to open,
demultiplex, decode, resample and convert images.

### Web service checks

* The Rust HTTP server replaces cpprest. A local comparison of 21 requests
  across the API and 12 requests for frontend files, missing files and
  HTTP methods matched status, content type and body. A stress run made
  360 requests during preview changes and song reloads with the sanitized
  native host. Socket tests exercise interleaved clients, incomplete
  requests and shutdown while waiting to retry a busy port.
* POST bodies now have a 16 MiB limit to bound buffering per request.
  The desktop build can disable the listener with
  `-DENABLE_WEBSERVER=OFF`. Rust tests can omit it with
  `--no-default-features`.

### Image and instrument checks

* The progress and level meter crops are calculated in Rust. Two silent
  singing frames diverged when audio preloading delayed the song length.
  A forced preload comparison isolated ten extra pixels in each frame
  from drawing the sliding end cap at zero. Suppressing that cap until
  the length is known matched all 28 forced-preload frames. The regular
  56 singing and 79 practice frames also matched.
* In two scripted sessions the exported guitar and drum reports matched
  the original JSON values, including all 3,103 events, after excluding
  elapsed wall times. Both clocks were monotonic. A new dance report
  generated by the autoplay patch replayed 4,060 frames without score
  or star-meter differences. A guitar recording replayed 5,383 frames
  with a maximum score deviation of 1.27e-7 and no star-meter differences.
* A temporary comparison driver passed the same 53,783 argument lists to
  the original Boost parser and Rust. All parsed options and diagnostics
  matched. The Linux desktop printed byte-identical help and the same 14
  keyboard reports in the joystick test window.

* On Linux, decoding 147 bundled and cached PNGs produced identical pixel
  hashes, dimensions and format flags. Six paired runs pinned to the same
  two CPUs gave median batch times of 678 ms in C++ and 200 ms with the
  Rust decoder. This measures decoding into memory, before GPU upload.
* Three in-game screenshots and 13 new SVG cache files matched the original
  on dimensions, pixel format, gamma and decoded RGBA pixels. The compressed
  bytes and file sizes can differ. Cache failures leave rendered pixels
  usable. Screenshots reserve the first free filename before encoding.
* All 23 native queue tests passed for 30 consecutive runs. They include
  removal before and during decoding, shutdown, repeated filenames and
  decoder and upload exceptions. Camera tests use synthetic padded BGR
  buffers and exercise superseded frames, pausing and invalid strides.
  The optional OpenCV code also passed a syntax check with 4.10 headers.
* A separate 100,000-case SDL and GLM comparison matched window placement,
  drawable sizes, projection, background and stereo matrices. Another 59
  Linux frames matched while cycling red/cyan, green/magenta and the
  windowed fallback for over/under. HDMI packing is covered by unit tests.
  SDL's dummy driver reproduced an unavailable OpenGL context in joystick
  test mode. The error was reported and the process exited normally.
* All 10,000 seeded geometry cases matched the original C++ and GLM
  result hash. The sampled 215 menu, playlist, path and browser frames
  and 56 singing frames also matched after the shared geometry changes.
* The local dance, guitar and drum drivers each compared 100 distinct
  640×360 RGBA frames and score traces. The first guitar comparison
  differed in one channel of one pixel in three frames. The original
  glow blend promoted its coefficient to double before subtraction.
  After matching that rounding, all 599 recorded glow values and all 300
  sampled frames matched. These tests use scripted events, fixed clocks,
  a shared random seed and a wait for texture uploads.
* The three instrument menus matched all 114 sampled frames, including
  keyboard hints, changing selections and switching to the pause menu.
  On replay, 300 gameplay frames and their scores matched. Saved game
  reports also matched after excluding wall clock measurements. After
  moving input routing and track selection, another run included actual
  queued dance presses and releases, menu changes, left-handed play and
  MIDI drums. The 300 frames, scores and 4,208 recorded events matched.
  Backward guitar difficulty changes at the lowest level now wrap instead
  of looping indefinitely on negative C++ remainders.
* Invalid model indices and invalid SVG dimensions now fail before
  accessing pixel or vertex storage. Without a random background the
  playlist and song screens can continue drawing. On macOS, migration
  moves only the old Performous config directory if no destination exists.
  It leaves unrelated XDG settings and the old cache untouched.

* A synthetic AAC stream changed from stereo at 48 kHz to mono at 44.1 kHz
  and back. The previous resampler crashed on the missing second plane.
  The adapter now validates planes and reconfigures on format changes.
  The player extends the original duration estimate when a stream that has
  changed format delivers additional samples. The 4.6 second recording
  played for 859 blocks of 256 frames, up from 735 with the short estimate.
  The full desktop run completed under AddressSanitizer. Five decoder
  tests passed 100 repetitions under the sanitizer after making the test
  wait for the full measurement window. The ordinary 620-block comparison
  still matched all 317,440 float samples from the reference.

### Song presentation

After moving section navigation and preview timing into Rust, all 26,245
chart output lines matched the reference and the 291 Linux desktop tests
passed. Rust tests cover overlapping sections, exact seek and display
thresholds, missing duration, cached previews and the short-song cutoff.

A Linux offscreen SDL run used a test-only device with silent input and a
256-frame PortAudio callback, scripted SDL keys and the earlier reference
captures. All 215 intro, browser, playlist and path frames matched, as did
56 vocal and 48 synchronized results frames. The guitar, drum and dance
drivers matched 300 frames, scores and 4,208 recorded events excluding
wall times. An early test driver exit at frame 145 left a static graph
alive past renderer shutdown and crashed. Running through its frame 600
cleanup and exiting at 615 completed all three runs. All 317,440 samples
from the isolated output callback comparison matched. The virtual device
does not measure hardware latency. The shared menu renderer bounds the
microphone icon lookup even when every microphone slot is occupied.

The browser builds its high-score table from Rust history indices, limiting
the display to eight tracks and preserving ties and tab stops. The native
adapter still formats localized scores and calendar times. With 160 scores
over 32 songs, including tied scores, missing players and zero timestamps,
all 38 sampled browser frames and the saved database matched the reference.
All 217 Rust and 292 Linux desktop tests passed. Before the high-score
change the 291-test sanitizer build also completed a changing-resolution
video session with seeks, restart, reload and shutdown under Xvfb.

### Library reloads

Rust owns the live list, browser snapshots, cache index, reload state and
one completion notice per scan. The loader still runs on a native thread
and publishes shared native song objects under the list lock. The browser
retains a snapshot across reloads. Export copies metadata and the ICU
collator under the browser lock before sorting and writing the XML. A
cancelled partial scan leaves the previous complete cache in place.

All 220 Rust tests passed on stable and 1.88 with Clippy clean on stable.
All 293 desktop tests passed on Linux and Windows x64 under Wine. The
lifetime test checks that clearing a store with repeated song references
does not invalidate the visible view, and that releasing the view frees
its old song. The 38 browser frames, saved scores, cache and separate
32-song XML export including the cover link matched the original.

All 293 tests passed with ASan and UBSan on the C++ side. The video run
completed seeks, restart, reload and exit. A separate local run rebuilt
six malformed cache entries and completed 360 concurrent library requests,
three scans and 113 playMusic calls including menu and preview changes.

### Browser input and prompts

The Rust picker retains typed text across visits, separately from a filter
applied by the playlist or web client. It builds prompts once per entry
from desktop translations. The refresh timer only advances when a change
is pending. Both song covers and player portraits read the Rust selection
directly. The original AnimAcceleration never updated its song count, so
getValue always returned the target without interpolation.

All 223 Rust tests passed on stable and 1.88, Clippy passed, and the 293
Linux desktop tests passed. Two 38-frame runs matched all pixels and
selection states, including high scores, Unicode input, backspace, filter
changes and empty results. The 512-song sort and search driver matched
all 13,365 reference lines. Some action timings still need improvement.

The Unix path sorter now packs filesystem components once per sort. The
Windows adapter retains native path comparisons. Short creator names can
use the compact prefix alone when no byte ordering information is lost.
In five more paired runs of the 512-song driver, alternating launch order
on CPUs 4 and 5, all output matched. Path sort median time dropped from
175.89 to 51.32 microseconds and creator from 33.26 to 18.07. Nine of
eleven orders improved at both median and p95. Artist median increased
from 20.66 to 21.24 microseconds and file time from 6.87 to 7.80 ms.
Their p95 times increased from 30.20 to 31.19 microseconds and 8.16 to
8.96 ms respectively. These measurements exclude drawing and input polling.

### Playlist viewer

Rust owns the playlist screen countdown, row captions, list and popup
selection, available commands and move destinations. A remote queue edit
can reset the underlying list while the popup keeps its original song
index. The queue checks each edit against its current length. The desktop
still provides translations, queue locking, shuffle, rendering and media.
The 59 sampled playlist frames and selected rows matched the original.
All 227 Rust tests passed on stable and 1.88, Clippy passed, and all 293
Linux desktop tests passed.

The viewer build also passed all 293 tests under ASan/UBSan and under
Wine. The sanitizer video run completed, and the Windows executable
started the test song and exited normally under Wine.

### Dialog animation

Rust now handles the one-second entrance, six-second hold, one-second
exit and text and image positions. These use the animation clock while
the separate ten-second dismissal timer runs from the dialog request.
The dedicated Linux driver sampled 59 frames (six distinct images)
including replacement during entry and manual dismissal. Pixels and
open states matched the reference. All 228 Rust tests passed on stable
and 1.88, Clippy passed, and the 293 Linux desktop tests passed.

### Folder selection

Rust builds the folder rows, keeps settings and parent navigation when a
directory disappears and ignores a stale Add or Remove after a settings
reset. The host still translates labels and supplies the native parent
path for Windows drive and share roots. All 215 intro, browser, playlist
and folder frames and their selected rows matched the original. All 229
Rust tests passed on stable and 1.88, Clippy passed and all 293 Linux
desktop tests passed.

### Decoder construction and shutdown

The Rust reader no longer has a handwritten unsafe Send implementation.
One bounded channel returns the configured queue or the startup error.
The audio caller receives duration and normalization gain before mixer
attachment. Video opens asynchronously. Failed startup joins the worker
before returning. CMake links the FFmpeg factory and the desktop test
executable supplies its own factory for recording native calls. Standalone
Cargo builds have no FFmpeg backend. They report that explicitly at the
bridge, which also lets MinGW resolve the unused factory entry point.

All 229 Rust tests passed on stable and 1.88. Clippy passed with warnings
denied. Windows GNU passed 225 Rust tests under Wine. All 294 native tests
passed on Linux, under ASan/UBSan on the C++ side and under Wine. The six
decoder tests passed 100 sanitizer repetitions. The format-change check
found 400/440 Hz, then 220 Hz on both channels and then 400/440 Hz again.
All 317,440 samples from the normal 620-block comparison and all 26,245
chart lines matched. The video playback run and a second 360-request
browser stress run with two reloads exited normally. The Windows desktop
loaded the test song and exited normally under Wine.

### Video uploads

The Rust frame queue hands an owned RGB raster directly to the renderer.
Rust tracks the last successful upload and advances the fade on render.
A local Linux driver used a generated 318 × 178 FFV1 clip at 25 fps, a
125 ms video gap and a 50 ms animation step. All 164 offscreen RGBA frames
(92 distinct images) matched the original at 640 × 360 through EOF and a
backward seek. The changing-resolution playback run and 360 concurrent
browser requests with reloads also completed under the instrumented build.

The Rust suites passed 230 tests on stable and 1.88, 228 without default
features and 226 on Windows x64 under Wine. Clippy passed. Linux release,
ASan/UBSan and Windows under Wine passed all 294 desktop tests each.
The 620 audio blocks matched. In this pair of runs with concurrent builds,
median callback time increased from 3.43 to 25.87 microseconds and p95
from 28.39 to 37.66. Repeat without build load before drawing conclusions.

Changing the frame type exposed stale C++ objects on an incremental Ninja
build. Cargo and CMake now share the bridge list in src/bridges.txt.
CMake declares the generated headers as byproducts so Ninja rechecks the
affected objects in the same build. The next invocation did no work.

Four more pairs with alternating launch order, both processes pinned to
CPUs 4 and 5 and no builds running, matched all 1,269,760 samples. The
pooled medians across 2,480 blocks per version were 15.85 microseconds
for the original and 8.06 for the port. The corresponding p95s were 43.02
and 38.87. Individual run medians ranged from 6.63 to 21.59 for C++ and
2.56 to 20.49 for the port.

### Browser clocks and preview navigation

Rust advances the background and idle timers separately. Navigation resets
the cover pulse, and the audio transport is only queried for EOF after a
one-second grace period while unpaused. Rust selects which cover or playlist
to brighten. The timer test now drives the screen clock through navigation,
the 300 ms refresh delay, the 35-second timeout, jukebox playback and EOF.

Linux stable and Rust 1.88 passed 231 tests, Clippy passed, and 227 Rust
tests passed under Wine. Linux release, ASan/UBSan and Windows x64 under
Wine passed all 294 desktop tests. The Linux video and browser stress runs
completed. With the preview starting at zero, all 76 sampled browser frames
and selection states matched the C++ driver, including Unicode input.
Automatic tempo detection depends on how much of the ring buffer has been
decoded when playback starts. With live audio all selections matched, but
cover brightness differed in 21 frames of the first paired run.
A separate driver waited for the queues to fill before advancing the read
position and before detector input. Both 8,640,512-byte mono analysis
buffers and all 38 navigation frames matched with detection enabled.
These waits are confined to the comparison driver.

### Intro and configuration navigation

Rust builds the main menu and its settings pages from the schema. The
desktop binds the resulting keys to live settings and supplies translation
strings and textures. A section with no configured items opens a screen.
A group whose only items are disabled by the build stays on the page.
The other overlays no longer need a nested native menu tree.

All 177 sampled intro, paths and playlist frames and their selected rows
matched. A second 59-frame intro run with Ctrl+S and Ctrl+R matched all
pixels, selected rows and four config XML snapshots. Stable and Rust 1.88
passed 233 tests, the build without default features passed 231, Windows
x64 under Wine passed 229, and Clippy passed. Linux release, ASan/UBSan
and Windows under Wine each passed 294 desktop tests. Both the Linux
playback and browser stress runs and the Wine song launch completed.

### Browser sort measurements after profiling

On the 512-song Linux fixture, file-time log formatting took 5.87 ms
at the median versus 6 microseconds in the sort itself. Rust now resolves
shared parent directories once per sort. Missing folders and leaf symlinks
still use the host formatter. The cache expires at the end of the sort.
For text keys Rust first groups eight-byte prefixes and then stably orders
the full strings within each tie. On the captured artist keys this took
6.58 microseconds versus 16.26 in the previous Rust implementation.

Five paired runs alternated launch order on CPUs 4 and 5, with nine
repetitions per order per run. All 13,365 selection, search and order
lines matched. All 10,240 file-time log messages matched excluding
timestamps. All eleven orders improved at both the median and p95 on
this fixture. The timings below are in microseconds.

| Order | Original median | Port median | Original p95 | Port p95 |
| --- | ---: | ---: | ---: | ---: |
| Random | 27.46 | 15.20 | 30.99 | 20.23 |
| Title | 28.23 | 20.74 | 39.31 | 28.40 |
| Artist | 20.25 | 12.93 | 32.54 | 16.23 |
| Edition | 33.83 | 18.70 | 42.86 | 24.72 |
| Genre | 8.55 | 7.85 | 10.91 | 9.62 |
| Path | 171.13 | 51.62 | 239.94 | 79.05 |
| Language | 31.62 | 15.55 | 37.57 | 18.21 |
| Score | 1309.88 | 70.01 | 1508.28 | 120.76 |
| Most sung | 1271.72 | 50.29 | 6694.38 | 57.18 |
| File time | 10758.94 | 3421.87 | 18955.54 | 10195.55 |
| Creator | 34.59 | 15.92 | 43.27 | 27.17 |

File-time results vary with filesystem load. These measurements cover
sortSpecificChange, excluding screen rendering and input polling. They
do not establish performance across libraries, actions or platforms.
All 236 tests passed on stable, in release mode and on Rust 1.88.
Clippy passed. Linux release, ASan/UBSan and Windows x64 under Wine
passed 294 desktop tests each.

### Vocal setup and pause controls

The Rust stage owns the selected players, localized track rows, duet mode,
cursor and pause actions. Switching modes rebuilds the track defaults.
The renderer uses the player index on each row to color the microphone.
The native host still resolves track names, draws the overlay, starts the
engine and applies screen and audio changes.

An optimized desktop replay initially failed to move off Start when a
navigation command crossed the bridge twice. Navigation now moves the
cursor in the same Rust call that interprets the button. With a virtual
two-microphone device, a Sun/Moon duet chart and a fixed animation clock,
three consecutive runs matched the original selected rows and all 52
sampled RGBA frames each. The sequence included both duet modes, track
changes, Start, pause, scrolling through Quit and Resume. Another 28 voiced,
28 silent and 48 forced-results frames matched the original.

All 239 tests passed on stable, release and Rust 1.88. Clippy passed with
warnings denied. Wine ran 234 Rust tests and a desktop song. All 294 desktop
tests passed on Linux, under ASan/UBSan and under Wine. The sanitizer build
completed 100 rounds of the six reader tests and 360 library requests with
reloads. The replay generation patch still applies.

### Playlist popup and folder rows

The browser owns the playlist popup cursor and dispatches Play, Shuffle,
View, Clear and Back in Rust. Queue changes still run through the live
desktop playlist. The folder picker and playlist viewer consume translated
Rust captions directly without a second set of callback objects. The
folder picker uses the Rust navigation state and the viewer draws the
selection from the same list that handles controller input.

In an offscreen Linux run, the original and Rust versions matched the
selected rows and all 38 sampled frames while opening the popup, moving
past its final row, going back, shuffling and clearing a queue. The intro,
paths and playlist replays matched 59 frames and selected rows apiece.
The three config files compared equal. All 240 Rust tests passed on
stable, release and 1.88. Clippy passed with warnings denied, and all 294
desktop tests passed on Linux release and under ASan/UBSan.

### Instrument menus

Rust now builds join and pause panels, applies navigation before a fret
action on the same input, and keeps track, difficulty, lefty and rejoin
state per instrument. A track change still takes priority over difficulty
and rejoin. A rejected difficulty can be retried on later events. The
desktop provides translations, draws the panel and carries out chart
changes, bug reports and screen switches. The old native Menu, MenuOption,
callback lists and temporary ConfigItem selectors have been removed.

On the Linux offscreen device the original and Rust implementations
matched all 38 sampled menu frames and 100 gameplay frames per instrument
for guitar, drums and dance. All 414 sampled state records matched. The
replay generator patch still applies. Stable Rust, release and Rust 1.88
passed 242 tests each. Clippy passed with warnings denied. The 294
desktop tests passed on Linux release, ASan/UBSan and MinGW x64 under
Wine. The sanitizer build also passed 100 rounds of the six reader tests
and the 360-request library reload run.

### Live configuration values

The UI adapter retains the mutable references used by the desktop. Rust
now stores and steps the active boolean, signed integer, unsigned integer
and float slots at their original widths. The same control owns their
system and factory values, dynamic labels and the independent option-list
cursor. Worker threads still consume published scalar snapshots. The C++
adapter handles translations, native path and device strings, lists and
the OpenGL, language and audio changes that require host APIs.

All 244 Rust tests passed on stable, release and 1.88. Clippy passed with
warnings denied. Wine ran 239 Rust tests and a desktop song. All 296
desktop tests passed on Linux release, ASan/UBSan and MinGW x64 under
Wine. This includes switching between both levels of defaults after
editing an enum and a native path list. The sanitizer build also passed
the decoder repetition and library reload runs.

The menu, folder and playlist replays matched 177 reference frames. A
settings replay matched another 59 frames and four saved XML files,
including a changed karaoke mode and reset. The same build matched 52
duet/pause frames and all 414 instrument frames and state records. The
620-block audio capture matched 317,440 samples. Four more alternating
pairs on CPUs 4 and 5 matched 1,269,760 samples. The median of callback
medians fell from 21.51 to 2.82 microseconds. The median of the four p95
values rose from 37.55 to 40.18 microseconds, with two pairs faster and
two slower. Callback tail latency still needs verification.

### Reload folder snapshots

A reload captures both configured folder lists before the worker starts.
The path picker can change them while the worker reads the cache. Rust
expands system then user directories against one set of resource roots
and preserves duplicates. The host still converts native path strings.

An instrumented desktop run held the worker until the UI replaced both
lists. The original 32-song library, four rounds of single, empty and
duplicate roots, and one restored scan produced the expected counts
(32, then 32/0/64 four times, then 32) in release and ASan/UBSan builds.
The 360-request reload run and 100 rounds of the reader tests also passed.
Stable, release and Rust 1.88 passed 245 tests, with 240 under Wine.
Clippy and 296 desktop tests on each of Linux release, ASan/UBSan and
MinGW x64 under Wine passed. The Windows song run exited normally.

### Sorting articles in song and artist names

The Rust catalog moves literal articles to the end of the sort key with
the original case, byte-level locale rules and single whitespace separator.
Custom expressions and repeated endpoints retain the platform ECMAScript
matcher. A shared immutable cache is replaced when the locale or word list
changes. This avoids compiling the same expression for every field. The
first thread-local implementation required a MinGW runtime function missing
from the Wine installation. The shared cache removed that dependency.

A comparison with the original produced identical output for 11 lists
of terms over 26 title/artist cases each plus all 256 byte values at the
separator and initial letter. This covered empty and duplicate terms,
accents, whitespace, custom expressions and malformed patterns. A temporary
harness that returned before window initialization aborted during cleanup
on the original. Rerunning through normal initialization and shutdown
produced the same comparison data. The median time over seven batches of
2,000 pairs with the shipped words was 18.70 ms on the reference and 2.06 ms
on this build. This measures key preparation, not total library load time.
The 512-song browser run matched all 13,365 recorded results.

All 247 Rust tests passed on stable, release and 1.88. Clippy passed.
Wine ran 242 Rust tests and a desktop song. The 297 desktop tests passed
on Linux release, ASan/UBSan and MinGW x64 under Wine. Decoder repetition
and concurrent library reload checks also passed.

### Audio queue wakeups

The Rust ring buffer now wakes a blocked decoder when a read takes the
queue below half capacity. A decoder at EOF remains asleep until seek or
shutdown. Writes cannot satisfy either wait condition. The mixer drops
the lock before notifying a waiting decoder.

On Linux, six runs covered every ordering of the original, the previous
Rust build and this change on the same two CPUs. Each run captured 620
stereo blocks of 256 frames. All 1,904,640 samples from each Rust build
matched the original byte for byte. The table gives the median of each
statistic across runs in microseconds, measured inside the callback.

| Build | Median | p95 | p99 |
| --- | ---: | ---: | ---: |
| Original C++ | 14.09 | 47.08 | 64.02 |
| Rust before wakeup change | 4.88 | 44.78 | 62.86 |
| Rust with conditional wakeups | 1.18 | 2.31 | 2.84 |

This capture covers ordinary playback. It does not measure device latency.
All 13 playback tests passed 100 repetitions. The changing-rate AAC run
retained the expected stereo, mono and stereo tones. The Linux Rust suites
passed 249 tests each on stable, release and 1.88, with 244 under Wine.
Clippy passed with warnings denied. All 297 desktop tests passed on Linux
release, ASan/UBSan and MinGW x64 under Wine. The decoder stress, song
reload and Windows playback runs passed.

### macOS archive selection

A Linux cross-build used the desktop CMake module in isolation, Zig 0.14.1
for CXX, Rust 1.88 and llvm-lipo 22. Both single-architecture builds and
the universal build succeeded. Extracting each slice reproduced the input
archive byte for byte. The Rust objects recorded macOS 11.0 as requested.
A second Ninja run did no work. With Rust 1.100.1 both target archives
compiled, but llvm-lipo 22 could not read the LLVM 23 bitcode. Use a
compatible archive tool. The macOS desktop still needs linking, packaging
and execution on a Mac.

### Screen ownership

Each registered name and its native view now occupy a single entry in
the Rust desktop. Registration transfers unique ownership. A duplicate
destroys the incoming view without disturbing the existing entry. The
host borrows the active screen for events, drawing and transition callbacks.
The views still use C++ for rendering and access to game services.

A small ASan/UBSan C++ harness registered eight screens and one duplicate
2,000 times against the Rust library. The original pointers survived
registry growth and transitions. All 18,000 destructors ran exactly once.
The Linux comparison matched 177 menu, folder and playlist frames, 52 duet
frames, 114 instrument menu frames and 300 frames of guitar, drums and
dance, along with the recorded states. All 250 Rust tests passed on Linux
stable, release and 1.88. Clippy passed. All 297 desktop tests passed in
Linux release, ASan/UBSan and Windows x64 under Wine. Playback and the
concurrent library reload test also passed.

### Frame and song loader profiler

Rust now accumulates wall time between checkpoints, sorts the report by
total time and writes averages and peaks. The host supplies steady-clock
samples and flushes the report through the existing log sink on scope exit.
Disabled frames keep an empty vector and allocate no checkpoint storage.

The reference and Rust implementations produced identical output for
5,003 reports with supplied nanosecond timestamps, including ties,
repeated labels, peaks and consecutive dumps. The Linux desktop produced
all six frame checkpoints and both loader checkpoints with profiling on.
All 251 Rust tests passed on Linux stable, release and 1.88. Clippy passed
with warnings denied. Wine ran 246 Rust tests and a song. All 297 desktop
tests passed on Linux release, ASan/UBSan and MinGW under Wine. Both slices
of the macOS universal archive matched the separate builds.

Six rounds covered all orders of the original, the Rust screen registry
build and the new profiler on the same four CPUs. Each run recorded 420
intro frames at 640×360 with SDL offscreen and two software rasterizer
threads. The first 60 were excluded. Summing the six rounded checkpoint
durations gives the following medians across the runs in milliseconds.

| Build | Median | p95 | p99 |
| --- | ---: | ---: | ---: |
| Original C++ | 6.495 | 6.97 | 7.37 |
| Rust before profiler change | 6.700 | 7.25 | 7.675 |
| Rust with profiler change | 6.620 | 7.14 | 7.33 |

This improved the previous Rust measurements. Median and p95 were still
0.125 and 0.17 ms above the original. The checkpoints exclude the final
log write. GPU, display and input latency require separate measurements.

### Song tempos and beat arrays

The live Rust timeline owns tempo changes and beats. UltraStar and
StepMania transfer their tempo vectors directly. XML and vocal
normalization borrow the stored tempos. The first beat source transfers
its buffer and later sources append in their original order. Cached BPM
still rounds to single precision, with validation deferred to note load.

The expanded chart comparison matched 26,449 records, including the 204
tempo entries checked in hexadecimal floating point. The paired browser
run matched two mono analysis buffers and 38 frames. The duet, instrument,
lyric and results runs matched 52, 414, 56 and 48 frames respectively.
Linux passed 254 Rust tests on stable, release and 1.88, plus Clippy.
All 297 desktop tests passed on Linux release, ASan/UBSan and Windows
under Wine. The changing-format song, decoder repetitions and concurrent
library refreshes passed.

### Music preloading and decoder reclamation

The Rust queue owns each song's readers, checks their preload watermarks,
transfers the mixer to the output and releases expired readers when the
UI enqueues another song. The device callback never joins a reader. The
native adapter preserves file opening order and the platform hash order
for mixing. It still supplies the audio device and aubio beat detector.
The Rust queue supplies the mono preview buffer and resumes the remaining
tracks after analysis. The old native AudioBuffer class is gone.

The desktop tests now cover replacing a still-running decoder and
resuming a preview after analysis. Linux release and ASan/UBSan passed
299 desktop tests and the eight decoder tests passed 100 sanitizer runs.
Stable, release and Rust 1.88 each passed 255 tests. Clippy passed with
warnings denied. The 620-block comparison matched 317,440 samples. The
paired preview comparison matched both mono buffers, browser states and
38 frames. The changing-format AAC clip retained its stereo 400/440 Hz,
mono 220 Hz and stereo 400/440 Hz sections. The reload stress check
finished all 360 requests. All 299 MinGW desktop tests passed under
Wine and the two macOS archive slices matched the separate builds.

### Sound effect reader ownership

The Rust effect bank owns its file readers and mixer state. Removal
detaches one entry under the bank lock, then releases the lock before
stopping its decoder. The desktop supplies the platform hash order for
summing simultaneously playing effects.

The original and Rust desktop produced the same order for all 12 shipped
samples. A single simultaneous trigger and repeated triggers paced at
5,333 µs per 256-frame block each matched 317,440 stereo samples byte for
byte. Rapid repeats with no delay can outrun the decoder after a backward
seek. That stress comparison differed, as did two runs of the original
under those conditions. Allowing the readers to refill after each repeat
restored exact equality. No physical device was involved.

All 300 desktop tests passed on Linux release, ASan/UBSan and MinGW under
Wine. The nine decoder tests passed 100 sanitizer repetitions. All 255
Linux Rust tests passed on stable, release and 1.88. Clippy, Windows
playback, 360 reload queries and the macOS slice comparisons passed.

### Instrument input and device ownership

The Rust router retains join events, transfers the queue to the first
claimant and starts a fresh queue after the instrument releases its
handle. Disabling delivery preserves both pending and claimed queues.
The graph holds the device by value. Navigation and diagnostic labels
use a common generated match on device and button.

A Linux release harness injected six keyboard sources across 3,200 cycles
of button changes, analog values, repeats, enable changes and rejoins.
All 20,464 records and 13,868 mapped-event diagnostics matched the
original. Six alternating runs on CPUs 4 and 5 timed 19,200 dispatches
and 3,200 registration attempts per run, including failed claims.
Median dispatch time went from 515 to 490 ns and median registration
time stayed at 20 ns. Median p95 registration time went from 65 to 50 ns.
Dispatch includes logging. Its p95 varied from 4.3 to 11.6 µs across
runs for both builds, so this does not establish a tail latency advantage.
The instrument replay matched 414 sampled menu and gameplay frames and
their states. All 300 Linux release desktop tests passed.

### Controller profile selection

Rust stores controller definitions, applies overrides in load order,
matches names in sorted profile order and caches hits and misses per
source. All shipped joystick patterns run on raw device name bytes in
Rust. Default-constructed native expressions and custom patterns outside
the supported subset still use the platform ECMAScript engine. An absent
pattern and an explicit empty pattern have different behavior.

A Linux desktop harness supplied 111 simulated joystick and MIDI names
with multiple channels, repeated values, axes and diagonal hats. It ran
with the shipped configuration and with overrides including a lookahead
and a backreference. The two configurations matched all 6,142 records
of device queries, events and navigation, plus 8,887 log lines from the
original. All 300 Linux desktop tests, nine Rust input tests and Clippy
passed.

### Keyboard routing

The router owns keyboard state, selects the logical source for a key
and dispatches changed values directly. A repeat is consumed even when
the value filter suppresses its duplicate event. The native keyboard
backend and global mode flag are gone.

The SDL replay used all sixteen instrument mode combinations, disabled
delivery, seven modifier masks, repeats and chords spanning mode changes.
All 85,748 events, 89,055 return values and output records, and 2,317
diagnostic lines matched. In six alternating pairs on CPUs 4 and 5,
overall median event time went from 240 to 180 ns, p95 from 270 to 205 ns
and p99 from 1,005 to 2,720 ns. Timing of the 3,425 consumed events varied
with asynchronous logging. In another six pairs pinned to one CPU the
consumed-event median went from 4.32 to 4.25 µs and p95 from 5.89 to
4.91 µs. Physical input latency remains unmeasured.

Linux passed 260 Rust tests on stable, release and 1.88, 59 library
tests without default features and Clippy. All 300 desktop tests passed
on Linux release, ASan/UBSan and MinGW under Wine. Wine also ran 255
Rust tests and a song. Both macOS archive slices matched.

### Vocal chart lifetime and note rendering

The parser can still edit syllables until overlap correction and
transposition finish. Rust then stores their text together and retains
the end of each syllable, including empty rests. The mixer and scoring
worker take only the fields they need. Scoring feedback and colored stars
live separately from the chart. The old native Note objects and copied
syllable strings are gone. The note graph uses the Rust visible range,
fade, singer placement and freestyle geometry. Both side-by-side singer
positions select the left staff, matching the original.

The chart comparison matched 26,449 records. It compares all live vocal
fields and dance phase, omitting the unused NaN phase on vocal notes.
The five-position replay matched 66 frames, including freestyle and rap,
backward jumps and reaching the end. Voiced and silent playback, results
and duet selection matched another 156 frames. A mixer comparison changed
the guide pitch and inserted rests while playing two tracks and a sample.
All 317,440 floating-point samples matched the reference.

A desktop test exercised three takes of one chart with star feedback.
A separate ASan/UBSan harness ran 1,000 timed load and release cycles
after five warmups. The 575-note UTF-8 test chart matched the original.
Keeping a separate String on each live note had made release slower
(5.42 versus 2.26 µs). With one text buffer per track, six alternating
Linux release pairs on one CPU, each with 100 timed cycles, measured
the following medians across runs. This covers note loading from disk
and release without a live player or display.

| Operation | Original median | Rust median | Original p95 | Rust p95 |
| --- | ---: | ---: | ---: | ---: |
| Load notes | 266.06 µs | 72.05 µs | 334.53 µs | 88.34 µs |
| Drop notes | 2.27 µs | 0.09 µs | 2.92 µs | 0.13 µs |

All 301 desktop tests passed on Linux release, ASan/UBSan and MinGW
under Wine. Linux passed 264 Rust tests on stable, release and 1.88,
59 library tests without default features and Clippy. Wine passed 259
Rust tests and a song run. The two macOS archive slices matched.

### Vocal track selection and ownership

The live song uses a sorted Rust vector of singer parts in place of
the C++ map. IDs define the order. The menu still keeps the first
instance of each display name. Lookups by name fall back to the lead,
then the first track, then a placeholder. An out-of-range numeric
selection goes straight to the placeholder. The header cache restores
the same placeholder order, including two-digit indices. All track
insertions and removals finish before the player and layout borrow them.

On Linux, 265 Rust tests passed on stable, release and 1.88, Clippy
passed with warnings denied and the release desktop passed 301 tests.
All 26,449 chart records and 52 duet frames and selection states matched
the C++ reference.

### Vocal staff projection

The scorer, lyrics and staff now use the same normalized song notes.
The Rust graph caches the fixed pitch range, scrolls the dynamic range
and animates its two edges independently. It prepares the texture
coordinates, bars, stars and pitch wave thickness. The native adapter
submits the layers to OpenGL and takes the freestyle highlight offset
from the shared random sequence.

The Linux offscreen check cycled through all five singer positions,
including backward jumps and a jump past the end. With a 20-semitone
span, modes 0, 2 and 3 selected dynamic scaling. Modes 1, 4 and 5
selected fixed scaling. The two groups differed on every sampled frame.
All 396 frames matched the reference in their respective modes. The
original 66 staff frames, 52 duet frames, 28 voiced and 28 silent
frames, and 48 frames through results also matched. The mixed audio
comparison matched all 317,440 samples, including the guide synth.

Linux passed 266 Rust tests on stable, release and 1.88, 60 library
tests without default features and Clippy. Linux release, ASan/UBSan
and MinGW under Wine each passed 301 desktop tests. The sanitizer
build completed 1,000 reload cycles. Wine passed 261 Rust tests and a
song run. Both macOS archive slices matched.

### Live singer feedback

Rust owns the pitch history, line score, rank fade and note feedback
for each microphone in `src/playback/singers.rs`. A render update
drains the scoring queue in order. Pitch waves are sorted once per
batch by rising score with microphone index as the tie breaker. The
score display keeps microphone order. The results screen still drops
inactive singers after the worker stops and its last updates arrive.

On Linux the synthetic two-microphone replay matched the C++ reference
on both intro frames and all 26 gameplay frames. All 26 gameplay frames
differed from the single-microphone control. The 28 single-mic, 28 silent,
48 results, 52 duet and 66 staff frames matched the reference, as did
317,440 mixed audio samples. The sanitizer build completed another
1,000 song reloads. Linux passed 267 Rust tests on stable, release and
1.88, 61 library tests without default features and Clippy. All 301
desktop tests passed on Linux release, ASan/UBSan and MinGW under Wine.
Wine passed 262 Rust tests and a song run. Both macOS archive slices matched.

### Interleaved vertices

The remaining loading markers, instrument icons, solid fills, note bars
and pitch waves use Rust `textures::Vertex` records. The C++ vertex
builder is gone. The host still calls OpenGL and applies transforms.
A wave starts a strip at the center vertex and skips strips of three
vertices or less. Buffers retain capacity between draws.

In the two-microphone replay a temporary probe recorded the mode, count
and each 48-byte vertex just before the staff's OpenGL uploads.
All 6,336 draws and 267,562 vertices matched the reference byte for byte
(12,893,664 bytes). All four loading frames, 76 browser and search
frames, 66 staff frames, 132 single-mic, silent, two-mic and results
frames and 414 instrument frames also matched. Instrument replay state
matched on guitar, drums and dance.

Linux passed 268 Rust tests on stable, release and 1.88, 61 library
tests without default features and Clippy. Linux release, ASan/UBSan
and MinGW under Wine each passed 301 desktop tests. The sanitizer
build completed 1,000 reload cycles. Wine passed 263 Rust tests and a
song run. Both macOS archive slices matched.

### Shader blocks and OpenGL diagnostics

The Rust display code defines the four uniform records and computes their
offsets once using the driver's alignment. A 16-byte alignment requires
368 bytes. A 256-byte alignment requires 800. The C++ adapter checks
record sizes and offsets at compile time. The nested draw diagnostics
reuse names and checkpoint buffers on each render thread and format
the parent chain only on error. A temporary desktop probe triggered
five invalid-enum errors at different nesting levels. The original and
ported desktop logged the same five messages after removing timestamps.

All 59 stereo frames, four loading frames, 66 staff frames, 132 vocal
and results frames, 414 instrument frames and the 12,893,664-byte
two-microphone vertex capture matched the reference. Linux passed
270 Rust tests on stable, release and 1.88, 63 library tests without
default features and Clippy. All 301 desktop tests passed on Linux
release, ASan/UBSan and MinGW under Wine. The sanitizer build completed
1,000 reload cycles. Wine passed 265 Rust tests and a song run. The two
macOS archive slices matched.

### Window transform stacks

Rust stores the active shader matrices and nested projection, model and
color transforms per window. Each native scope still issues its own upload
when entering and leaving. A seeded comparison of 10,000 products of
arbitrary 4×4 matrices matched all 640,000 bytes. A second probe recorded
the offset, length and contents of every uniform update during two-mic
staff draws. The first run exposed a signed-zero difference in 312
centered views. Restoring the full eye-space product matched all 1,800
updates and 175,104 bytes of payload. A regression test checks the sign.

Stable, release and Rust 1.88 passed 272 tests each. Clippy passed with
warnings denied. The library passed 65 tests without default features.
Linux release, ASan/UBSan and Windows under Wine passed 301 desktop tests
each. The sanitizer build also completed 1,000 reloads. Wine passed 267
Rust tests on a full rerun after a Wine connection reset, and the song
run exited successfully. Both macOS archive slices matched.

### Scene transforms and lyric colors

The game now uses Rust transforms directly for album covers, reflected
textures, stars, the rotating menu tint, the dance highway, drum jumps,
the guitar neck, 3D objects and the camera mirror. Rust also prepares
premultiplied lyric colors and the negative sentinel that disables
recoloring. This removes GLM from the build and packaging requirements.
The optional webcam code passed a syntax check against OpenCV 4.10
headers on Linux. No physical camera was available.

A standalone C++ probe in the reference checkout used a fixed sequence
of 10,000 sets of six floats. Each set produced a translation, a scale,
a diagonal tint, a positioned object, cover, star, hue rotation and neck.
The sequences included zero offsets, negative zero angles and alternating
drum jumps. Both debug and optimized Rust matched every bit of the
5,120,000 bytes. The two-mic uniform and vertex captures matched again.
The original and mixed game produced the same 59 stereo, four loading,
132 vocal and results, 66 staff, 414 instrument, 76 browser and 177 menu,
folder and playlist frames.

Stable, release and Rust 1.88 passed 274 tests each and the core without
default features passed 67. Clippy passed with warnings denied. All 301
desktop tests passed on Linux release, ASan/UBSan and MinGW under Wine.
The sanitizer run completed 1,000 reloads. Wine passed 269 Rust tests
and a song run. Both macOS archive slices matched.

### Frame timing after the GLM removal

Six rounds ran all launch orders of three Linux release builds. The
desktop used SDL offscreen, software OpenGL, two rasterizer threads,
640×360 and a simulated 48 kHz device. Each trial ran on four fixed
logical CPUs. Times below are medians of the six runs' statistics in ms.

| Workload and revision | Median | p95 | p99 |
| --- | ---: | ---: | ---: |
| Singing screen, original C++ | 4.180 | 4.933 | 5.231 |
| Singing screen, 525cc1ee | 4.196 | 4.970 | 5.396 |
| Singing screen, 8f4af9b4 | 4.254 | 5.054 | 5.481 |
| Intro, original C++ | 6.175 | 6.590 | 7.035 |
| Intro, e85699cf | 6.293 | 6.845 | 7.270 |
| Intro, 8f4af9b4 | 6.285 | 6.610 | 6.980 |

The singing probe timed 340 draws per run after 40 warmups, waiting for
OpenGL before and after each draw. It cycled through five staff positions
and repeatedly jumped in the song. The intro probe summed six rounded
profiler checkpoints for each of 360 frames after 60 warmups. The mixed
build still trails the reference at the median in both workloads.
These timings do not establish hardware GPU performance or input latency.

### Live song charts and web identity

`library::Chart` owns the song metadata, timing, vocal parts, band and
dance tracks. Header parsing and cache restoration populate the same
state. Dropping notes clears live tracks while keeping the header and
probed duration. The cache keeps its original floating point BPM and
duration conventions. Rust builds search bytes and web snapshots and
matches incoming requests against live song identities.

On Linux, 26,449 chart records and 204 tempos matched the original.
Five paired runs over 512 songs matched 13,365 browser records, 10,240
timestamp messages and the JSON cache. All eleven sort medians improved.
Two orders had higher p95 times (42.70 vs 35.82 and 52.10 vs 45.16 µs).
Browser, voice, menu, duet and instrument comparisons matched all 674
frames and 1,800 shader uploads. An audio run matched 317,440 samples.
The sanitizer desktop completed 1,000 reloads and three passes over 32
songs while serving 360 local queries with six damaged cache entries.
The virtual device reported underruns during competing builds and none
in the isolated run.

### Desktop log rotation

`src/logging/file.rs` owns the buffered log files, startup rotation,
five generations of history and the 3 MiB limit on main log messages.
The C++ logger still queues and formats messages. Reading the profiler
filename no longer rotates an open file. If either log cannot be opened
the remaining destinations continue independently. Failed renames leave
the active file intact.

On Wine with a Windows 11 prefix, a second process held the existing
`infolog.txt` open with read and write sharing but no delete sharing.
The previous package displayed a fatal rename error and truncated the
file. The replacement loaded a song and exited normally with exactly the
same pre-existing log bytes. The Windows Rust test also exercises reopening
after releasing the handle. Native Windows testing is still needed.

The desktop reads stderr in blocks of up to 4096 bytes. Rust reassembles
lines, filters the logger's own output and classifies indented error
continuations. Fragment tests preserve arbitrary bytes and the original
treatment of an unterminated final line.

### Chart parsing and replay state

The Rust chart keeps the last successfully detected source format. Cached
headers have unknown format until parsing, which matters for INI preview
timing. Loading a header preserves parser errors. Dropping notes resets
status and per-play warnings without losing the broken-song flag, Big
Rock Ending, original random index or timestamp. The host still supplies
the native random draws and file clock values. On Linux, 280 Rust tests
passed on stable, release and 1.88. Both Linux and MinGW under Wine passed
301 desktop tests. All 26,449 chart records and 204 tempos matched.

### Windows 11 x64 portable build

Run `mise run windows:build` on x86-64 Linux. The cross preset enables
FFmpeg webcam capture, PortMidi hardware input and the web server. The
staged directory is `build/windows-x64-linux-install`. Copy the directory
as a unit and run `Performous.exe` from it. The installer provides both
lowercase and original-case DLL names to CMake during discovery on Linux.
Only the runtime files are installed. The default cross preset uses the
C compiler and skips the native comparison executable. To build the
comparison executable separately from the same checkout, install the
extra tools and configure a test tree with the same target.

```sh
python win32/mingw64/linux-deps.py --with-tests
cmake --preset windows-x64-linux -B build/windows-x64-tests -DBUILD_TESTS=ON
cmake --build build/windows-x64-tests --target performous_test
```

The releases from `6ede8e57` and `f208c53e` ran under Wine with the version set
to 11, no development DLL search path and no data root override. With
both existing log files held open by other processes, the game preserved
their contents, loaded a song, entered singing and exited normally. A
subsequent unlocked launch rotated the logs and entered singing again.
Those releases used the C++ host. Physical Windows audio,
MIDI, camera, controller and GPU checks remain open.

Linux passed 281 Rust tests on stable, release and 1.88, 68 core tests
without the web feature and 302 desktop tests including the new startup
case. The Linux sanitizer host passed the same tests and 1,000 reloads.
The Windows target passed 277 Rust tests and 301 GoogleTest cases under
Wine. It also reached test discovery in the blocked-log working directory.
Both slices of the universal macOS Rust archive matched. The reference
and Rust logs agreed on 8,002 diagnostic records after removing timestamps.

At `06fc0208` all 674 captured frames matched, including instrument
gameplay and duets. The `6ede8e57` mixer matched all 317,440 samples in
620 blocks. Under ASan/UBSan, three 32-song loads with six damaged cache
entries and 360 concurrent local queries rebuilt the reference JSON
after normalizing the fixture directory. Five paired 512-song runs
matched all 13,365 browser records, 10,240 timestamp messages and cache
bytes. All eleven p95 sort times improved in this run. Ten medians
improved and one moved from 8.50 to 8.51 µs. Tail latency varies between
runs, so repeat these comparisons on target hardware.

### Song collation

Rust keeps two byte strings per live chart. The first is ordered by
artist, title and native filename. The other reverses the first two
fields. Catalog lookups borrow the first field of each string using
its original byte length so embedded double underscores stay intact.
The native adapter still converts encodings and applies the current
locale and ignored-word rules. Cache and XML export rows are built in
Rust. Non-UTF-8 filenames remain usable for ordering on Unix.

All 282 Rust tests passed on Linux stable, release and 1.88. The Linux
desktop passed 302 tests. All 76 search and browser frames matched.
The 32-song export including a multilingual title, ampersand and cover
matched the reference XML, database and cache byte for byte.

The Windows 11 x64 build at `f208c53e` repeated both launch tests and
loaded English, French and Japanese folder and chart names. The ZIP and
extracted directory matched across all 725 files. All 278 Windows Rust
tests and 301 GoogleTests passed under Wine. Both macOS Rust slices
matched. The Linux sanitizer host passed the GoogleTests and repeated
1,000 reloads. The 512-song check matched all 13,365 records, 10,240
timestamp messages and the JSON cache. All eleven sort modes improved
at both median and p95 in this run. File-time sorting fell from 11.06 to
3.35 ms at the median and from 17.05 to 6.10 ms at p95.

### Remaining checks

Exercise native Windows and macOS builds with physical controllers, displays
and audio devices. The MinGW x64 cross-build, 301 Windows tests and a song
launch have been exercised through Wine. That leaves native drivers and
packaging unverified. Full visual equivalence across themes and screens,
long-running stability and end-to-end response time remain open.

### AVI gameplay and preview playback

The audio countdown or a negative video gap can put the renderer before
the beginning of a stream. The Rust frame queue holds the cursor at zero
until the first picture is due. Rewinding into the countdown still seeks
back to the start. The original unclamped cursor sent negative positions
to FFmpeg, which ended both reported AVI readers during gameplay.

Both sample videos use H.264 in AVI at 25 fps. The demuxer supplies decode
timestamps without presentation timestamps. Enabling FFmpeg's generated
timestamps made some decoded pictures appear to run backward. The Rust
timeline now pairs AVI frame slots with pictures in display order, gives
explicit presentation times priority and clears old slots on a seek. The
decoder drains pending AVI pictures before sleeping. Keep the existing
end marker on other streams. Draining every format changed 58 of the 164
reference frames in the FFV1 Matroska test. The narrower change matched
all 164 frames, including a rewind and fade.

Rust owns the frame metadata, buffer selection, conversion request and
queue handoff. The FFmpeg adapter checks the slice before writing RGB24.
The renderer returns the allocation after upload and updates existing
OpenGL storage when dimensions and internal format match. Keep the
padded texture aspect and clear padding if a frame gets narrower. Decode
keyframe dependencies without converting pictures that are already
outside the fade window.

The supplied files remain local. The reader delivered all 6,309 and
3,903 pictures at the expected timestamps on Linux. For desktop checks,
a 45-second test song opened the video at 30 seconds in the browser,
then started gameplay with a negative countdown. The old Linux build
uploaded 51 and 43 frames during seconds 31 through 34 of the preview
and no frames in gameplay. The updated Linux and Windows x64 builds
uploaded 75 consecutive frames per preview and 150 per game during
seconds 1 through 7. Both resumed after forward and backward seeks.
Windows ran under Wine with software rendering. A concurrent build
reduced the early 1080p gameplay result to 88 frames. The isolated run
delivered 150. Use the generated 25-frame fixture in testing/replays
for a portable regression test.

At `9b83c1a4` Linux passed 285 Rust tests on stable, release and 1.88,
303 CTest cases and all 302 desktop tests with the native sanitizers.
The changing-format desktop run also completed. Windows passed 281 Rust
and 302 desktop tests under Wine. Both macOS Rust archive slices matched
their individual builds. The portable Windows folder and ZIP matched
across 725 files. The portable app opened and entered a song with both
log files locked and in a separate run with Unicode song names.

### Frame control and input delivery

At `e2fba520` Rust sequences the desktop frame, profiling, event delivery,
rendering and pacing. The host still handles SDL, OpenGL, exceptions and
the browser lock. A scripted run through the browser, gameplay, seeks
and reload recorded 2,938 frame profiles. A 620-block audio capture
matched all 317,440 reference samples. In four alternating runs of 420
software-rendered intro frames each after 60 warmup frames, the median
of the run medians was 7.13 ms on the reference and 7.20 ms on the port.
The corresponding p95 values were 7.99 and 8.12 ms and p99 values were
9.63 and 8.64 ms. This leaves action and frame performance parity open.

At `8be64ed4` joystick and MIDI events enter the same Rust input path as
keyboard events. Source and event descriptions matched 66,049 reference
strings across axis, hat, key and MIDI input. Keyboard replay matched
89,055 device and 2,317 navigation lines. Hardware profile replay matched
3,277 device events and 4,531 messages with the default XML, then 2,865
and 4,356 with overrides.

Linux passed 288 Rust tests in stable debug, release and Rust 1.88 builds,
303 CTest cases and 302 native tests with ASan and UBSan. The format
change playback run exited normally. Both macOS Rust archive slices
matched the individual builds. Windows x64 under Wine passed 284 Rust
and 302 desktop tests. The release app entered gameplay with log files
locked and with Unicode song names.

### Live music, artwork and MIDI

In `a7af4917`, `099324c2` and `02b15e55`, the live chart owns its song
stems, video, cover, background and MIDI paths. The browser snapshots
the stems before loading controller notes. Preserve empty entries, the
14 JSON slots and the separate priority order for discovery. The stage
queues fades and bends together. The adapter opens the streams in lexical
order and preserves the platform's hash order for floating point addition.
Rust indexes cover textures by native path. The screen owns the GL
objects. MIDI header and gameplay loading reopen the file independently.
The host still runs charset detection for lyrics and title case for sections.

The 32-song export matched the original cache, song list and database.
All 317,440 samples in the audio replay and 26,449 chart records matched.
Guitar, drums and dance each matched 38 menu frames, 100 gameplay frames
and 100 score checkpoints. Stable and Rust 1.88 debug builds and the
release build each passed 297 Rust tests on Linux. Clippy passed with
warnings denied. Linux passed 303 CTest cases. Windows x64 under Wine
passed 293 Rust tests, including drive-relative, rooted and absolute
media names, and 302 native tests. Both macOS Rust archive slices
matched the separate builds. The portable Windows folder and ZIP at
`02b15e55` matched across 725 files. Log sharing and Unicode song entry
also passed.

The updated media lookup still opened both supplied clips in gameplay.
The Linux desktop delivered 150 consecutive uploads per clip in the
six-second gameplay sample. Preview delivered 72 and 75 frames in three
seconds. The two slow 1080p uploads took 38 and 59 ms on software GL.

### Movie uploads, texture decoding and live note import

In `920ec458` Rust selects the pixel transfer and storage reuse rules.
The full-width movie quad only needs levels through the first mip no
wider than the canvas. The stereo path retains the complete four levels.
Shrinking the window during pause can extend the existing texture.
The nine tested widths from 320 to 3840 produced identical RGBA pixels
on a 640 by 360 OpenGL canvas with the full chain, the reduced chain
and after extending level zero. The Matroska fade and rewind comparison
matched all 164 frames. In `e6d97dec`, Rust owns the texture worker
including shutdown. The host still decodes individual files and applies
finished textures on the render thread. All 23 queue tests passed ten
successive runs.

With the two user-supplied H.264 AVI files, the Linux and Windows x64
(Wine) probes each delivered 75 consecutive frames per clip in preview
from seconds 31 through 34 and 150 per clip in gameplay from seconds 1
through 7, excluding the upper endpoints. On Linux software GL, median
preview upload time fell from 6.81 to 5.93 ms at 1080p and from 3.27
to 1.73 ms at 720p. Under Wine it measured 3.92 and 1.59 ms. These
are isolated samples. Physical Windows GPU and long-session measurements
remain open. The uninstrumented portable executable also opened both
songs, entered gameplay, handled forward and backward seeks and exited
normally. Neither supplied file belongs in the repository or release.

In `2b4bf2f3`, `src/library/import.rs` assembles the live UltraStar,
StepMania, SingStar XML and INI chart data. Preserve lexical track IDs
when assigning XML melodies and combine duet syllables before individual
normalization. Previous singers' corrections must still be logged when
a later part fails. The reference comparison matched all 26,449 chart
records including 204 tempo entries and all 32 songs in the database,
cache and XML export. Linux passed 303 CTest cases and 303 Rust tests
on stable, Rust 1.88 and release. Clippy passed with warnings denied.
Windows x64 under Wine passed 299 Rust tests. Both macOS Rust archive
slices matched their individual builds.
The desktop passed 302 tests under Wine and 302 with Linux ASan/UBSan.
Playback of the changing-format song completed under the sanitizers.
The Windows portable folder and ZIP at `2b4bf2f3` matched across 725
files. The locked log and Unicode folder launch tests passed under Wine.

### Directory scans and the resampled audio queue

`8dbc6480` moves the cache index construction and cancellable directory
walk into the Rust library. The scan invokes the host on the loader
thread to open native song objects, handle file timestamps and publish
the result under the existing locks. Repeated paths still publish
repeated rows. The last duplicate cache entry wins. The 32-song database,
cache and XML export matched the reference.

In `6738f40d`, the Rust reader accepts a borrowed block of stereo samples
from FFmpeg, retries conversion once when the source format changes,
updates the timeline and writes to the ring. An empty converted block
can advance the clock even when no samples are written. A skipped input
frame only updates the stream timestamp. The 620-block mix comparison
matched all 317,440 samples. The C++ sanitizer build passed 302 tests,
100 repetitions of the ten decoder cases, changing-format playback and
360 concurrent local song queries during reloads. The virtual ALSA
device logged underruns under concurrent load. This run checks stability.
It does not establish hardware latency or glitch-free audio.

### Asynchronous logging

`b1893bba` removes the spdlog dependency. Rust formats records and routes
them through one bounded queue to the terminal, infolog and profiler.
The desktop adapter still supplies formatted application messages,
stderr descriptors, local clock conversion and native Windows console
writes. Keep the two distinct profiler formats and the default NOTICE
fallback for WARN. The profiler receives its own messages before
the first FPS toggle and adopts the shorter timestamps once attached.

The pre-change and ported Linux binaries ran `--audiohelp` with TRACE,
DEBUG, INFO, NOTICE, WARN, WARNING, ERROR, OFF and an invalid value.
All nine matched on stdout, stderr, infolog and profiler after replacing
only clock times and temporary folder names. Four concurrent senders
delivered 3,600 messages to both files with exact counts. Rotation
preserved the previous file byte for byte. Stable, 1.88 and release
each passed 307 Rust tests, Clippy passed with warnings denied, and
Windows x64 passed 303 Rust tests under Wine. Linux passed 303 CTest
cases. Windows under Wine and the Linux sanitizer build each passed
302 desktop tests. Both macOS Rust archive slices matched the separate
builds.
The Windows x64 probe linked with the `b1893bba` test build checked
both AVI files in full. At 25 frames per second every decoded timestamp
matched the expected frame index divided by 25 within 1 nanosecond.
The first clip returned 6,309 frames and the second 3,903 frames. The
portable ZIP and extracted copy matched on all 725 files. The Windows
build entered gameplay with both log files open in another process
without changing either file. It also entered a song from the Unicode
folder set and shut down normally. Both supplied clips were visible
behind the notes and lyrics in the packaged game. Forward and backward
seeks completed without a logged FFmpeg error.

### Camera capture

At `51a40181`, Rust owns webcam selection, the fallback to device zero,
VGA negotiation, the frame loop and the join. Keep creation, reads and
destruction of the native object on the same thread. OpenCV still
supplies BGR pixels and the optional MPEG writer. The adapter compiled
with and without SAVE_WEBCAM_VIDEO using the Windows SDK. The desktop
mock exercised the fallback, a failed frame, a disabled writer, pause
and a higher resolution in 100 consecutive repetitions. Linux passed
305 CTest cases. Physical camera and writer behavior on each supported
platform remain open.

### Desktop startup and settings

In `c32c7f38` the Rust CLI owns early exits, log messages, configuration
overrides and mode selection. PortAudio still starts before configuration
because the backend list depends on it. The audio help path returns before
applying folder or device overrides. The joystick utility emitted the same
14 keyboard records as the reference. The nine early-exit cases matched
the preceding desktop including stderr. Unlike the pre-port executable,
the current desktop can print help and version without initializing audio.
For guitar, drums and dance, each set of 38 menu frames, 100 gameplay
frames and 100 gameplay states matched the reference.

In `42fa88f6` live text, list and option settings and both default layers
remain in Rust. Keep raw native path bytes until XML serialization.
The folder picker uses the host's narrow path for the configuration
and the filesystem spelling for browsing. Recheck the live list before
adding or removing a directory because a reset can invalidate menu rows.
The replay matched all 59 frames in each of the intro, folder, playlist
and settings screens and all four saved XML files. The 32-song library
produced identical cache, database and song list output.

### Audio device startup

In `a4f2ad86`, Rust interprets each device rule, selects the backend
and device, checks channel counts, and decides which microphones and
output to connect. The host opens and starts PortAudio streams. If opening
fails, a fallback rule can claim the channels. If starting fails, keep the
device and its assignments until shutdown, as in the original host.
The desktop tests exercise both cases, unsupported options, missing
devices and insufficient outputs. The two-stem audio comparison matched
317,440 samples in 620 blocks. At nine console log levels, audio help
output, stderr, infolog and profiler logs matched after normalizing clocks
and temporary folders. Physical device behavior still needs native tests.

Linux passed 314 Rust tests on stable, release and Rust 1.88 and 310 CTest
cases. Clippy passed with warnings denied. The Windows Rust suite passed
310 tests under Wine. The Linux sanitizer host passed 309 cases and a
format-changing video with seeks and reloads. Both macOS Rust archive
slices matched their individual builds.

### Diagnostic capture and controller dispatch

At `17b3a6cf` Rust owns the diagnostic pipe, line reader and shutdown.
The host attaches the native standard stream descriptors. Six captures
each on Linux and Windows under Wine exercised 128 KiB writes, split
lines and an unterminated final line. Nine console logging levels matched
the previous output after normalizing paths and clocks. The Windows
package also entered gameplay with the active log and profiler files
held open by another process.

At `cb46c964` Rust routes hardware events including the first contact
with a joystick or MIDI device. The scripted keyboard and navigation
run matched 89,055 records and 2,317 diagnostic lines. Default and
custom mappings matched 3,277 and 2,865 device records respectively,
as well as 4,531 and 4,356 messages.

### Song previews, window changes and gameplay timing

At `a872c259` the browser owns the playing stems and preview start
time. Take the snapshot before loading notes, since the notes pass
can discover more stems. A finished preview restarts even if the
next entry has the same files. In two scripted browser runs with the
audio clock fixed, the selection states and all 76 frames matched the
original. Tests cover jukebox mode and clearing stale beat information.

At `d509c1bf` Rust consumes SDL window events and coalesces resize
requests. The last measured windowed position is distinct from the
position saved on a move event. macOS maximize and restore change the
fullscreen preference and can arrive separately from a resize.

At `900d88e8` gameplay takes the playback state after the instrument
pass, checks the prompt after the progress bar and tests results expiry
after drawing the timer. The instrument replays matched 38 menu frames,
100 gameplay frames and 100 score states apiece for guitar, drums and
dance. Linux passed 310 desktop tests and 326 Rust tests on stable,
release and Rust 1.88. Clippy passed with warnings denied. Both macOS
Rust archive slices matched. The Windows portable build passed 309
desktop tests under Wine including the video regression fixture. Both
supplied AVI files decoded to the end with all 10,212 presentation
timestamps checked on Linux and under Wine. Wine also passed 322 Rust
tests. These are local test inputs and remain
outside the package and repository history.

### Live parser dispatch and pixel buffers

In `35ad15bf`, `src/library/parser.rs` selects the source encoding,
runs header and notes passes, discovers media and imports MIDI lyrics,
instruments and sections. The shared locale adapter supplies ICU text
and translations. Diagnostic records survive a failed import and are
reported before the native song exception is raised. A comparison of
15 valid, incomplete and malformed inputs matched the preceding build
on all 22 outputs including exception text and line numbers. The original
chart comparison matched all 26,449 rows including 204 tempo entries.
Cache, database and exported song list matched for 32 songs.

In `0b97315b` the decoder reuses buffers from frames skipped during
catch-up and cleared during seeks. The pool releases storage at end
of stream. In a 20-frame allocation test at 1920 by 1080 touching one
byte per page, the two median refill times dropped from 21.33 and
20.12 ms to 0.19 and 0.63 ms after warmup. This isolates allocation
and page faults, excluding decoding and GPU transfers.

In `8a9aea58` Rust owns the rasters passed to Cairo, OpenGL and the
texture worker. Cairo draws directly into the Rust allocation. Keep
premultiplied blending for text and straight alpha for uploads from
the queue. The original 164-frame video replay matched byte for byte,
including the fade and rewind. The three instrument replays also matched.
With the two supplied AVI files, the Linux desktop presented 75 sequential
pictures per three-second preview sample and 150 per six-second gameplay
sample. Median and 95th percentile upload times were 6.07 and 7.94 ms
in preview and 5.51 and 7.48 ms in gameplay for 1080p. For 720p they
were 1.72 and 2.33 ms in preview and 1.63 and 2.13 ms during play.

Linux passed 331 Rust tests on stable, release and Rust 1.88, Clippy
with warnings denied, 310 desktop tests and 309 sanitizer tests. The
six MIDI fixtures passed 100 parallel repetitions each after `dfddec8a`
isolated their temporary files. Both macOS Rust archive slices matched
and 327 Windows Rust tests passed under Wine.

Four paired Linux menu runs recorded 420 frames each after warmup.
The median of the runs' median, p95 and p99 frame times was 8.92,
10.03 and 11.12 ms on the reference and 8.69, 9.76 and 10.28 ms on
the port. This measures the menu with software rendering. Hardware
input latency and performance across other screens remain open.

### Remote controls, language changes and cache reloads

In `f4525151` Rust handles the desktop's remote control requests,
replies and playlist notifications. The native host still owns the
dispatcher thread and access to live screens. All 21 captured responses
matched the reference. Ten sorts, ten filters and 100 concurrent
searches returned the expected lists from a 32-song library. The Linux
sanitizer build also handled 360 queries during refresh. The Windows
package from this commit passed 309 desktop and 328 Rust tests under
Wine. It displayed both supplied movies during gameplay and returned
all 10,212 frames from the decoder in timestamp order.

In `1c32a097` a single Rust language table drives displayed names,
saved IDs, system-locale selection and fallback. An in-progress ICU
conversion retains the locale it started with across menu changes.
The original desktop and the port agreed on 37 captures of language
selection, translated menu text and case conversion. Four settings
files and all 59 captured menu frames were byte-identical. Stable,
release and Rust 1.88 passed 334 tests, Windows under Wine passed 330,
and both macOS archive slices matched. Linux passed 310 desktop and
309 sanitizer cases.

In `1040cb7a` Rust reads or rebuilds the song cache, scans the configured
roots in order, counts published songs and controls export and cache
replacement. The loading thread and live Song construction remain in
the desktop host. A regression test rebuilds invalid JSON, visits the
same folder through two configured paths and cancels the next scan.
The prior complete cache survives and the cancelled scan skips export.
The desktop's exported song list, database and cache matched the
reference for 32 songs, as did the remote control responses.

### Packet acceptance, platform defaults and database ownership

`1075540f` transfers container timing policy and ReplayGain reporting
to Rust. A failed send must leave the AVI timestamp queue alone. A test
decoder rejects a packet at zero seconds, accepts one at two seconds and
returns its picture during the drain. The previous reader dated that
picture at zero. The corrected test passed 100 repetitions. Linux and
Windows under Wine both returned 6,309 and 3,903 ordered pictures from
the two supplied clips. The portable Windows executable displayed the
movies behind the singing notes and lyrics, including after a seek.
All 725 installed files matched the ZIP. Linux passed 336 Rust tests
and 311 desktop tests. Windows under Wine passed 332 Rust and 310
desktop tests. Linux ASan/UBSan passed 310 desktop tests. The macOS
arm64 and x86_64 Rust slices matched their individual archives.

The virtual Linux audio device reported underruns during simultaneous
builds and a library refresh test. In a separate comparison with the
compiler idle, all 317,440 interleaved audio samples matched the original
for playback, fades and seeks. Neither run logged an underrun.

In `fa0baa61` Rust selects the platform shortcut modifier and PortAudio
defaults and constructs the macOS bundle paths. Native CoreFoundation
queries now release their objects on return. Rust supplies the sorted
backend list and formats the diagnostic tree in device order. All 14
lines of audio help, 89,055 keyboard device records and 2,317 navigation
log lines matched the reference. The controller mappings also matched
with and without local overrides. Stable, release and Rust 1.88 passed
339 Rust tests. Windows passed 335 Rust tests under Wine.

`11aefa25` moves loaded profile and high-score rows into their Rust
stores. Database serialization reads song status under the catalog
lock. A replaced song still on screen cannot mark the replacement
broken. Linux passed 312 desktop tests and 311 sanitizer cases. The
32-song export, database and cache matched the original with missing
and duplicate player IDs, a broken song, non-ASCII names, tied scores
and one score below the threshold. In this comparison the port also
accepted an empty picture element. The reference crashed on that element
so its input omitted it. Both inputs produced the same saved database.
The guitar, drums and dance comparisons matched 38 menu frames, 100
gameplay frames and 100 score states apiece.

### Movie uploads and desktop input

At `661004c3`, Rust chooses the filters and tracks when the image mode
or mip limit changes. OpenGL keeps per-texture wrapping and filtering
between frames. The byte order of each upload is still explicit. All
164 reference video frames matched, including fades and rewind. In both
local AVI files, the Linux trace recorded 75 consecutive frames from
31 to 34 seconds of preview and 150 from 1 to 7 seconds of gameplay.
Separate audio and video trace labels showed one seek per stream on
rewind. With compilers idle, the earlier Windows `1075540f` trace under
Wine also delivered every frame in those intervals for both files.

Four paired intro runs, each with 60 warmup frames and 360 measured
frames on Linux software rendering, gave the following medians across
runs for the sum of the six frame profiler checkpoints.

| Build | Median (ms) | p95 (ms) | p99 (ms) |
| --- | ---: | ---: | ---: |
| Original | 9.025 | 10.365 | 11.275 |
| `661004c3` | 8.677 | 9.900 | 11.205 |

One pair had slower timings for the port. These measurements cover the
intro screen on this host. They do not measure display or input latency.

At `79cfc21f`, the desktop passes Rust navigation actions directly to
all eight screens. The practice and instrument screens consume the same
Rust event queues owned by the input router. Rust resolves first presses,
join attempts and practice samples, including releases, repeats and
wrong buttons in a batch. The replay generator sends the same event
type, preserving the unassigned button for rejoin.

The original and port matched across 89,055 keyboard device and
navigation records and 2,317 log entries. Simulated hardware matched
3,277 records and 4,531 messages with the supplied mappings, then
2,865 records and 4,356 messages with an override. The guitar, drum
and dance replays each matched 38 menu frames, 100 gameplay frames
and 100 score states. Linux passed 345 tests on stable, release and
Rust 1.88, Clippy with warnings denied, 312 desktop tests and 311
sanitizer tests. The Windows Rust suite passed 341 tests under Wine.
Both macOS Rust archive slices matched the separate architecture builds.

### Song-select beat analysis

In `5bd9dac6` the Rust output owns the pending queue. If the browser
requests beat detection, the loading thread reserves one buffer for the
background stem. The first ready block copies the same mono samples
at the same preview volume. The mixer hands off the buffer and continues
starting the song in that block. A Rust worker runs the original aubio
detector in 768-sample hops with a 1,536-sample window. Only a complete
batch reaches the originating preview. Replacing a preview cancels and
joins its worker on the loading thread. A retry while waiting for another
stem cannot enqueue a second analysis. The UI can receive beats after
playback starts. Live timing depends on how much PCM has arrived at the
preload check.

With a 43-second synthetic click track and a steady tone, eight starts
gave the same 368 beat timestamps and 4,096 first-block samples as the
synchronous detector. With the compiler idle, the median duration of
the first 256-frame stereo callback went from 45.94 ms to 1.61 ms.
The slowest of the eight new callbacks took 6.37 ms, still above one
5.33 ms block at 48 kHz. A separate 620-block mix against the original
matched all 317,440 samples. The native regression test runs the real
aubio loop on the same input as the asynchronous worker. Linux passed
313 desktop and 312 sanitizer cases. Stable, release and 1.88 passed
347 Rust tests each. Windows under Wine passed 343 Rust tests.

### Music startup, track changes and controller bursts

`6b9f9270` moves opening music stems and effects into Rust. The host
supplies stems in the native map iteration order so simultaneous samples
are still added in the same floating-point order on each platform.
`8f53d6f5` moves preview downmixing to the detector thread. The loader
touches the reserved pages. The audio callback copies the interleaved
samples once and passes the preview volume along with them. The worker
converts one hop at a time, keeping both divisions in their original order.

In another eight-start comparison the synchronous callback took a median
51.50 ms, the first asynchronous version 1.67 ms and the stereo handoff
1.57 ms. The latter peaked at 2.74 ms idle and 7.49 ms with competing
compilers. All 368 beats and 4,096 first-block samples matched. The
multi-stem mix matched the original across 317,440 samples. The test
machine does not guarantee real-time deadlines under load.

`ddfc64c9` lets the texture worker decode an alternate instrument neck
before a track switch. Visible requests have priority. Only the actual
texture can claim the decoded pixels for the normal upload pass. This
addresses a late Bass image under load without moving the change to an
earlier frame. Under load each instrument matched 38 menu frames,
100 gameplay frames and 100 score states in the replay.

`43805c4b` drains queued log records in order, then lets the writer
sleep for 250 microseconds after controller bursts. The input thread
still supplies the original timestamps. In six alternating single-core
keyboard runs all 89,055 device and event records matched. For the
3,425 handled keys per run the median, p95 and p99 were 4.50, 8.21
and 26.23 microseconds on the original and 0.46, 1.27 and 4.41
microseconds on the new build. These measurements cover dispatch and exclude physical
device latency.

The Windows 11 x64 portable build at `43805c4b` matched all 725 files
between the ZIP and extracted copy. Both user AVIs played in preview
and behind the note graph in this package under Wine. Both full decoder
runs returned all 6,309 and 3,903 frames on both Linux and Windows.
Launch reached gameplay while the log files were held open and with
Unicode song paths. Linux passed 314 CTest and 313 sanitizer tests.
Stable, 1.88 and release each passed 352 Rust tests. Windows under
Wine passed 313 desktop and 348 Rust tests. The macOS Rust archive
slices matched individual builds for Intel and Apple silicon.

### Frame uploads, preview ownership and chart diagnostics

`bfe7812d` compares the actual matrix and color bits when restoring
transform state. Newly created shaders still receive the full state.
In six alternating runs on the same software renderer, each with 60
warm-up and 360 measured intro frames, the original median, p95 and
p99 were 8.97, 10.355 and 11.13 ms. The previous build measured 8.90,
10.095 and 10.785 ms. The new build measured 7.89, 9.045 and 9.57 ms.
The comparison matched 177 menu, folder and playlist frames, 164 movie
frames, 114 instrument menus and 300 gameplay frames and score states.

`cc091c4c` moves shortcut edits to the Rust settings controls. All
677 measured fields matched the reference, including control limits.
`69cf49b2` keeps the preview, pending beat results and selection lifetime
in Rust. Both the browser and the stage open video from the same chart.
Eight preview starts matched all 368 beat timestamps and 4,096 initial
samples. In a separate idle run the longest first callback took 1.98 ms.

The Windows build at `69cf49b2` returned all 10,212 AVI frames through the
chart reader under Wine. In an instrumented idle run both AVIs uploaded
75 consecutive frames at 31–34 s in the browser and 150 at 1–7 s on
stage, at the source rate of 25 fps. Parallel compiles still caused skips.
These samples measure frames uploaded to the renderer. They exclude
hardware display timing and physical Windows device latency.

`08c108e1` retires the duplicate C++ numeric and chart text helpers.
Seventy native utility cases are now covered by grouped Rust cases.
The comparisons check the returned values, including opposite extreme
values. The old direct check of the floating-point overflow flag is
absent from the safe Rust suite. All 65,536 joystick axis values, 89,055
keyboard records and the controller replays with both maps matched.

`b8fba2ce` reads, detects, decodes and parses a chart in a single Rust
operation. The reader keeps correction records and diagnostics local.
Only the failure line and warning flag return to the native exception
adapter. File display, decimal formatting, character conversion and
translated labels still use native services. The same two TXT loads
produced byte-identical missing-file, overlap and transposition messages.
The movie comparison matched all 164 frames across fade and rewind.
Linux passed 246 desktop tests and 245 with ASan/UBSan, followed by
playback with format changes and seeks. Rust passed 361 selected tests
on stable, 1.88 and release, and 357 on Windows under Wine. These runs
exclude the web and HTTP integration suites. Both macOS archive slices
matched the corresponding single-target builds.

The Windows 11 x64 package at `b8fba2ce` passed 245 desktop tests under
Wine. All 725 files matched the extracted copy. Both launches with open
logs and with Unicode song names reached gameplay and exited normally.
The Windows reader delivered 6,309 frames in 33.69 s and 3,903 in 9.37 s.

### Stage mixing, duet timing and library scans

`cbb1d80f` keeps translated instrument names and mix storage on the
stage. A frame queues the gain and optional bend together. Track names
are shared with the audio queue and survive a screen change. In six
alternating pairs of six-stem runs on one CPU, each timed batch prepared
and consumed 100,000 command sets. The median fell from 496.5 to 381.5 ns
per set and p95 from 539 to 412 ns. This isolates command handling.
It excludes rendering, decoding, actual PCM mixing and device latency.

`39411e11` chooses the combined or solo timing track in Rust, resolves
pause and duet selections, and handles guide tones, Home and section
seeks on the Rust output. A section seek borrows the actual section.
The desktop resets the lyric cursors only on Home and backward seeks.
The desktop replay matched all 52 duet frames and selection states,
677 shortcut fields, 114 instrument menus and 300 gameplay frames and
score states. The stereo comparison including guide tones and rests,
fades, pause and effects matched all 317,440 samples. Linux passed 246
desktop and 245 sanitizer tests, including a separate live playback
check after the suite. Rust passed 366 selected tests on stable, release
and 1.88, and 362 on Windows under Wine. Both macOS archive slices matched.

`ab22c848` keeps traversal events, timestamp decisions and scan messages
in Rust. The platform file clock still compares against existing cache
timestamps. Only nonzero matching timestamps can reuse a live song.
Publishing a duplicate still holds the browser lock through header capture
and database insertion. A two-pass scan with valid charts, an invalid
chart and editor backups matched both cache files and both normalized
logs. The comparison removes per-run times and temporary profile paths.

`2fb2ee15` reads the chart directly for cover selection, instrument
icons and category filters. Search still treats cached drum subtracks
as guitar parts, while the icons only show actual guitar channels.
Both 38-frame browser replays matched the reference, including filter
and selection states. A 512-song library matched 13,365 lines of sort,
filter and selection results and 10,240 file-time records. Linux passed
246 desktop tests and 245 with ASan/UBSan. Stable, Rust 1.88 and release
each passed 368 selected Rust tests. Both macOS archive slices matched.

The Windows 11 x64 portable build at `2fb2ee15` passed 245 desktop
and 364 selected Rust tests under Wine. Launch with locked logs and
Unicode song paths reached gameplay. All 725 packaged files matched.
The AVI reader returned 6,309 frames in 36.89 s and 3,903 in 11.69 s.

### Playlist actions, results and score entry

`41f7cc3c` applies playlist popup commands to the live queue in one
operation. If the selected song disappeared, a failed play request
leaves the menu available. A replay matched 59 frames, the selection
and queue state at each frame, and the resulting configuration file.

`cd11fe1e` keeps stable end-of-song standings in a Rust board shared by
the results and player screens. The draw loop reuses the bar positions,
labels and formatted numbers. The player screen advances through this
same order and saves the full difficulty-specific track. A fixed-clock
OpenGL run at 640 by 360 matched all 60 frames against the previous
desktop, including tied guitar and bass results, drums and dance.

`eab2351d` deliberately changes the empty sorting-ignore list. The old
builder emitted an incomplete regular expression and could prevent
database loading. With no ignored words Rust keeps the original title
and artist. The desktop test switches from ordinary words to a custom
expression to an empty list and back. Nonempty lists keep the native
delimiter and matching rules.

`c9838917` removes the native high-score store and copies of score rows.
Rust checks admission again on save, including level, the full track
name, minimum and the top-sixteen cutoff. A desktop test loads and saves
a real database file and checks the exact score panel with local date
formatting, tied scores and an unknown player. The query-limit, XML and
invalid-entry checks now run as Rust tests. All 60 results frames and 59
playlist frames still matched. Linux passed 244 desktop tests, 243 with
ASan/UBSan and a separate playback run. Stable, Rust 1.88 and release
each passed 375 selected Rust tests. The arm64 and x86_64 Rust slices
of the macOS universal archive matched the separate builds.

The Windows 11 x64 portable build at `c9838917` passed 243 desktop
and 371 selected Rust tests under Wine. Launch with both logs in use
and a separate library with Unicode names reached gameplay. All 725
packaged files matched. Unpaced reading of the two supplied AVIs
returned 6,309 frames in 25.46 s and 3,903 in 6.27 s. Separate runs of
the packaged game showed both movies in preview and behind gameplay
lyrics and exited normally. These checks use Wine and virtual devices.

`850f72a0` keeps the player picker in Rust, including selection after
filtering, paging, duplicate-name lookup, picture paths and creation of
new profiles. The host resolves theme pictures and uses the existing ICU
collator. An offscreen replay with five profiles exercised arrow keys,
paging, searching for Zoë, cancellation, Unicode backspace, creating Ava
and entering four scores. All 55 frames matched the previous desktop.
Saved XML matched after excluding only the wall-clock save timestamps.
The desktop passed 241 tests after the move of profile tests to Rust.

### Instrument sessions and visible notes

`b7eb7a95` collects guitar and drum frets, hit animation state and fill
markers in one Rust pass. A pinned Linux release benchmark used twenty
two-fret chords at eighth-second intervals and sampled times from 1.000
to 1.995 seconds. Eight alternating pairs of runs yielded 96 timed
batches per version with 10,000 frames per batch. The checksum of fret
positions, opacity, scale, color, cap and whammy matched. Median time per
frame preparing these notes fell from 1,195 to 800 ns and the 95th
percentile from 1,237 to 877 ns. This excludes GL submission and audio.

`fc97dfa0` computes the dance beat strip, arrow heads and tails, judgments
and clock stops in Rust. `5f9c2419` runs the live dance session, including
input, rejoining, streaks and reports. The small native step sort preserves
the platform's ordering of equal end times. The portable Windows package
at this revision passed 240 desktop tests under Wine. Both supplied AVI
files played in preview and behind gameplay lyrics. The Windows reader
returned 6,309 frames in 20.35 s and 3,903 in 7.07 s without pacing.

`f8802256` runs the corresponding guitar and drum session in Rust. Holding
a button still precedes routing the event through the menu. A drum release
is recorded but cannot score a strike or repeat an effect. Whammy uses
the desktop random stream shared with sound effects and rendering. Both
native engine classes have been removed. The replay reader exercises
the Rust scoring models directly. Both patched autoplay graph sources
compiled separately.

Across guitar, drums and dance, all 114 menu images, 300 gameplay images
and 300 gameplay states matched the original desktop. The temporary
comparison harness injects extra flames, kick and timing flashes using a
test-only build that exposes those Rust effects. The normal Linux build
passed 241 tests and the C++ sanitizer build passed 240 plus a playback
run with changing video dimensions. The selected Rust suites passed 384
tests on Linux stable, Rust 1.88 and release. Clippy passed with warnings
denied. The Windows Rust suites passed 380 tests under Wine. Both slices of the universal macOS Rust archive matched the
separate builds. Native Mac application and hardware checks remain open.

### Live filtering and text presentation

`0780f734` filters a library snapshot and prepares borrowed metadata
keys in Rust. Re-sorting starts with the visible order. Refreshing starts
with directory traversal order. The host still supplies ICU searches,
file times, score lookups and Windows path comparisons. On the 512-song
Linux fixture, all 13,365 ordering and selection lines, 10,240 time
records, both sets of selection states and 76 browser images matched
the original desktop. All eleven median sort times were below the
recorded reference medians in a nine-repetition run. The release build
passed 241 tests and the C++ sanitizer build passed 240 plus playback.
The Windows package passed 240 desktop tests under Wine. Both supplied
AVIs appeared in preview and during singing. All 10,212 decoded frames
were returned in order.

`fad5f5ec` keeps both the text cache and the lyric row positions in Rust.
The cache key includes the concatenated bytes and number of parts.
Changing only syllable boundaries preserves the cached textures, while
their zoom factors change on every frame. Native Pango and Cairo consume
borrowed slices on a cache miss. `e369798f` removes the duplicate desktop
style structure. The Rust theme supplies the Pango font settings, Cairo
line styles, alignment and initial coordinates. The SVG position treats
the center and middle anchors differently even though Pango centers both.

After each change, all 382 replay images matched the original desktop.
These cover 66 regular singing frames, 132 in the two karaoke modes with
progressive highlighting, 52 duet menu frames, 56 frames with a tone or
silence, 48 forced-score frames and 28 frames with two microphones.
A pinned CPU comparison with the previous text path used eight alternating
pairs of runs. Each version had 96 timed batches of 10,000 frames per
line length. The sum of all text dimensions, centers and zoom factors
matched exactly. Results in ns per cached line exclude glyph rendering,
GL drawing and audio.

| Parts | Previous median | Rust median | Previous p95 | Rust p95 |
| --- | ---: | ---: | ---: | ---: |
| 18 | 477.5 | 161 | 602 | 214 |
| 42 | 1,066.5 | 355 | 1,339 | 400 |

### Instrument animation and score presentation

`16b7590b` moved lane centers, widths, neck limits, popup placement and
timers into the Rust instrument overlay. The score board owns its slide
animation. The last native AnimValue and PlayEvent headers were removed.
Both patched autoplay graphs compiled. Temporary tests forced overlapping
bonus, solo, countdown, streak and stop messages. All 200 guitar and
dance frames, 114 instrument menu frames and 60 score frames matched the
original desktop.

Linux passed 241 desktop tests. The C++ ASan/UBSan build passed 240 and
played through changing video dimensions, two seeks and reload. The
selected Rust suites passed 393 tests each on stable, 1.88 and release
and 389 on Windows under Wine. Clippy passed with warnings denied. Both
macOS Rust archive slices matched the separate builds.

The Windows x64 package passed 240 desktop tests under Wine. All 725 files
matched staging. Both local AVI samples appeared in the song browser and
during gameplay and both runs exited normally. The Windows reader returned
6,309 frames from video.avi in 24.19 s and 3,903 from video2.avi in 7.28 s
in an unpaced decode under Wine. This measures throughput only.

### Live settings and resource paths

`bfb14b7e` joins schema metadata, ranges, display, edits and the two reset
layers in the Rust Item. Menu availability no longer copies every choice.
`8af99420` visits settings in key order and collects the values for XML
in Rust. Audio backend labels map to PortAudio IDs independently of menu
indices. Each audio or language change runs before the next setting is
read. C++ still invokes the devices, localization and shader code.

`1edf41b2` publishes immutable search path snapshots from Rust. Concurrent
lookups keep the old directories while a new list is published. DATADIR
expands against the previous snapshot. Windows still locates roaming
application data through the native known-folder API. The host retains
weak canonicalization and filesystem comparisons.

After each change, all 236 menu, path, playlist and settings frames and
their navigation states matched the original. Four saved files around
the reset shortcut matched byte for byte. The 512-song sort comparison
matched all 13,365 selection and ordering lines and 10,240 time records.
Linux passed 241 desktop tests, with 240 and a changing-resolution replay
passing in the C++ sanitizer build. The selected Rust suites passed 398
tests on stable, 1.88 and release and 394 under Wine. Clippy passed with
warnings denied. The universal macOS Rust archive matched both thin builds.

### Desktop startup, controller shortcuts and drawing

`543ad47d` resolves stage commands in Rust after device registration so
a player joining with Start cannot also trigger another Start action.
The Rust stage applies the shortcut modifiers and pause and help rules.
The singing, instrument and results captures matched all 756 reference
frames and their recorded states.

`dc3200d3` defines the OpenGL context requests, high-DPI flags and window
placement in Rust. Each zero coordinate keeps SDL's undefined position
for that axis. Rust builds the anaglyph quads. All 59 stereo frames and
states matched. The test driver reported the same context release
attribute warning on both builds.

`6334015c` gives the Rust instrument panel reusable storage for the
keyboard hints and calculates row positions, opacity and arrow placement.
All 114 instrument menu and 200 gameplay images and states matched.
`14cd8e62` moves the joystick test loop and the shared SDL joystick
translation to Rust. The 14 keyboard records and the 111 simulated input
records matched with the default and custom controller files.

`4a3a148c` gives Rust ownership of the desktop session from sample
loading and screen creation through frame updates, the last settings
save and destruction. The native host still constructs SDL and graphics
objects and supplies the draw and event operations. All 236 menu, path,
playlist and settings frames and states matched, as did four saved XML
snapshots and the 59 stereo frames.

`a142eb1a` batches loading markers, instrument icons, flame sprites and
meter segments. Rust expands each strip in the order 0, 1, 2, 2, 1, 3 to
preserve winding and sprite order. A full loading bar takes one draw
call instead of 21. The four isolated loading frames, 76 search and
picker frames and 300 guitar, drum and dance frames matched byte for
byte. The instrument comparison forced the flame, meter and kick effects.

Linux passed 241 desktop tests. The C++ sanitizer build passed 240 and
completed a changing-resolution replay with keyboard seeks and reload.
The selected Rust suites passed 405 tests on stable, 1.88 and release
and 401 on Windows under Wine. Clippy passed with warnings denied.
The universal macOS Rust archive matched both thin architectures.
The Windows x64 build passed 240 desktop tests under Wine and a separate
startup check with both log files locked. Both AVIs appeared in the
packaged game during song selection and singing. All 725 files in the
portable directory matched the ZIP. Both desktop decoders returned all
6,309 and 3,903 pictures from the two local AVIs. The Windows reader
under Wine took 21.50 and 5.83 seconds and Linux took 20.29 and 5.81
seconds. Those are decode times for the complete videos.

### Microphone routing, vocal sessions and opening previews

`de72acc3` constructs capture routes in Rust before starting each
PortAudio stream. The callback receives the interleaved buffer and the
Rust capture routes share the sample rings with practice and scoring.
Rust publishes all monitor resamplers together after device setup.
Mixing retains the music, pass-through, sample and synth order. The
desktop now passes the entire stereo block to Rust. The old analyzer
and ring buffer adapters are gone. Their test cases run in Rust.

The 620-block comparison, including the guide, rests, effects, fades,
track controls, pause and replacement playback, matched all 317,440
floating point samples. Linux passed 214 desktop tests and 213 with
sanitizers. Rust passed 410 tests on stable, 1.88 and release and 406
under Wine. The separate microphone comparison checked every sample of
six stereo blocks against the previous pass-through sequence.

`1e7a6609` removes the native scoring engine. Rust joins the selected
parts to the microphones, owns the worker, stops it before grading and
applies final updates on the render thread. The Rust microphone palette
also supplies the audio settings grid. The host still preserves platform
hash iteration order for the columns. All 59 grid frames and states
matched. The 382 singing frames matched after both changes, including the
duet menu, timed pitch and silence, two microphones, results and karaoke.
The deterministic pitch comparison uses an isolated build with injected
readings. Linux passed 208 desktop tests, and Windows under Wine and the
Linux sanitizer build each passed 207. Rust passed 412 tests on stable,
1.88 and release and 408 under Wine.

`b048a68b` moves duration caching and probes to Rust. If the preview is
missing a cue and duration, the browser can use the container duration
from the newly opened backing decoder. It checks the file against the
chart after note loading. This keeps the original duration even if the
stream changes format or other stems run longer. Explicit previews,
jukebox and INI cues skip the lookup. Playlist-only queries still use a
zero-rate probe. Failed probes and durations below a second can be retried.

Opening a local 43-second click track took a median 34.52 ms with a
separate probe and 17.57 ms with reuse over 15 alternating pairs after
warmup. Both chose the five-second cue. Eight preview starts with a fixed
cue matched all 4,096 samples and 368 beat timestamps from the original.
The 76 browser and 59 playlist frames and states matched. Linux passed
210 desktop tests and Linux with C++ sanitizers and Windows under Wine
passed 209. Rust passed 414 tests on stable, 1.88 and release and 410
under Wine. Clippy passed with warnings denied and the macOS universal
Rust archive matched both thin builds at all three revisions.

## Song loading, browser snapshots and screen input

The chart owns its original folder and filename bytes as of `cddebc11`.
The Windows adapter retains a native path for filesystem comparison.
`091b9a0e` selects the header, note and reload passes in Rust. Reloading
keeps the existing chart if the new header fails. After header replacement
a note error belongs to the new chart. Tests exercise both failure points
and the warning left by an ignored note error.

In `fec44fc6` Rust classifies global shortcuts and the remaining screen
events. The native poller lends text bytes only until the next SDL poll.
Controllers still see every event first. Screens still receive releases,
motion and quit events so ordinary activity can cancel automatic selection.
The original and port matched on 76 song browser frames, 236 menu and
settings frames, four saved configuration files and 55 player entry frames.
The two controller configurations matched on device events and logs.

The Windows 11 x64 portable build at `fec44fc6` passed 212 desktop tests
under Wine. The ZIP matched all 725 installed files. Both log files were
held open in a launch test that reached gameplay and exited normally.
The portable game displayed both user AVIs in preview and gameplay. A
Windows reader test decoded 6,309 and 3,903 frames. A separate instrumented
build uploaded 75 consecutive frames per clip in preview seconds 31–34
and 150 in gameplay seconds 1–7. Both resumed after forward and reverse
seeks. This covers Wine with software rendering. Native Windows hardware
and driver measurements are still outstanding.

In `0aa8384d` the Rust browser owns the live rows and their ordering.
A failed search takes a fresh snapshot without clearing the loader's
change flag. Sorting commits the replacement only when it succeeds.
The 512-song comparison matched 13,365 order and selection records and
10,240 time records. All 11 sort medians were lower than the reference
in this run. The picker and typed search still matched all 76 frames.

At this revision Linux passed 214 desktop tests and Linux with C++
ASan/UBSan passed 213. The changing-resolution playback, reload and
seek run exited cleanly. The local Rust suites passed 418 tests on stable,
1.88 and release and 413 under Wine. Clippy passed with warnings denied.
The universal macOS Rust archive matched the arm64 and x86_64 builds.
The macOS game still needs native runtime testing.

### Controller polling, the song browser and replay verification

The Rust controller code in `100c36c8`, `ad85f7f2` and `cd4d6b50` enumerates
and opens MIDI inputs, identifies joysticks, installs profiles and polls for
notes. It examines one packet per port on each pass and restarts after
delivering a note. The port order, ignored messages and timestamps matter.
An absent device filter differs from an explicitly empty one. All shipped
expressions run in Rust. Custom expressions outside the Rust regex syntax
can use the desktop matcher in `game/controllerfilter.cc`.

Each revision matched 4,260 simulated controller records, 8,863 log
records across two configurations and 14 joystick utility key records.
Physical MIDI interfaces and controllers still need checking.

In `200f08d9` and `c73eefc3`, Rust selects automatic previews and applies
navigation, searches, sort changes and settings to the live browser. The
desktop keeps the song alive while previewing it. The search and picker
comparison matched all 76 frames and states. The 512-song sort comparison
again matched all 13,365 order and selection records and 10,240 time
records. All 11 sort medians were lower in that run.

The recorder in `45d2cf10` picks the chart by folder. In `e020f2bb` Rust
verifies every player's state in every recorded frame, checks the original
14 hashes and tests detection of altered guitar and dance scores. The
first few frames of a new recording can precede the audio clock. The
recorder writes those times as JSON null. Replay restores the missing
clock as NaN. A fresh hard dance recording matched the original chart,
settings and all 290 scripted inputs. Its frame rate differed from the
checked-in recording, so the scores from the two recordings differ.
Replaying the same new recording with the original and the port matched
all 6,402 frames, including 34 before the clock started. The final score
was 4,155 with a longest streak of 145.

At `e020f2bb` the local Rust suites passed 424 tests on stable, 1.88 and
release, and 419 Windows tests under Wine. Clippy passed with warnings
denied. Linux passed 212 desktop tests and 211 with C++ ASan/UBSan.
Playback with resolution changes, keyboard seeks and reload exited
normally. The macOS universal Rust archive matched the two individual
architectures. The Windows 11 x64 portable package passed 211 desktop
tests under Wine. Its 725 files matched the staging copy. Startup with
both log files held open, Unicode song paths, preview and gameplay with
both user AVIs all worked. The Windows reader delivered every frame of
both clips with its expected timestamp.
A separate timed Windows build at the same revision delivered 75 of 75
frames in preview seconds 31–34 and 150 of 150 in gameplay seconds 1–7
on each clip. Both resumed after seeks. The idle run logged no audio
underruns or FFmpeg errors.

### Catalog, scores and singing startup

`a4bf1152` links the live chart to the persistent song ID in Rust. Matching
keeps the original byte lengths, ICU case comparison and lowest-ID tie
break. ASCII comparisons and exact matches stay in Rust. The regression
case with a repeated ID, accented names and double underscores passed
before and after the change. The 512-song browser matched all 13,365
ordering and selection records and all 10,240 time records. Each of the
11 median sort times was lower than the original in that run.

`95d027d9` gives the Rust scorebook ownership of the player profiles,
high scores, database file and failed-load flag. Saving takes a snapshot
of the catalog, releasing its lock before writing the XML. The desktop
still resolves picture paths and supplies ICU decoding, the current score
threshold and localized numbers and dates. The reference and port both
kept the original database intact after rejecting an invalid score during
restore. Player entry matched all 55 frames and saved records. Linux
passed 215 desktop tests and 214 with C++ ASan/UBSan. The run with a
resolution change, seeks and a reload exited normally. Both individual
macOS Rust archives matched their slices in the universal archive.

`333f4781` moves the load sequence, readiness and controller gating into
the Rust singing stage. It selects the countdown after reading all chart
tracks. Removing a temporary test chart after browsing it caused the
original desktop build to abort on entry after a file-open error. The
port returned to the browser. Restoring the file allowed the same song to
start and exit normally. Keep this recovery behavior for stability.
The instrument recorder patch applied and its desktop binary linked.

In `4a71a8bf` Rust assigns the display tracks, builds the ordered list of
singer names, checks whether microphone scoring can start and finishes
the scoring worker before the results slide in. With no microphone or
no visible vocal track, the existing results survive until the next
scoring session. The comparison matched 66 staff, 52 duet, 28 simulated
pitch, 28 silent, 48 forced results, 28 multiple-microphone and 132
karaoke frames. The audio device screen matched 59 frames. Linux passed
215 desktop tests and the local Rust suites passed 428 tests each on
stable, 1.88 and release. Clippy passed with warnings denied. The Windows
Rust suite passed 423 tests under Wine.

### Desktop texture layout

`a698a27f` removes the native Dimensions and TexCoords types. Window,
screen, text and instrument code use the Rust layout and UV rectangle.
Changing a local alignment preserves the current screen origin. A fresh
rectangle for a staff element or lyric fragment starts at the center.
The before and after probes matched all 243,840 bytes of position and
texture coordinates for 3,048 rectangles across three screen heights.

The original and port matched 236 menu and settings frames, all four
configuration snapshots, 76 search and picker frames, 55 player entry
frames, 382 singing frames and 59 audio device frames. In six alternating
software-rendered intro runs per binary, the medians of the median, p95
and p99 frame times were 6.393, 6.940 and 7.310 ms for the original
and 5.555, 6.115 and 6.400 ms for the port. Each run used 60 warmup and
360 measured frames, with two Mesa software rasterizer threads. This
comparison covers the intro on this Linux host.

Linux passed 215 desktop tests and 214 with C++ ASan/UBSan. Seeks,
reloading and resolution changes exited cleanly. The local Rust suites
passed 429 tests on stable, 1.88 and release and 424 under Wine. Clippy
passed with warnings denied. The macOS universal Rust archive matched
the two single-architecture builds.

The Windows 11 x64 portable build at this revision passed 214 desktop
tests under Wine. All 725 files in the ZIP matched the installed files.
The locked-log and Unicode song path runs reached gameplay and exited
normally. The game showed both supplied AVI files in preview and behind
the notes in gameplay. The reader delivered all 10,212 frames at the
expected timestamps. On an idle system a separate instrumented Windows
build showed 75 consecutive frames per clip in preview seconds 31–34
and 150 in gameplay seconds 1–7. Both resumed after forward and reverse
seeks without FFmpeg errors or audio underruns.

### Live instruments, controllers and settings

* `994b7cd1` positions lyric rows, score bars, singer text and device
  icons in Rust. Replayed 382 singing frames, 59 audio device frames,
  55 player entry frames, 114 instrument menus and 60 results frames.
  All matched the original pixels.
* `49ed61a9` shares the XML reader and declared encoding detection.
  A desktop test restored a Latin-1 player name. `6486019b` combines
  bindings and routing in a single controller state and loads shared
  definitions before user overrides. The SDL and MIDI comparison matched
  4,260 device records, 8,863 diagnostic lines and 14 keyboard records.
  The menu and player comparisons matched 367 frames and all four saved
  settings snapshots.
* `d212b176` owns the band in Rust. The native graphs still render
  individual parts. A four-player probe checked removal before lane
  placement, menu handling during joins, engine/draw order, score cutoff
  and stable ties. All 114 instrument menu and 60 results frames matched.
  The autoplay generator patch applied, compiled and linked.
* `e9abe879` selects the output location in Rust and removes the user
  override after successful promotion of system settings. A failure test
  kept the user file intact when the system path was blocked. Linux passed
  215 desktop cases. The menu, folder, playlist and settings runs matched
  all 236 frames and four settings XML snapshots.

For `d212b176`, the local Rust suites passed 439 tests on stable, Rust
1.88 and release, plus 434 Windows tests under Wine. Clippy passed with
warnings denied. Linux passed 215 desktop cases, and ASan/UBSan passed
214 plus the playback and seek check. The universal macOS Rust archive
matched both architecture builds. Native Mac gameplay remains untested.

The root Windows package from `d212b176` matched all 725 staged files.
It passed 214 desktop cases under Wine, startup with locked logs, and
playback from Unicode directories. The two supplied videos were visible
in song selection and gameplay. Both Windows and Linux readers returned
6,309 and 3,903 frames at the expected timestamps. A timed Windows run
under Wine recorded 75 consecutive frames per clip in preview seconds
31–34 and 150 in gameplay seconds 1–7, with playback resuming after
forward and reverse seeks. No audio underrun or FFmpeg error appeared
in that run. Native Windows hardware still needs a playback check.

### Desktop events, playback and player entry

* `6edd6f1c` moves SDL event dispatch to Rust. Song selection, singing
  and player entry still receive non-key activity. Other menus can skip
  events they ignore. In four paired trials with 128 text and pointer
  pairs per frame, the median event pass took 10.35 µs compared with
  14.18 µs at `d7ed6e21`. Empty polls took 6.19 µs compared with
  5.71 µs. The volume, fullscreen, screenshot and dialog actions matched.
  Six alternating intro runs with software Mesa, 60 warmup frames and
  360 measured frames gave median and 95th percentile frame times of
  5.51 and 5.87 ms compared with 6.23 and 6.65 ms. These measurements
  cover the intro on this machine. Other screens need separate timing.
* `28a852e2` puts stream ownership, microphone routing, callback state
  and shutdown in Rust. Stop every stream before closing any, including
  handles whose start failed. The native adapter still calls PortAudio.
  All 317,440 output samples matched the reference byte for byte with
  two stems and guide tones. All 441 frames matched across the staff,
  duet, device screen, microphone, results and karaoke comparisons.
  The Linux desktop passed 215 tests and the sanitizer build passed
  214 plus the video seek and reload run. Both slices of the universal
  macOS Rust archive matched their individual builds.
* The portable Windows build at `28a852e2` passed 214 desktop tests under
  Wine. All 725 packaged files matched staging. Startup succeeded with
  locked logs and playback succeeded from a Unicode path. The supplied
  AVI files were visible at song selection and during play. The Linux
  and Windows readers returned 6,309 and 3,903 ordered frames. Both
  timed builds showed 75 consecutive frames per clip in preview seconds
  31–34 and 150 in gameplay seconds 1–7. Forward and backward seeks
  resumed and neither timed run logged an audio underrun or FFmpeg error.
  Both Windows runs used Wine. No user videos are in the package.
* `632c83dd` and `0c3e3b83` move player filtering, award submission and
  the localized text and portrait selection into Rust. ICU still handles
  locale matching. Check qualification after awarding the prior score
  because a tie can fill the last available place. Replaying search,
  cancellation, player creation and backspace produced identical records
  and all 55 reference frames.
* `a29e45d5` parses fresh headers and restores cached charts in the Rust
  loader. Keep the saved random index, rebuild localized keys and reuse
  the same live song when a second folder includes a cache hit. Fresh,
  stale and valid cache runs with malformed files and overlapping folders
  matched the previous build's logs and JSON in four comparisons. The
  local Rust suites passed 450 tests on stable, Rust 1.88 and release,
  and 445 under Wine. Clippy passed with warnings denied.
* `824c138b` gives each accepted scan ownership of its folder list and
  completion signal. Rejecting a second request leaves the active scan
  alone. Cancellation still suppresses publication of the finished
  notice. Four cache comparisons matched the pre-migration loader, and
  the two new tests exercise failed thread startup, changing paths,
  overlapping requests and shutdown. The desktop still starts and joins
  the native thread because live song handles are shared with C++.
  Local Rust suites passed 452 tests on stable, Rust 1.88 and release
  and 447 under Wine. Linux passed 215 desktop cases. The sanitizer
  build passed 214 plus video playback, seeks and reload. The universal
  macOS archive matched both single-architecture builds. All 725 files
  in the Windows package matched staging. Under Wine, 214 desktop
  tests passed. Separate startup checks also passed with locked
  logs and a Unicode song directory.

### Display setup, text and vocal rendering

* Window setup, attribute checks, resize and fullscreen transitions run
  in `display::surface`. The desktop backend owns the SDL handles. Keep
  the order of context creation, attribute queries and surface refresh.
  Seventeen recorded window operations matched the previous host, including
  oversize correction and two fullscreen transitions.
* Rust owns the shader stage and program lifetimes. Detach linked
  stages before releasing them, keep locations with their program, and
  rebuild the handles when toggling stereo. Tests cover failed compile
  and link, cleanup, binding and reset. The Mesa stereo replay matched
  59 of 59 frames even with eight additional shader resets.
* The text renderer keeps the uploaded textures and the last phrase
  together. Identical bytes retain the existing syllable boundaries.
  After a failed upload the next draw retries the entire run. The same
  cache is used for score labels and lyrics. Selected menu labels stay
  separate from the per-theme option cache. Native Pango and Cairo still
  measure and rasterize glyphs.
* Rust owns the live singer views in track selection order. Capture
  pause state before the instrument pass and determine layout after
  that pass. Skipping considers each singer's next unqueued phrase.
  Clearing views before dropping song notes keeps the borrowed track
  references valid. Seeking resets the lyric cursors.
* Linux replays matched 367 menu, setting, path, playlist, input and
  player selection frames, 114 instrument menu frames and 60 results
  frames after the text cache change. After moving the singer views,
  all 441 staff, duet, audio device, microphone, score and karaoke
  frames matched, including both karaoke modes and five staff positions.
* For `2271a35f`, Linux passed 218 desktop tests. Rust passed 458
  local tests on stable, 1.88 and release, plus 453 under Wine.
  The Linux sanitizer build passed 217 desktop tests and playback
  with seeks and reload. The macOS universal Rust archive matched
  the two thin builds. The Windows build passed 217 desktop tests
  under Wine, including a separate launch check with locked logs
  and a song directory with Unicode names. All 725 packaged files
  matched staging. Both desktop readers decoded 6,309 and 3,903
  frames from the supplied AVI files.

### Song loading, audio and stage controls

* `10deffe0` moves encoding choice, byte order marks and preservation of
  already-valid bytes into Rust. ICU and CompactEncDet still supply the
  conversions and detection. The desktop comparison covered embedded NUL,
  malformed text, case expansions, right-to-left text and concurrent reads.
* `b756b1e9` resolves resource roots, missing path tails and display names
  in Rust. On Linux and Windows under Wine, 33 resolution cases and 44
  display names matched the filesystem reference. The early-startup case
  also matched on Linux. Cold and cached scans retained the same records.
* `35031af6` moves screen registration, deferred screenshot requests and
  transitions into the desktop runtime. Take the pending screen before
  calling exit or enter. Both callbacks can queue the next request.
  `b0faad82` moves the logo, flash, dialog and loading layers to Rust.
  All 59 dialog frames and the corresponding timing records matched.
* `b17aeca9` opens music stems and effects, starts previews and handles
  fades in Rust. Open in file order, then mix in the original platform's
  hash iteration order. A small native ordering adapter still supplies
  those indices. On Linux all 317,440 samples matched the C++ mix across
  620 blocks with crossfades, pause, guide tones, effects and separate
  track levels. Median processing time in one idle run went from 40.4
  to 6.8 microseconds per block. This measures the mixer only.
* `22761202` moves artwork dispatch, file reads, PNG decoding and the
  premultiplied SVG cache to the Rust worker. A damaged entry falls
  back to rendering and is replaced. JPEG, WebP and SVG still use the
  desktop codec libraries. The pixel test compares the original RGB
  padding and RGBA channels. All 367 menu and input frames, 59 dialog
  frames and 59 stereo frames matched after this change.
* `b8080ac9` drives song startup through short borrows of the live stage.
  Progress can dispatch input. Keep input blocked until the last progress
  update. Choose the countdown after loading the full chart. Report
  broken tracks even when the song is being abandoned. The desktop test
  simulates a camera error, chart failure and a subsequent successful
  start with instrument tracks.
* `a73b0c9e` positions the stage labels and progress bar and reuses the
  clock and song title buffers. The status timer advances only when
  its prompt is visible. The 441 singing, microphone and device frames
  matched after startup and again after the label changes.
* `06260e63` executes shortcuts and reloads in Rust. Apply changes before
  displaying their resulting value. A camera failure leaves its option
  unchanged. Releasing a key cancels the duet timeout without executing
  the shortcut again. Reload waits 500 ms before seeking back to the
  previous position. Restart leaves the new countdown alone.
* Through `06260e63`, 225 Linux desktop tests passed. The local Rust
  suites passed 470 tests each on stable, 1.88 and release, plus 464
  under Wine. Clippy passed with warnings denied. The C++ sanitizer
  build passed 224 desktop tests and a playback, seek and reload run.
  The macOS universal Rust archive matched both individual architectures.
  Native Windows and macOS hardware runs remain outstanding.
* The Windows 11 x64 desktop build of `06260e63` passed 224 tests
  under Wine. Launch checks covered both log files locked, ordinary
  rotation and Unicode song paths. All 725 portable files matched
  staging. The Windows reader delivered 6,309 frames from video.avi
  and 3,903 from video2.avi. Neither clip is in the package.
  With no parallel builds, both instrumented Wine runs showed all 75
  consecutive pictures in the three-second preview sample and all 150
  in gameplay seconds 1–7. Forward and backward seeks resumed playback.

### Live stage controls and instrument menus

* `b75e346a` and `49ffe181` handle device claims, button presses, pause
  and menu actions, grading and high score transitions in Rust. A join
  attempt precedes navigation. Preserve the two queued transitions when
  no record is earned in regular play. The Players request replaces
  Playlist before the screen changes.
* `8e935bb6` owns the microphone meters and practice display in Rust. With
  two synthetic microphone signals all 79 practice frames matched the
  original, including the opposite text anchors for the accidental and
  the note. All 441 singing and device frames matched as well.
* `18c51f28` lays out keyboard hints, arrows, comments and option labels
  in Rust. A stack adapter draws borrowed text. The animated width is
  still sampled twice and only the rows set the next frame's width.
  All 114 guitar, drum and dance menu frames matched.
* At `18c51f28` the local desktop suites passed 476 Rust tests each on
  Linux stable, 1.88 and release, plus 470 under Wine. Clippy passed
  with warnings denied. Linux passed 227 desktop tests. The native
  sanitizer build passed 226 tests and the changing-format playback,
  seek and reload run. Both slices of the universal macOS Rust archive
  matched the single-architecture builds.
* The Windows 11 x64 portable build at `18c51f28` passed 226 desktop
  tests under Wine. Launch checks included normal log rotation, both
  logs locked, and songs with Unicode paths. All 725 portable files
  matched staging and the ZIP. The Windows reader delivered every
  frame from both local AVIs (6,309 and 3,903 respectively).
  With compilation paused, both instrumented Wine runs showed all 75
  consecutive pictures at preview seconds 31–34 and all 150 at gameplay
  seconds 1–7. Both resumed after forward and backward seeks. Neither
  run logged an audio underrun or an FFmpeg error. This measures the
  local Wine setup. Native Windows and macOS checks remain outstanding.

### Stage drawing, browser captions and the desktop event loop

* `65b971f8` finishes the results pass and controls the fade, automatic
  part selection and overlay order in Rust. Grading creates the score
  window for the following frame. A pending screen change skips the
  remaining overlays. The 60 score window frames matched.
* `8524bfc4` prepares title, order and score text, jukebox artwork bounds
  and the instrument icon strip in Rust. The normal title puts the
  artist first. Jukebox puts the song first, with a newline.
* `43d513c8` handles keyboard input and drains controller actions from
  Rust. All events in the frame share one timestamp. Continue sending
  releases to the router even on screens that only use presses.
  The original and port matched with default and overridden mappings
  (2,247 and 2,013 output records, 4,531 and 4,332 log records). The
  joystick utility matched on 14 keys. All 485 menu, browser, player,
  input, dialog and stereo frames matched, as did four settings
  snapshots and the saved player records.
* `e913574b` stores both sets of views in the Rust stage. Release the
  views before unloading notes and textures. Test the help cutoff
  at −0.5 seconds and get the playback state before the instrument
  pass can toggle pause. All 441 singing and device frames, 79 practice
  frames, 76 search and selection frames and 60 results frames matched.
  The autoplay generator patch applied and linked.
* At `e913574b`, Linux passed 229 desktop tests. The sanitizer build
  passed 228 tests and the changing-format playback, seek and reload run.
  The desktop Rust suites passed 479 tests each on stable, 1.88 and
  release, with 473 under Wine. Clippy passed with warnings denied.
  Both architectures matched the universal Rust archive on the macOS
  cross build. A native macOS run is still needed.
* The Windows 11 x64 portable build at `e913574b` passed 228 desktop
  tests under Wine. Launch with both logs locked, subsequent rotation
  and Unicode song paths all reached gameplay and exited normally.
  The Windows reader delivered 6,309 frames from video.avi and 3,903
  from video2.avi. Neither clip is bundled. The 725 files in the ZIP
  matched the portable directory and staging.
  With no parallel builds, timed Wine runs showed all 75 consecutive
  pictures at preview seconds 31–34 and all 150 at gameplay seconds
  1–7 for each AVI. Both resumed after forward and backward seeks.
  Neither run logged an audio underrun or an FFmpeg error.

### Stereo passes, song export and instrument event queues

* `44e55a46` selects the stereo render path and submits the eyes in
  Rust. For anaglyph output, composite the left eye first and add the
  right. The OpenGL adapter restores blend and view state. All 485 replay
  images and 17 window and shader records matched the reference.
  In six alternating pairs on software Mesa, with 60 warmup and 360
  measured intro frames per run, median frame time changed from 6.135
  to 5.317 ms, p95 from 6.520 to 5.665 ms and p99 from 7.080 to
  5.985 ms. These timings cover the intro only.
* `378c9bac` exports a snapshot using a validated permutation in Rust.
  Release the catalog lock before creating artist sort keys. Keep the
  native collator and equal-key ordering for now. The 32-song export,
  cache and database matched the reference byte for byte.
* `9b7a1691` drains the claimed device queues in the Rust guitar,
  drum and dance sessions. Return control for sample playback or track
  changes before consuming the next input. Dance continues on the new
  chart during the same frame. All 114 instrument menu frames and 300
  live instrument frames matched, including 300 state records.
  Linux passed 230 desktop tests. The sanitizer build passed 229 and
  the changing-format playback, seek and reload run. The Rust desktop
  suites passed 481 tests each on stable, release and 1.88, with 475
  under Wine. Clippy passed with warnings denied. Both macOS slices
  matched the universal Rust archive.
* The `9b7a1691` x64 Windows build passed 229 desktop tests under Wine,
  plus a separate launch check with both logs held open followed
  by rotation on restart. Unicode paths reached gameplay. All 725 files
  in the portable folder matched the ZIP. Both user AVIs stayed outside
  the build. The Windows reader delivered 6,309 and 3,903 frames.
  With the build machine idle each clip showed all 75 consecutive
  frames over preview seconds 31–34 and all 150 over gameplay seconds
  1–7. Both resumed after forward and backward seeks. Neither timed
  run logged an audio underrun or an FFmpeg error. These are Wine
  measurements. A native Windows run remains to be verified.

### Instrument menus, singing frames and live feedback

* `516f0990` sends menu commands from Rust in navigation and fret
  order, then applies selection and refreshes the menu. Rejoining
  clears the player's readiness and queues the neutral event after
  existing input. The original and port matched across 114 instrument
  menu frames and 300 live frames with their state records.
* `8cfd147f` prepares video and controllers, handles stage events and
  sequences the singing screen in Rust. Video preparation uses the
  audio position. Only subtract the video delay for rendering. The
  border depends on the video dimensions after rendering. Read the
  paused state before the instrument pass for lyrics, and again
  afterward for the timer and results. The C++ adapter keeps the
  background transform scoped to one pass, including exception exits.
* At `8cfd147f`, the desktop passed 232 Linux tests, 231 with native
  sanitizers and the changing-format playback, seek and reload check.
  The Rust desktop suites passed 483 tests each on stable, 1.88 and
  release, with 477 under Wine. Clippy passed with warnings denied.
  Both macOS slices matched the combined Rust archive. Controller
  mapping and joystick output, 441 singing and device frames, 79
  practice frames and 60 score frames matched the original. The
  clock override used for captures now lives in a temporary Rust
  build. Link that same build into the silent replay as well as the
  pitch and forced-score probes. The autoplay patch applied and linked.
* Timed Linux runs of both user AVIs at `8cfd147f` again showed all
  75 consecutive frames at preview seconds 31–34 and all 150 at
  gameplay seconds 1–7. Forward and backward seeking resumed playback
  on both videos. Neither run logged an audio underrun or FFmpeg error.
* `3306f27c` replaces numeric guitar effect payloads with a Rust enum.
  Keep the original f32 precision for the timing meter. A missed pick
  consumes one platform random value before the next device event.
  A pad miss uses its own sample. Power, solo and streak popups stay
  in emission order. The 114 instrument menu and 300 live frames and
  all 300 recorded states matched. The Rust desktop suites passed 484
  tests on each Linux configuration and 478 under Wine. The Linux
  desktop passed 232 tests and the autoplay generator linked.
* `e440ef39` drives the guitar and drum neck passes in Rust. Reuse the
  session's visible notes, tail rows and vertices. Sample the live
  audio position for each sustain and keep its texture binding until
  the fret model is drawn. The original does not mirror drum fills
  in lefty mode. The OpenGL adapter keeps the original depth clear,
  texture lifetimes and shared random values for tail shake. The 114
  menu frames, 300 live frames and 300 states matched the reference.
  The Linux desktop passed 232 tests. The native sanitizer build
  passed 231 and the seek and reload run. Desktop Rust suites passed
  485 tests on stable, release and 1.88, with 479 under Wine. Clippy
  passed with warnings denied. Both macOS slices matched the combined
  Rust archive. The autoplay generator applied and linked.
* `03756153` renamed the background transform to avoid a macro in the
  Windows headers. The Linux rebuild passed 232 desktop tests.
  At that revision the Windows portable build passed 231 desktop
  tests under Wine. Launch with both logs locked, subsequent rotation
  and Unicode paths reached gameplay and exited normally. All 725
  entries matched the portable files. The Windows reader delivered
  all 6,309 and 3,903 frames. Both AVIs again ran at 25 fps in the
  timed preview and gameplay intervals under Wine and resumed after
  seeking in both directions. Neither timed run logged an audio
  underrun or FFmpeg error. Native Windows and macOS runs remain open.

### Dance, playlist and song selection

* `52236a87` moves the dance viewport, arrow and beat passes, counters,
  animated hints and instrument popups into Rust. The 114 instrument
  menu frames, 300 live frames and 300 state records matched the C++
  reference. Linux passed 232 desktop cases and the autoplay generator
  linked. The desktop Rust suites passed 487 tests in each Linux build
  and 481 under Wine.
* `40597392` drives playlist commands, title timing and drawing in Rust.
  Take the title snapshot before applying a pending edit, then acquire
  a fresh queue for the covers. Preserve both Continue help strings and
  the empty-library fallback. The Linux desktop passed 233 cases.
  The desktop Rust suites passed 488 tests on stable, 1.88 and release
  and 482 under Wine.
* `ca6e22b0` moves browser layers, cover order and transforms, jukebox
  titles, instrument icons and the playlist popup into Rust. The audio
  clock advances during a texture upload. Sample it separately for
  preparation, video, beat animation and jukebox captions. Clamp only
  the render time and preserve an unknown duration or position.
  All 485 menu, navigation, input, player entry, dialog and stereo frames
  matched at both browser revisions. The player replay must wait for
  a new last frame on each run or it can quit before saving scores.
  Linux passed 233 desktop cases. The native sanitizer build passed
  232 and the playback, seek and reload run. The Rust desktop suites
  passed 489 cases each on stable, 1.88 and release and 483 under Wine.
  Clippy passed with warnings denied and the x86-64 and arm64 macOS
  slices matched the combined Rust archive.
* The Windows x64 portable build at `ca6e22b0` passed 232 desktop tests
  under Wine. Launch with locked logs, rotation on the next launch and
  Unicode paths all reached gameplay and exited normally. All 725 files
  matched staging. The Windows reader delivered 6,309 frames in 19.36 s
  and 3,903 in 5.36 s. On Linux and in the Windows timing build under
  Wine, both clips produced 75 successive preview frames at seconds
  31–34 and 150 successive gameplay frames at seconds 1–7. They resumed
  after forward and backward seeks. The timed runs logged no FFmpeg
  errors or audio underruns. Native Windows and macOS checks remain open.
* `e1b23f88` moves the browser command effects, queue checks, preview
  replacement and playback startup into Rust. Normal Play checks
  for a parse error, then tests whether one song is queued. The Play
  option in the playlist popup appends the selection directly. Load
  controller notes before releasing the old preview. A late beat
  result still belongs to the pinned song. Linux passed 235 desktop
  cases and 234 in the instrumented build.
* `48d4589c` moves main-menu drawing to Rust. The width of the previous
  frame's widest visible title, including both margins, controls the
  highlight. A disabled setting dims the title only. Linux passed 236
  desktop cases and 235 in the instrumented build. At both revisions
  all 485 menu and screen frames matched the reference, the seek and
  reload run exited normally, and the two macOS Rust slices matched
  the universal archive. The desktop Rust suites passed 489 cases on
  stable, release and 1.88 and 483 under Wine. Clippy passed with
  warnings denied.
* The supplied AVIs were removed on request, including temporary
  playback copies. The last complete timing checks with both files
  were at `ca6e22b0`. The unmodified portable executable also displayed
  both previews and both gameplay backgrounds under Wine. The generated
  test fixture remains in testing/replays/reordered.avi.
  At `48d4589c`, synthetic H.264 AVI patterns with two B-frames and
  25 fps at 1920×1080 and 1274×720 delivered all 75 preview and 150
  gameplay frames per stream and resumed after seeks on Linux. No
  FFmpeg error or underrun appeared in the timing runs.

### Rust startup, preferences and live controls

* `013fb4fb` controls device assignment, restart and route verification.
  All 59 audio panel frames and states matched. `eac6bbe0` handles folder
  navigation without requiring UTF-8 for native preferences. `7bd09462`
  draws both portraits and routes name entry and score submission.
  The 485-frame screen comparison, settings files and player database
  matched. Linux passed 237 desktop tests and 236 with native sanitizers.
* `72edcaea` starts the game in game/main.rs and keeps NativeApplication
  alive through the Rust launcher. CMake builds the library and emits a
  separate entry object to keep the test runner's main independent.
  The 32 CLI comparisons matched exit codes and both output streams,
  including Unicode and non-UTF-8 arguments. Both macOS Rust archive
  and entry object slices matched their respective universal builds.
  Linux passed 238 desktop tests, 237 with native sanitizers and 493
  Rust desktop tests on stable, release and 1.88.
* `1e715e12` drops the SDL2main entry shim. The host calls SDL_SetMainReady
  before initialization. The x64 MinGW package passed 237 desktop tests
  under Wine, started from a Unicode path, and reached gameplay with both
  logs held open. All 725 files matched the staged release. Native macOS
  and Windows runs, including the MSVC entry setting, remain unverified.
* `da5c444d` routes configuration input through Rust, including shortcut
  modifiers and shader failure recovery. `193c10b4` resolves themes,
  languages and audio backends. Preserve the difference between the
  saved PortAudio host ID and the index of its name in the menu.
* `f684ae6b` replaces ConfigItem throughout the desktop with settings::Item.
  Rust validates typed reads, writes and edits. The native map still
  provides stable addresses for menu bindings. The original C++ tests
  moved to tests/settings.rs. All 19 settings tests and 50 related native
  tests passed. The preferences replay matched all 59 reference frames
  and four XML saves byte for byte.

### Song cache, audio, browser and SDL

* `da1e7084` captures the cache before publishing songs and refreshes it
  under the browser lock for repeated roots. Cold, warm and repeated-root
  loads produced 32, 32 and 64 songs with identical caches and XML exports.
* `8238b11b` enumerates PortAudio backends including newer IDs. The five
  native setup tests and 12 Rust checks passed. The audio help listing
  matched, including PulseAudio. `8418634a` shares inclusive cycling between
  browser sorts and filters. All 31 focused browser checks passed.
* `b4c3ac44` moves PCM conversion and Lanczos monitoring to Rust. All
  65,536 signed samples round-tripped. A 620-block live mixer capture
  matched all 317,440 reference samples exactly.
* `0b2a58d8`, `2529d7d2` and `5cd2a665` use the safe SDL2 API for
  video and joystick ownership, the window and GL context, input and
  joystick diagnostics. Linux matched 59 stereo frames and 76 input frames
  and their screen states. A virtual joystick exercised close and reopen,
  axes, buttons and hats. The event check also covered Unicode text,
  keypad keys, modifiers, mouse filtering and window position.
* `35311a38` links the SDL2 import library after the Rust archive. The
  Windows package identifies itself as `5cd2a665`. Under Wine, 45 focused
  tests passed and three launches reached gameplay, including Unicode
  paths and locked logs. All 725 files matched staging. Both architectures
  of the macOS universal Rust archive matched their individual builds.
* `b251a3a3` drains the worker before displaying the SDL fatal dialog.
  The logging test checks normal shutdown, rotation, raw exception bytes,
  ordered notices and the fallback when the logger is unavailable.

### Desktop ownership and library updates

* `95ffb359` puts MIDI stream ownership and polling in the Rust controller
  state. The adapter retains the platform iteration order. Three hardware
  tests passed. A Linux virtual joystick and two simulated MIDI inputs
  matched event delivery, scan order and close order on reopen and exit.
  The adapter also compiled with MIDI disabled.
* `262c3876` keeps a stable Rust audio session across restarts. The old
  worker exits and playback resets before device enumeration. Seven
  device and effects tests passed and `--audiohelp` matched the reference.
* `9c37165e` shares Rust charts with the browser, playlist and gameplay.
  Windows path sorting converts each path to UTF-16 once per row.
  Three store tests and 44 focused desktop tests passed. The Windows
  core, song browser and song item tests cross-compiled.
* `4ef16743` protects publication and consumption of the change flag
  with the store lock. `8d75b119` shares song IDs with the scorebook
  and checks eligibility again after the player selects a name.
  Focused store, catalog, score and desktop tests passed.
* `73948de2` runs scans and song list export on a Rust worker that joins
  on drop. The worker creates its own native locale and sorting adapter.
  The browser guard covers repeated-root updates and metadata snapshots.
  Sorting and file I/O run outside the guard. Ten Rust and 14 desktop
  checks passed. Cold, cached and duplicate-root scans returned 32, 32
  and 64 songs. All six JSON and XML files matched the Linux reference.
* `20d0c874` moves queue edits and cached playlist snapshots to Rust.
  A displayed frame retains its original chart handles through an edit.
  Twelve playlist tests passed, including concurrent edits and shuffle.

### Live settings, frame timing and drawing

* `26f84632` keeps texture callbacks on the display thread and joins
  the worker before destroying them. An upload failure still allows the
  rest of that batch to finish. The first exception retains its type.
  All 25 queue and artwork checks and three Rust queue tests passed.
* `693925a4` serializes codec activation in Rust. Probing and resampling
  stay outside the lock. Duration-only reads skip the resampler. The
  AVI/H.264 decoder keeps generated timestamps disabled. Seventeen
  desktop reader tests and five relevant Rust tests passed.
* `87de9304` draws browser, playlist and duet popups from borrowed
  labels. Use the previous frame's width for centering. The overlay
  spacing test and three desktop menu and ordering checks passed.
* `d086289f` retains shared settings across lookups and releases the
  registry lock before every save effect. A regression test inserts
  device settings during a restart and checks which keys follow.
  Three Rust and nine desktop checks passed.
* `19139579` replaces raw intro bindings with Rust-owned handles.
  The menu tests passed. A Linux edit and reset replay matched 59
  reference frames, all selections and four XML files after both
  registry and binding changes.
* `8c2e095f` removes three boxed guards per ordinary frame. Uploads run
  outside the browser lock. Preparation and input each take their own
  guard. The original profiling checkpoints still cover the same work.
  Two frame-clock tests and the native launch and input test passed.
* `2b2b4927` and `07620f5f` replace the native theme and SVG label
  classes. The seven themes preserve resource order and the original
  empty texture allocations. Four vocal score slots precede four rank
  slots. The three glyph tests, three screen checks, microphone order
  and rank threshold tests passed. Linux matched all 59 settings, 38
  picker, 52 duet and 21 guitar frames byte for byte. The duet check
  compares displayed captions only while the menu is visible.
* The Windows x64 package at `07620f5f` matched all 725 staged files.
  Under Wine, 48 targeted cases passed for decoding, artwork, menus,
  catalog order and stage drawing. The installed game loaded a song,
  reached the singing screen and quit normally. Real Windows and macOS
  device and frame timing comparisons remain open.

### Playlist, singing and instrument graphics

* `7cadc30e` starts and closes the playlist from Rust. Camera errors
  follow the singing screen's recovery path. The launch test covers a
  missing camera, both autoplay choices on an empty queue, the final
  timestamp refresh, deferred edits and release order around pause.
* `b0f0137e` removes the native progress bar and practice painters. A
  known zero progress value draws the sliding end cap. An unknown
  duration draws only the background. Seven focused tests passed.
  Linux matched all 79 C++ practice frames with two generated microphone
  signals and 21 guitar frames including the song timer.
* `e753e49e` moves the results panel to Rust. Color and model guards
  restore the previous matrices on error. The award test checks all
  categories, including the empty board. A three-player fixture matched
  all 25 frames of the previous panel, including the slide animation.
* `90b6424a` removes the two native singer and staff classes. A view
  stores its part index and borrows notes for each draw. Pitch trails
  share a buffer but retain separate strips. Eight Rust checks and 15
  desktop checks passed. For the 25-frame visual comparison, both versions
  received identical freestyle highlight phases. Seeding the global
  generator alone produced differences between runs of the same binary
  because the audio clock samples it too. The game still uses the shared
  platform generator and RAND_MAX.
* `4bcb9add` moves the popup painter, previous width and graphics lifetime
  into Rust. The former desktop mock now runs as a Rust test that also
  checks icon order and bottom margins. Six menu tests and two desktop
  checks passed. All 52 duet and 38 picker frames matched the reference.
* `50185e90` keeps the singing graphics, setup of visible tracks and start
  of scoring with the Rust stage. Eleven Rust and seven desktop tests
  passed. The previous vocal fixture still matched all 25 frames after
  two graphics reloads during play. The 52 duet and 21 guitar frames
  also matched the C++ reference.
* `ef53a417` moves instrument join and pause menus, countdowns,
  streaks and live counters into Rust. Nine Rust checks passed. Guitar,
  guitar menu and dance comparisons matched 21 frames each.
* `de2a9bc3` moves the dance camera, artwork, chart selection and draw
  order into Rust. Equal end times still use the platform sort so input
  resolves the same way on each platform. Eight Rust checks and 15 dance
  engine tests passed. Dance and instrument menu comparisons matched all
  21 frames each and the recorded dance scores matched.

### Instrument lanes, desktop screens and window preferences

* `58481a20` moves the guitar and drum lanes, artwork and fret models to
  Rust. Eleven focused Rust checks and eight desktop checks passed.
  The guitar, drum and menu recordings matched all 21 frames per recording
  and their score records.
* `433b1a7c` draws the intro and configuration menus in Rust. Three Rust
  checks and one desktop check passed. All 59 menu frames, selections,
  menu levels and four settings files matched C++.
* `c02326c6` moves the song carousel, queue artwork and player portraits
  into Rust. Two browser unit checks, four browser integration checks,
  two profile unit checks, one portrait check and one desktop playlist
  check passed. The song browser matched 38 frames and their states.
  Profile entry matched 55 frames and the resulting score data.
* `cfcef1ea` moves the device and folder screens into Rust. Three device
  checks, one menu check and one launch check passed. Each screen matched
  12 reference frames, including changes in selection.
* `2b065f4e` removes the native dialog and frame closures. Four Rust
  checks and one desktop check passed. Startup time affected four logo
  frames even between runs of the same binary. Starting both animations
  with the logo hidden and the clock settled gave 30 identical frames
  and matching dialog states.
* `cb9f40d2` moves the keyboard instrument switches, volume adjustments
  and fullscreen requests into Rust. Six Rust checks and a desktop check
  passed, including a live preview volume change from 70 to 65.
* `cacdc799` reads display preferences, evaluates stereo support and
  handles fullscreen changes in Rust. Nine Rust checks and one desktop
  check passed. All 59 reference frames and selection states matched
  across stereo changes and shader reloads on the Linux software display.
* The Windows 11 x64 package at `cacdc799` matched all 725 staged files.
  Under Wine the 29 targeted display, menu and instrument checks passed
  and the packaged game entered singing and exited normally. This run
  did not exercise physical Windows devices.

### Frame dispatch, sorting, playlist and display media

* `00e9fc44` moves the playlist drawing batches to Rust. Rust draws the
  front nine covers in reverse order. Two focused Rust checks and the
  desktop playlist test passed.
* `57dd339d` formats live settings, notifications and backend labels in
  Rust. The configuration menu performs a second translation on the
  completed label. Three Rust checks and one desktop check passed.
  All 59 configuration frames, menu states and four XML snapshots matched.
* `ff6ab1b6` dispatches typed frame operations, timestamps and profiler
  reports inside Rust. Four clock and ordering checks and one launch check
  passed. The native adapter still distinguishes recoverable runtime
  errors from fatal errors in renderer callbacks.
* `63bb87de` reads ranking data from the scorebook in Rust and records
  captured folder times in order. The MinGW path sort packs UTF-16
  components once. The result matched the MinGW C++ comparator under
  Wine for 6,000 generated folder names. Other Windows toolchains keep
  their native root-name comparator. Three unit and three desktop checks
  passed. The Windows Rust library and both affected C++ browser units
  compiled. The packaging milestone above predates these changes.
* `11427854` uses the real queue for browser actions and playlist title
  snapshots. Four Rust and two desktop tests passed. A changed queue
  supplies new covers on the current frame and new titles on the next.
* `83662a38` removes the native movie and background classes. The Rust
  renderer keeps the webcam and video textures, uploads only new frames,
  and returns pixel buffers to the worker after a successful upload.
  The C++ layer still supplies OpenCV capture, GL texture calls and the
  platform shuffle. Six Rust checks and five desktop checks passed.
  On Linux both generated reordered H.264 AVI patterns (1920×1080 and
  1274×720) delivered all 75 measured preview and 150 measured gameplay
  frames at 25 fps, with consecutive timestamps. Both runs also rendered
  after seeking. These are software-rendered test runs with generated
  media. The user's two root clips remain deleted.
* `556861aa` reads the borrowed browser, live queue, scorebook, settings
  and playback clock directly from Rust. Both desktop checks passed.
  All 38 song-picker frames and navigation states matched the reference.
* `786df8f0` scopes texture uploads and cancellations to the Rust
  display loader. Two Rust checks and four desktop checks passed.
  All 21 guitar frames and scores matched the C++ reference.
* `ff3c6579` and `6d5f9993` replace the remaining dance, guitar and
  drum player classes. Rust samples live miss settings, builds localized
  menus, changes tracks, drains controller inputs and saves reports.
  The display adapter still supplies raw drawing calls, platform random
  values and notifications. Four targeted Rust checks and six desktop
  checks passed. All 84 frames and score states matched C++ across
  guitar, drums, menu transitions and dance. An isolated build with
  the updated autoplay patch saved three reports. All 44 guitar, 20
  drum and 12 dance inputs matched the scripts through the last frame.
* `e36eaf8c` moves singing screen setup, grading and teardown into Rust.
  Five menu checks and four desktop checks passed. All 52 captured
  duet frames and microphone and menu states matched the reference.
* `92749856` removes the native model transform guard and uses the
  Rust display stack for the full gameplay backdrop. The focused
  layer order check and both desktop checks passed. The generated
  1274×720 H.264 AVI delivered 75 of 75 preview frames and 150 of
  150 gameplay frames at 25 fps with consecutive timestamps. Both
  gameplay seeks resumed frame uploads.

### Locale, paths, fonts and screen audio

* `793c58fe` moves language selection, catalog ordering and English
  fallback into Rust. Keep the requested collation even on fallback.
  Three Rust checks and a native mock passed. A German launch loaded
  one song, saved language value 3 and exited normally.
* `fec82b9b` moves startup path reporting and log destinations to Rust.
  Two path checks passed and all 15 filesystem lines matched after
  normalizing temporary directories and times. Both logs were written.
  The Windows path adapter compiled with the desktop cross compiler.
* `16ccb9f6` moves SVG styles, meshes and theme asset lookup to Rust.
  Three asset checks passed. All 38 song picker frames and states matched.
* `5851fabc` reuses search text storage and resolved directory prefixes
  during a query. One Rust check and two catalog checks passed. The
  38-frame search comparison matched, including accents, CJK, emoji,
  Backspace, Cancel and the three filter shortcuts.
* `190204e6` shares path formatting across scanner, parser, XML and
  settings. Preserve the final lexical component for chart filenames.
  Nine Rust and five desktop checks passed. Cold, cached and duplicate
  roots loaded 32, 32 and 64 songs. Both exported files matched in
  each run.
* `73d29508` and `78e25d77` move font registration and Pango
  selection to Rust. The native calls in game/fonts.cc are linked
  into both targets. All 13 font log messages and 38 picker frames
  and states matched the reference.
* `c69a4eb2` resolves samples and menu and practice music in Rust.
  Four focused desktop checks passed. The Linux desktop played the
  menu track, entered practice, returned to the menu and faded into
  song preview before a normal exit.

### Browser video, text, shaders and display settings

* `121623da` puts preview artwork and movie selection under the Rust
  browser. Three desktop checks passed. The generated 1274×720 H.264
  AVI produced 75 of 75 preview frames and 150 of 150 gameplay frames
  with consecutive timestamps. Both windows measured 25 fps.
* `79ba2c55` moves the column and spacer measurements, text size and
  bitmap allocation into Rust. Keep the extra quality multiplier on
  tab fields. Two focused Rust checks passed. All 59 score-table frames
  and menu states matched the C++ reference. For 200 table draws on the
  Linux test setup the median was 7.55 ms against 9.30 ms and the 95th
  percentile was 16.67 ms against 29.75 ms. This measures table draws
  with fresh text at five scales, including accents and CJK characters.
* `829958e0` reads and expands themed shader stages from Rust. All
  three native tests now upload the packaged sources to their mock
  driver. All 59 stereo frames and states matched the reference. Both
  builds warned about the SDL OpenGL context release behavior attribute.
* `21125daa` reads the stage settings from Rust at their original
  sampling points. Seven desktop checks passed. The duet comparison
  matched 52 frames, menu states and microphone counts.
* The portable Windows 11 x64 build at `21125daae` passed 15 selected
  desktop checks under Wine. It loaded a song, displayed singing artwork
  and exited normally. All 725 files matched the archive.
* `5e9b31e7` keeps viewport sizes and screenshot saving on the SDL
  window. Three focused checks passed. Two Print Screen presses wrote
  consecutive 640×360 RGB images. Xvfb did not trigger a capture on
  Ctrl+F12 alone with either build. The Rust key handler test passed.
* `530ab4e5` resolves player portraits and high-score thresholds
  in Rust. The selected theme, fallback and missing-file test and five
  desktop checks passed. The Windows core built and the affected
  player, folder and window adapters passed MinGW compilation checks.

### Folder selection, display scopes and desktop ownership

* `00d69aa4` moves folder menu locations, parent selection and path edits
  into Rust. Unix paths retain their original bytes. Windows parent paths
  still use the platform filesystem rules. Six focused tests passed and
  the 12 Linux folder frames matched C++.
* `d3378e77` restores projection and stereo colors from Rust when leaving
  a drawing scope. A simulated second-eye failure verifies texture release,
  restoration and a successful next draw. All 59 stereo frames matched.
* `c1a3999a` gives the Rust audio device screen ownership of assignments,
  backend selection and resets. The microphone columns use native hash
  iteration order. Ctrl+R and Ctrl+Alt+R restored distinct saved values.
  All 12 device frames matched.
* `ecb207ff` draws the playlist directly from Rust. A queue edit changes
  the covers on the current frame and titles on the following frame.
  Three Rust checks and the desktop camera and empty-library test passed.
  All 59 playlist frames matched with a fixed background.
* `03fd7846` initializes the browser and scanner together in Rust.
  Two focused tests passed. Cold, cached and duplicate-root scans loaded
  32, 32 and 64 songs respectively. All three song caches and three
  song list exports matched the reference byte for byte.
* `49e921e1` selects the backend using the initial PortAudio type and
  subsequent menu index. Restart reads and validates the device list
  before closing current streams. Six stream tests passed. All 52 duet
  frames, microphone counts and menu states matched.
* `ffe009a1` keeps the intro theme, menu keys and display reloads in
  Rust. Two focused tests passed and all 59 menu frames and four saved
  settings files matched C++.
* `3196cab4` formats menu changes through the bound settings and resets
  both song and resource paths. The shader rollback and shortcut test
  passed and the 59 frames and four settings files still matched.

### Desktop devices, browser lifetime and song frames

* `9cdfe90e` owns the MIDI streams in Rust. Keep the device-open recheck
  and the platform's polling order. Four focused tests passed. Two input
  runs closed all virtual MIDI handles and checked keyboard and joystick
  events. `a231f57f` passes the launch folder and audio overrides through
  Rust and sets up the joystick test window. Two launch tests passed.
* `379f3efc` measures SVG dimensions and view boxes in Rust before native
  rasterization. Two sizing tests and a queue test passed. The dimensions
  and RGBA pixels of 13 cached startup SVGs matched the C++ reference.
* `481e7fa6` restores the default framebuffer after failed scene and eye
  draws. The error-path test passed and all 59 stereo frames matched.
  `251b2a1c` draws text from Rust texture handles and releases the lyric
  highlight after each enlarged syllable. Four glyph tests passed and
  25 two-singer frames matched.
* `5de669d6` retains the preview chart with the Rust browser media until
  the new chart has loaded notes or the browser closes. Three desktop
  tests covered the selection delay, library clear, exit and play actions.
  The generated 1274×720 AVI showed 75 consecutive frames in a three
  second preview interval and 150 in six seconds of gameplay on Linux.
  `f01474d4` translates the browser prompts on entry and fades the music
  before loading artwork. All 38 browser frames and navigation states
  matched. `fa10393b` reads the playlist settings in Rust. The lifecycle
  test exercised a camera failure, a disabled camera and both empty
  playlist transitions.
* `f75934ef` caches ignored words and the platform character table on
  each reader thread. A change to either the active locale or the words
  invalidates the cache. Four desktop tests passed. The song cache and
  XML export matched byte for byte for a fresh scan, a cached scan and
  repeated folder arguments (32, 32 and 64 songs).
* `bfbc892a` borrows the current chart and stage for mixing and the
  singers and vocal parts for scoring. The screen cannot dispatch
  another callback while either borrow is live. Seven stage tests and
  three focused Rust tests passed. A controller chart mixed two players
  at 0.125 and 0.375 into the expected sample of 0.25 after the original
  frame state was released.

### Desktop screens and live scores

* `d26b610b` puts shader programs under the SDL system so they drop
  before the graphics context. Three shader tests passed. All 59 frames
  in the stereo mode comparison matched the original.
* `e4a8adf3` draws a full texture through the same Rust quad code used
  for cropped images. All 38 browser frames and navigation states matched.
  `44b8ac20` shares RGB row alignment between JPEG decoding and readback.
  The three Rust checks and the queued artwork test passed.
* `a6bf6842` unifies the practice, audio device and song folder screens.
  Four checks passed and the device and folder replays each matched all
  12 frames. Practice loaded music and artwork and exited normally. The
  725 files of this Windows 11 x64 package matched the staging
  directory. Under Wine, 13 focused tests passed and the packaged game
  entered singing with a local song and exited normally.
* `c5a4370f` moves player selection into the same Rust screen enum.
  `03d633f9` owns the live database, singers and final results in one
  Rust store. It saves when the session ends and protects the original
  on a failed restore. All three database tests passed. Both revisions
  matched 55 player entry frames and the resulting XML records with
  timestamps excluded, including an accented name and tied scores.
* `0e111ceb` preserves the intro menu, warning and notice timer across
  graphics reloads. Two checks passed, 59 intro frames matched and all
  four settings files were byte identical.
* `4dba68ab` pairs the playlist with its artwork in Rust. Camera failure,
  recovery and release order passed the desktop test. The replay matched
  all 59 frames and saved settings.
* `13013e80` moves song selection, keyboard input, preview changes and
  drawing into the Rust panel. One ICU matcher is retained by the song
  screen and its error state resets for each query. Six browser tests
  passed. Unicode typing, filtering and backspace matched all 38 frames
  and states. The generated 1274×720 AVI had 75 consecutive preview
  frames and 150 consecutive singing frames at 25 fps on Linux.

### Singing, device startup and desktop graphics

* `6370a244` and `fdb4401d` put the singing layers and updates in Rust.
  A draw borrows the window and an immutable chart. An update borrows
  the mutable chart for one operation. Both release their borrows before
  progress callbacks or song replacement. Seven stage checks passed.
  The draw change matched all 52 microphone duet frames. After the update
  change, a generated 1274×720 AVI supplied all 75 preview frames and
  150 gameplay frames in sequence at 25 fps on Linux.
* `995ca60a` keeps the playing chart and the one awaiting player entry
  in Rust across playlist edits. Three tests passed and 55 player entry
  frames matched, as did the saved XML apart from timestamps.
* `c1161c6e` removed the native color wrapper. Its ten original checks
  passed before replacement. Three Rust tests cover the same inputs and
  all 17 names. `9c7f741e` keeps display aspect independent of pixel
  padding. `a2be1065` reads shader diagnostics into Rust buffers without
  querying the driver again for the object type. Thirteen focused desktop
  checks passed across the latter two changes.
* `9b84dca7` and `a6157df6` resolve stream settings and backend IDs in Rust.
  Seven device and effects checks passed. The two backend checks covered
  newer numeric IDs and the Auto setting. `283842a2` and `91c71993` order
  audio initialization, path setup and logging, and keep the streams open
  through audio help output. Three startup tests passed. The Linux audio
  help output matched the preceding build apart from timestamps.
* `637f21b2` keeps the drawable dimensions and padded RGB storage together.
  The PNG test covered numbering and row padding. A 641×360 SDL capture
  decoded to 692,280 RGB bytes.
* `6abd4e5e` builds the vertex layout from Rust field lengths and offsets,
  reports GL errors through the same diagnostic stack as shader compilation
  and starts the SDL window through its first visible frame. Four Rust and
  three desktop shader tests passed. All 59 stereo frames matched the C++
  reference while cycling three display modes and resetting shaders every
  37 frames.
* `ed5c2e7c` handles song load failures and warnings in Rust for the stage
  and previews. Sixteen checks passed. `d986899b` applies extra data paths
  before choosing the theme. The path and two launch checks passed and the
  desktop exported a screenshot using an extra data directory.
* `5922444e` selects screens and checks for shutdown in Rust. One Rust and
  three desktop tests passed. `22222dd8` retains ICU converters per thread.
  Six checks covered concurrent decoding, mixed encodings and recovery.
* `4b75af77` shares collation key selection between charts and cached
  headers. `10656dbf` reuses UTF-8 bytes after any signature and preserves
  raw XML bytes. The two changes passed 24 and 20 focused tests respectively.
  The cache JSON and song list XML matched C++ byte for byte on a 32-song
  cold scan, a warm scan and a scan with the root repeated.
* `3a23a1be` allocates the text bitmap in Rust, sets the fill and outline
  parameters and uploads pixels after Cairo releases its borrow. Six text
  tests passed and all 52 microphone duet frames matched C++. This Windows
  11 x64 package matched all 725 staged files. Under Wine, 18 focused tests
  passed and the packaged game entered singing and exited normally.
* `77029ea7` shares a platform CRT draw between the Rust audio clock,
  freestyle and instrument effects and chart indices. Whammy draws twice
  per moving row in left-to-right order. Six Rust and six desktop checks
  passed, including jitter, repeated seeks, sustain and miss handling.
* `8d94471b` owns the desktop log capture, message draining and shutdown
  in Rust. Four Rust checks and the desktop launch check passed. A Linux
  probe kept C++ diagnostics on the console, logged native stderr and
  flushed the last message on both normal shutdown and a library exit.
  The Windows adapter compiled separately. Removed Boost.Iostreams.
* `44d5d8fd` chooses device and song warnings in Rust and removes the
  media object from the playlist bridge. Three desktop checks covered
  device routing, browser errors and camera failure during playlist entry.
* `f355070f` schedules frame waits and handles recoverable rendering errors
  in Rust. Five Rust and two desktop checks passed. In one Linux comparison
  of 100 intro frame intervals after 40 warmups at 640×360, the C++ median
  was 10.087 ms and Rust 10.088 ms. The 95th percentiles were 10.098 and
  10.093 ms respectively. This exercise measures the normal 100 FPS cap.
* `4bb34d02` uses the PortAudio discovery adapter directly from Rust to
  describe devices and open streams. Eight desktop checks passed. With
  virtual audio, all 721 bytes following the backend heading in the audio
  help report and all 15 audio diagnostics matched the previous build.
* `0a2f61c0` applies backend changes, restarts menu music and chooses save
  confirmations from Rust. Five desktop checks passed. Switching Auto to
  ALSA, saving explicitly, then exiting caused two restarts in both builds.
  Both restored input and stereo output on each restart and wrote API ID 8.
* `ca12c51a` shares the Rust converter cache between XML and chart input.
  Three Rust and seven desktop tests passed. A Windows-1252 player name
  survived database reload. A live Linux launch read controller and theme
  files and saved a Windows-1252 song directory containing Rémi € as UTF-8.

### Loading, rendering and controller ownership

* `85894643` dispatches finished texture uploads and applies profiler settings
  from Rust. `45999180` removes the old C++ profiler. The Linux game
  recorded 144 frames with FPS logging enabled and none with it disabled.
* `ae4fb3c6` links scanned charts and updates their broken flags under the
  Rust catalog lock. A detached song cannot change a newly scanned copy.
  Linux cold, warm and repeated-root scans loaded 32, 32 and 64 songs.
  Their six cache and XML files matched the original C++ output exactly.
* `b49473ea` removes the C++ database wrapper. Rust opens the scorebook,
  loads the stage chart and submits results using the song retained for
  player selection. All 55 Linux player-entry frames matched, as did
  saved records after removing wall-clock timestamps from the comparison.
* `5e71d956` and `45263e1f` move scene and overlay order, wrapping and texture
  color space into Rust. All 59 sampled Linux stereo frames matched the
  original, including mode switches and shader resets. A desktop test
  checks nested loading layers and framebuffer cleanup on failed draws.
* `18bca5e5` selects the packet clock from FFmpeg stream metadata in Rust.
  A video seek flushes the decoder. An audio seek resets the output position
  and retains decoder buffers. Six reader cases passed, including rewind
  of the generated reordered AVI, rejected packets and changing audio formats.
* `beb3caf6` and `e548760e` move instrument feedback, report notifications
  and recorder ownership to Rust. The 19 guitar and drum tests and 15 dance
  tests now run in the Rust library. The five C++ recorder cases now run
  alongside the two existing Rust tests in `tests/recording.rs`. All passed
  before and after the C++ test adapters were removed. The test counts
  recorded for older desktop binaries predate this move.
* `2e658965` and `036e11b9` remove C++ button definitions and the Cargo
  generator. The Rust table preserves all 49 IDs, XML names and actions.
  Rust resolves the configured MIDI filter when PortMidi is enabled.
  The Linux desktop probe opened and released the virtual devices twice
  and checked modifiers, event order, button, axis and hat values.

### Browser snapshots, input batches and asynchronous artwork

* `01074442` stores both binary chart sort keys in one reusable vector and
  keeps the broken flag in the same index. The Linux 32-song cold and warm
  scans and 64-song duplicate-root run matched all six reference XML and
  JSON files. `c72fa0d0` saves the new order before reading case sensitivity
  and takes one difficulty snapshot for ranking. `29f91765` draws a random
  song only for a nonempty filtered view, using the original CRT sequence.
* `f10a0234` keeps the canvas on the Rust display thread. Packed stereo
  updates the active drawing area until the next resize. All 59 stereo
  captures matched C++ with shader refreshes. `f2eb70d3` samples one clock
  for MIDI, repeat processing, joystick and keyboard events. The two
  desktop frame tests and ten Rust checks passed. `5fe8b788` keeps the
  three-second notice and 0.2-second join hint durations in Rust.
* `d0431798` opens the audio help session in Rust, re-enumerates devices
  for the printed list and holds the session through the output flush.
  All 721 report bytes and 15 audio log records matched the Linux reference.
* `bdcf52f6` passes path bytes straight to the decoder queue. The desktop
  upgrades a weak texture reference only during upload. Cancellation can
  remove an already decoded target. A failed upload still allows later
  images through before the first error is returned. The 28 focused queue
  and image cases passed and 38 typed browser frames and their selection
  states matched C++.

### Desktop views and stage controls

* `ad32c6a8` lets the Rust display pass request a stereo buffer on demand,
  reuse it across frames and replace it on resize. The desktop test checks
  creation, reuse, loading, draw order and failure cleanup. All 59 stereo
  frames matched the Linux C++ recording.
* `44de7125` prepares recording paths, codec, frame rates and dimensions in
  Rust. Two native camera cases and the Rust recording case passed. The
  Windows OpenCV recording path compiled. Live recording remains untested.
* The Windows 11 x64 package through `d83800c0` matched all 725 staged files.
  Under Wine, 15 targeted tests passed and the game reached singing and
  exited normally. Later commits are outside that build.
* `6b50354e` prepares the query in Rust and reuses the ICU search object
  for both browser and player filtering. Five desktop cases and four Rust
  selection tests passed. All 38 typed browser states and images matched.
* `7848494d` applies in-song edits to live controls in Rust. Related controls
  share a registry read lock. The timer takes fresh inputs after vocals
  have drawn. Four desktop cases, 14 Rust tests and all 52 duet frames
  passed, including menu state and microphone count.
* `e6ac47aa` stores each panel with its resources and dispatches all eight
  views in Rust. A screen borrows its own state while pending transitions
  and quit requests can still change. Removed the C++ Screen hierarchy.
  The replay generator now attaches instruments during the first prepare
  pass. Seventeen Rust and ten desktop cases passed. The 52 Linux duet
  frames and matching menu and input states remained identical to C++.
* `263720a1` and `35894d4a` move stage restart, exit and ownership into
  the Rust view. Stage callbacks borrow the current stage for one operation.
  Seven desktop and sixteen Rust tests passed. Linux matched the original
  on all 52 duet frames, including menu state and microphone count.
* `3df511a0` configures the language during startup, editing and saving in
  Rust. The native catalog supplies ICU translations. Four desktop and
  five Rust cases passed. The Dutch desktop run produced the same seven
  language records and saved the same language ID (12).
* `ffe618d2` uses one monotonic Rust clock for input, animation and frame
  deadlines. Seven Rust and four desktop checks passed. Across 100 menu
  frames after warmup, the Linux median interval changed from 10.087 to
  10.088 ms. The 95th percentile stayed at 10.094 ms.
* `ab9615e5` and `730a18a6` put the loading swap, stereo render targets and
  shader buffers in the Rust window. Screen swaps still follow browser
  unlock. Four desktop tests covered render failure and program lifetimes.
  Four normal and four stereo loading images matched the Linux reference,
  including two shader resets before teardown.
* `be5daa8f` owns the scanner, browser, scores, backgrounds and texture
  worker in Rust. Joining the scanner comes before saving scores. A Rust
  shutdown test and four desktop cases passed. Cold and warm starts with
  32 songs produced the original cache and song list and saved identical
  databases. `c0fb55fe` opens audio and controllers and holds them through
  view teardown. Three focused desktop checks and all 52 Linux duet frames
  matched, with unchanged menu and microphone state.
* `3e28be06` sends instrument reports and screen selections straight to
  the Rust desktop. The replay generator counts completed reports in Rust.
  Three Rust menu and two desktop stage checks passed.
* `3180db41` moves the input tester's controller lifetime and redraw order
  to Rust. Two launch cases passed. The Linux tester opened at 640×360,
  printed the A scancode and exited on Escape.
* `010ab845` moves the device screen's restart, music and route lookup to
  Rust. Four Rust and two desktop checks covered defaults and failure
  handling. The reset and save sequence with PulseAudio matched the
  previous config bytes and all 16 route and menu events.
* `c3c2ebbd` replaces live C++ shared pointers to settings with per-item
  Rust read/write locks. The menu and scanner retain a binding and take
  a guard for each operation. Release the guard before shader reload,
  audio restart, catalog changes or saving. Only standalone native test
  fixtures use setup_item before binding. Fourteen Rust and eight desktop
  checks passed. The PulseAudio comparison still matched. Over 100 menu
  frames after warmup, the Linux reference and Rust medians were 10.086
  and 10.088 ms. Both had a 10.094 ms 95th percentile.
* `f36384b3` passes the audio session and language catalog into the Rust
  saver. Three desktop checks passed. Changing Auto to ALSA, saving and
  exiting wrote identical XML (backend 8), restarted twice and opened the
  same six routes. There was one fewer repeated backend label during redraw.
* `51d92dc4` allocates and attaches both stereo images in Rust. GL names
  no longer hold a window reference. The render test failed the first
  depth allocation and retried successfully. All four Linux loading images
  matched C++ exactly with shader reset and resize on frames 3 and 4.
* `607d0238` shares ICU casing between launch options, MIDI section
  titles and scores. Six desktop cases passed. `8b935f7e` decodes
  borrowed PortAudio names in Rust. Three device cases passed, including
  names with a UTF-8 signature. Linux matched all 721 audio help bytes
  and 15 audio log entries from the reference.
* `3a6a8288` holds platform resources in the Rust launcher. The console
  remains available through audio shutdown. Four startup checks and the
  Linux audio help comparison passed.
* `c33cc2f3` and `d2d9a653` apply queued screen transitions, preparation,
  typed input and navigation within the Rust desktop. Only registration
  needs exclusive access to the desktop. Requests during entry or exit
  remain queued. All 52 duet frames and states matched the reference.
  Sixteen focused Rust cases and two desktop cases passed, including
  recovery from a missed draw. Reset and save with live keyboard input
  matched the reference XML and 16 audio device and menu events.

### Instrument frames, cached charts and SDL input

* Rust creates players from controller claims, draws them in join order
  and reuses the GL batch only after a successful frame. Unwinding drops
  outstanding GL guards. The desktop supplies a painter and a borrowed
  canvas. Six Rust checks and three stage checks passed. Sending 1 and
  Enter on an instrument chart joined one guitarist, drew 175 instrument
  frames and exited normally. The replay patch now uses Stage.add_player.
* The loader checks the platform file clock for every cache hit, even
  when the stored value is zero. Only a matching nonzero value reuses a
  song. A filesystem error stops that root and preserves later roots.
  Header creation still checks the parent as in the original constructor.
  Seven Rust and four desktop checks passed. Cold, warm and repeated-root
  Linux scans matched all six reference XML and JSON files (32, 32, 64
  entries). Removing a cached chart left the same error and one playable
  song from the next root in both versions.
* Rust borrows the SDL event pump, settings and controllers together and
  releases them before every screen callback. The SDL and headless tests
  share a recorded event source. Ten Rust checks, four without SDL and
  two launch checks passed. The live keyboard run reproduced the settings
  XML and all 16 route and menu events. On a 100-frame menu sample the
  original and Rust medians were 10.091 and 10.088 ms. Their 95th
  percentiles were 10.106 and 10.093 ms.
* The high-DPI hint uses the numeric prefix and compares it to one.
  Two tests passed. All four loading frames matched with 01, including
  resize and shader resets. Score entry now retains the graded song in
  Rust before requesting Players. Three desktop checks passed, including
  retention when the next karaoke song skips player selection.
- Rust owns one shared panel adapter per desktop. The screen enum
  dispatches panel and stage requests without a native screen index.
  Both launch tests and five Rust frame and transition tests passed.
  A live Songs → Practice → Songs run matched the previous screen log
  and saved settings. Standalone Cargo tests link without a GPU renderer.
- Settings and startup share Rust host API resolution, including newer
  driver IDs and the Auto sentinel. Rust borrows the driver name directly
  and owns the PortAudio stream error messages. Removed the libda wrapper.
  Eight desktop and five Rust checks passed. The Linux audio help device
  list and eight audio log messages matched with a virtual output.
- Song scanning, header loading and browser date sorting now read
  metadata in Rust. Keep raw ticks for cache comparisons and truncate
  only after converting to the file clock for sorting. Two desktop tests
  compared Linux cache ticks with std::filesystem and ranked real folders
  with equal dates. Four Rust checks covered the three clock conversions,
  file removal and cache reuse. Native Windows and macOS comparisons remain.
- Playlist lifecycle, pause, transitions, artwork changes and fallback
  song selection now use the Rust panel directly. Removed the separate
  native playlist screen interface and moved its lifecycle test to Rust.
  Browser previews load notes through the same pinned chart used for
  beat collection. Eleven Rust and three desktop checks passed. The
  Songs → Playlist keyboard run matched the previous screen log and
  configuration with a generated local song.
- Song browsing and player entry now borrow the panel directly. Player
  navigation and pause call the Rust desktop and audio session. Removed
  the two native adapter types. Six Rust checks and three desktop checks
  passed, and the live Songs → Playlist comparison still matched.
- Settings changes and shortcuts use Rust panel methods for scene
  selection, pausing, quitting and translated notifications. The
  shader rollback and system shortcut fixture moved to Rust. Seven
  focused tests passed. A Configure → save → Songs desktop comparison
  matched the earlier transitions and saved file.
- Stage preparation and drawing now run directly in Rust with borrowed
  resources. Score submission, dialogs and screen activation use the
  Rust session. Seven stage tests moved to a Rust recording host and
  passed, including frame order and pause sampling. Three desktop checks
  passed, including the missing chart warning. A live vocal song matched
  the previous screen, music and vocal layout log and saved configuration.
  The replay generator now adds instrument players during Rust preparation.
  Its patched Rust source passed a separate Cargo check.
- All screens now borrow one desktop adapter. Removed the C++ singing
  screen, its factory and the separate stage interface. Rust constructs
  the vocal scoring, timer and mix inputs. Both startup tests passed.
  Gameplay and playlist runs with the generated audio fixture matched
  the saved settings and screen traces from the previous builds.
- MinGW uses whole Unix seconds before converting to the libstdc++
  epoch and maps dates before 1970 to the Unix epoch. A Windows probe
  originally disagreed with the Rust clock for fractional times. The
  corrected code matched all eleven MinGW file and directory inputs
  under Wine, including times before 1970 and after 2038.
- Packaged `3c113f3f3` for Windows 11 x64 with MIDI and webcam support.
  Verified the ZIP and the portable folder against all 722 staged files.
  The Windows release ran the local vocal fixture through song selection,
  entered singing and exited normally under Wine. Physical device
  comparisons remain outstanding.

### Song selection and playback controls

The song picker now finishes its selection change before applying the
command in Rust. Queue edits, stage selection, pause, saved sorting and
load warnings share the panel host. Preview loading borrows the active
song source and returns whether to refresh the artwork. The picker
controls the logo directly.

Seven Rust checks and four native browser cases passed. The generated
vocal song and playlist navigation runs matched the earlier Linux screen
sequence and saved settings. The queue test covers the original difference
between normal Play and Play Queue when the selected chart has a load error.

### Desktop notifications and progress

The Rust frame loop now updates the banner state directly for startup,
screenshots, volume changes, FPS, frame errors and dialog dismissal.
Playlist and stage loading use the same Rust progress formatter. The
session keeps logo and text assets separate from the message state so
launch tests can observe the rendered strings without a graphics context.

Eleven focused Rust tests and three launch cases passed, including a
failed capture and a failed draw. A Linux Print Screen run wrote a
640 by 360 PNG. The local song and playlist checks matched the earlier
screen, playback and configuration traces.

### Vocal strip submission

Rust groups consecutive normal or golden bars by texture and ends each
group at a highlight. Freestyle draws retain their independent texture
coordinates and random draws. Pitch ranges preserve gaps and microphone
boundaries. Each group uses one vertex upload and one OpenGL multi-draw.
Single complete strips, including the dance beat lane, retain the original
draw call.

Four focused staff and wave tests and the local singing run passed.
A software OpenGL comparison using the game vertex and fragment shaders
matched every RGBA pixel for 1, 2, 6, 24 and 80 overlapping strips.
With rasterization restricted to a small scissor, 80 strips took about
40 microseconds per group versus 120 in the old loop. Two strips tied
at the timer resolution. This measures the drawing calls alone.

### Dance lane submission

The icon and sprite types are plain Rust values. Each lane reuses its
vertex and draw buffers. Rust packs the pad cursors together and splits
arrows at texture changes and judgements. Hold heads and tails have
independent strip ranges but share one uniform block. The OpenGL driver
binds the texture and uploads the group once.

Six focused dance tests passed. A Linux software OpenGL check compared
the previous individual draws with grouped submission using the game
dance and fragment shaders. All RGBA pixels matched for eight cursors,
eight taps, eight holds with tails and eight rotating mines.

### Song reload ownership

Rust handles both the browser reload shortcut and returning from folder
settings. The loader owns a snapshot of the two folder lists before
joining an earlier worker or starting the next one. Only an accepted
request owns completion. Duplicate requests return before copying paths,
cloning the export destination or waiting for the worker slot.

Six focused Rust tests and four native browser cases passed. In both
Linux builds a search that initially matched nothing stayed active while
a second generated song was added. Ctrl+R found the new file and both
preview and singing opened its audio stream.

### Search lifetime

Rust owns the ICU search adapter for one song or profile filter. The
adapter changes the candidate text without reconstructing the iterator
for each row. It releases the iterator before another filter or locale
change. The original fallback to the full list on search failure remains.

Three native and five Rust checks passed, including a direct comparison
against fresh ICU iterators and the profile fallback. The generated
two-song search and reload reached gameplay. A local comparison of
10,000 synthetic candidates returned the same 3,334 matches with median
matching times of 20 ms before and 8 ms after. This excludes folder
resolution, sorting and rendering.

### Folder lookup during search and sorting

The search and file-time sort share a reusable path buffer for each
operation. Existing directories can now borrow the resolved bytes before
the next row. Missing paths and symlink leaves still use full resolution,
and Windows still converts the label to its native narrow encoding.
Two focused Rust checks and both file-time label integration tests passed.

The Windows package from `21ccc059d` includes the renderer, loader and
ICU changes. Its 722 staged files matched the ZIP and portable directory.
The Wine run searched a local song, reloaded the library, entered singing
and exited normally. This package predates the path buffer change.

### Shared playlist and preview duration

The Rust playlist now asks the chart for its backing track length without
a native callback or a mutable reference to the shared chart. The existing
allocation for sort keys and the broken flag also holds the duration bits.
A short duration is still retried, a NaN is preserved, and a probed value
is still omitted from the next library cache.

Twelve focused Rust checks, three timeline and header cases, and three
native decoder tests passed. The preview opened the backing file once
when reusing its duration. Linux playlist navigation and saved settings
matched the previous trace.

### Saving desktop settings

Menu, song sort, device setup and exit now call the live Rust registry
through the same panel operation. It borrows the active audio session,
device catalog and labels for the save, then releases them before the
next screen operation. Exit still holds the browser lock through the
save. Headless launch tests have no panels and no longer simulate a
native save.

Four targeted Rust checks and three launch cases passed. The Linux
configuration run recorded both Ctrl+S and the exit save and matched
the previous XML and screen transitions.

### Equal-key ordering in charts and exports

Rust reproduces the libstdc++ permutation used by the Linux and MinGW
builds, including its 16-item insertion threshold, pivot tie choices and
heap fallback. The adapter checks the actual C++ library so builds using
other standard libraries retain their native ordering. ICU supplies each
binary artist key once for the Rust export order. An undersized buffer
is retried before sorting.

Six focused tests passed. The dance test compared every panel index in
532 arrays against the linked standard library. The standalone MinGW
comparison matched 55 further cases under Wine. A Linux export of 65
generated songs matched the previous XML and all 64 cover symlinks
after normalizing the temporary root.

### Scene drawing and stereo cleanup

Rust calls the active desktop screen directly and borrows the banner
art and window only after that draw returns. A nested loading draw uses
its own overlays. The GL adapter exposes the device operations. Rust
now unbinds the framebuffer on both success and failure.

The original stereo launch test passed before migration. Its Rust
replacement covers the same view sequence, warning suppression, texture
reuse, failed scene and eye draws, failed depth allocation, and retry.
Four focused renderer tests and three desktop tests passed. With green
and magenta stereo enabled under Linux software GL, the 640 by 360
Songs view matched all 691,200 RGB channels from the preceding build.
The moving intro background depends on SDL ticks and was excluded from
that pixel comparison.

### Player entry and score history

The library and score history use the catalog's live registry and codecs.
Rust player entry requests a local ICU matcher from the same catalog and
the score panel specifies the native number column width. The separate
player resource adapter is gone. The Rust frame loop opens the song
count dialog using the same translation and formatting service as the
score and item counts.

The same eight profile, history, date and library shutdown tests passed
before and after this change. A Linux run filtered the song list, added a
matching chart during the search, reloaded, entered singing on the new
chart and exited normally.

### Audio mix order

For 64-bit little-endian libstdc++ builds Rust reproduces insertion and
collision order for the initial 13 slots. This covers the 12 built-in
effects and 11 microphone colors. The mixer borrows the current effect
order during registration. Larger banks hand off to the native container
before its first rehash. Other standard libraries retain native traversal.

Seven focused Rust tests and three decoder tests passed. The order
comparison used 238 sets of keys and a sequence of duplicate insertions,
deletions and resizes. Mixing distinct signals for all 12 effects at 73%
volume matched every bit of 256 output samples. Reversing the traversal
changed the result. A standalone MinGW comparison under Wine matched the
GNU traversal for another 221 sets.

### Device identity and polling

Rust uses the SDL instance ID at open and on first input. Both paths
preserve the name bytes and use the unknown-device label only for a
missing name. The MIDI selector uses the same small-table insertion rules
as the mixer with unsigned device IDs. The stage and playlist read camera
support from the launcher's feature report.

Eight Rust checks and three launch checks passed. MIDI priority matched
the linked standard library for 90 sets of device IDs. A Linux SDL test
attached and detached three virtual joysticks at slot zero with distinct
instance IDs, including non-ASCII and invalid UTF-8 bytes. The adapter
returned the SDL bytes for every open handle and no name after close.

### SDL frame presentation

The Rust renderer selects viewports, reads fullscreen state, initializes
stereo buffers with the current shader handle, and presents loading
frames directly through the SDL system. It also closes the GL diagnostic
scope on failed draws before returning the error. The native adapter
retains the GL calls and the active texture binding.

Five focused tests passed. A Linux green and magenta stereo view resized
from 640 by 360 to 800 by 450 matched the previous release build byte for
byte across all 1,080,000 RGB channels.

### Texture layout and filtering

A single Rust storage record holds the displayed rectangle, pixel size,
source blend factor and available mip levels. The browser and video
renderer read a snapshot once. A paused or playing video asks the driver
for more mip levels only when the current chain is insufficient.

Three upload unit tests and three texture integration tests passed. A
generated 1274 by 720 H.264 color-bar video with reordered frames stayed
visible in singing, after a paused resize and after resuming. The bar colors
matched the preceding build. The independent captures had different
playback times, so moving lyrics and menu fades were not pixel references.

### Lyric raster memory

During a phrase change Rust now reuses one cleared CPU pixel buffer for
the syllables. Each synchronous upload still creates an independent GL
texture. The temporary memory goes away at the end of the phrase upload.
Cairo text and media use the same upload binding.

Seven focused checks passed. In a Linux karaoke capture, only the
time-scaled active word differed within the lyric strip. Capturing the
same five-part phrase during a rest matched the preceding build in all
96,000 RGB channels in the 640 by 50 lyric strip.

High-score dates now use Rust for numeric patterns and the local-to-UTC
fallback. The platform supplies calendar fields and locale-specific
directives. The old C++ utility module has been removed. Two Rust tests
cover formatting and fallback, and the score panel and clock tests passed
in UTC and America/New_York, including 25 comparisons with native formatting.

Startup now loads the whole effect bank through one desktop call. Rust
resolves the theme assets and opens them in drum, guitar, notice order.
Checks cover all twelve names and paths, bit-exact mixing, and three
desktop startup and frame cases.

Each window now tracks its draw program in Rust. Repeated texture draws
skip the driver query and redundant bindings. Rebuilding shaders invalidates
older guards. Stereo image allocation binds the texture directly. Four
focused Rust tests passed. A Linux stereo song browser frame matched all
691,200 RGB channels from the preceding build. In a software OpenGL check
of 200,000 guards per run, median repeated-program overhead fell from about
80 to 20 ns. Alternating programs took about 120 ns versus 140 ns. These
are guard timings only, with no claim about hardware frame rates.

Within one sung phrase, identical syllable bytes share one texture. Each
occurrence still has its own zoom, position and highlight. Four lyric
checks passed including an interrupted upload and a repeated final part.
A five-part phrase with accented and repeated text matched all 96,000 RGB
channels in the stationary lyric strip on Linux.

Player entry now asks for mutable vocal parts only during the initial
staff setup. Rust reads the retained graded chart for subsequent input
and drawing, including after the next playlist selection. The panel
supplies the translator, and score operations read the registry from
the chart locale. Two score-history checks and two player and stage tests
cover submission, next-song selection, and the missing graded chart.

The joystick tester borrows the window's Rust event source once per
frame. SDL events stay in Rust through key naming, axis filtering and
Escape handling. A Rust SDL event sequence covers duplicate motion across
idle frames. The native launch check passed, and the Linux tester printed
the same seven keyboard lines as before and exited normally on Escape.

Audio and video use a common decoded-frame adapter. The Rust reader
converts stream ticks and container microseconds, applies the timeline
before conversion, and preserves FFmpeg's ratio and rounding order.
Two Rust checks and five decoder cases passed, covering stereo block
timing, stream changes, retry, AVI rewind and delayed pictures, rejected
packets, and agreement between preview and probed durations.

Windows x64 at 115586906 includes the new frame timing, shader tracking,
lyric texture reuse and device tester. Under Wine 10 in Windows 11 mode,
a generated H.264 AVI displayed the expected color bars during singing.
The application exited normally. All 722 files in the portable folder
match the root ZIP. This leaves real Windows device checks outstanding.

Rust now handles anchored controller names, groups, ranges, repetition,
byte escapes and UTF-8 literals for both SDL and MIDI. The matcher agrees
with the native engine for 20 patterns across 28 names. Three profile tests
and MIDI selection passed. Lookaround, backreferences and unsupported
expressions still use the platform ECMAScript implementation.

Ordinary syllables now reuse the Pango layout and font until a tabbed
part needs separate measurement. The next plain part clears those tab
stops. In 360 native comparisons the dimensions and pixels matched for
multiple scripts, weights and scales. Six Rust checks and all 96,000 RGB
values of a stationary Linux gameplay lyric strip matched.

Song browsing now borrows the live library and score book through a
shared Rust structure. The panel no longer allocates or retains a native
access object. The remaining locale adapter supplies ICU operations,
settings and MSVC path ordering. Seven catalog cases and two playlist
checks passed. In a Linux session, filtering from the first song to the
second, rescanning and starting the selected song kept the second track
through preview and gameplay, followed by a normal exit.

### Decoder errors

Rust now formats codec failures from the original path, numeric error,
native FFmpeg message bytes and operation name. A missing input matched
the prior native diagnostic. Before path initialization, an empty base
can no longer shorten a relative filename to nothing. Three native
reader checks, the Unix byte-path check and the installed-path check
passed on Linux.

### Blend state

Rust selects the source and destination factors per window for ordinary
images, Cairo text and additive stereo. Consecutive draws with the same
factors skip glBlendFunc. All uploads and draws use unit zero, selected
once when initializing the view. Two focused Rust checks passed. In
Linux gameplay with and without red/cyan stereo, all 96,000 channels of
each captured lyric strip matched the corresponding pre-change capture.

### JPEG artwork

Rust chooses grayscale expansion, allocates the padded RGB raster and
formats failures. The synchronous libjpeg adapter retains the error jump
target and only passes control back to Rust between library calls. An
eleven-row grayscale cover crossed a block boundary with the original
RGB bytes and padding on every line. The queued color cover, file type,
row alignment and diagnostic checks passed on Linux.

### Drum and chart numbers

Rust prints drum timestamps, MIDI tempo, note overlap corrections and
pitch adjustments directly into their log messages. The formatter uses
the existing zmij dependency for shortest digits at the input precision.
The native fixed-point and signed-exponent conventions matched for
50,000 f32 and 50,000 f64 bit patterns, including signed NaNs. Five
focused Rust checks and three native parser checks passed on Linux.

### High-score columns

The score panel reads the active locale's digit grouping once. Rust
applies grouping and pads the ten-column score in a reusable buffer.
All 99 values across nine grouping patterns matched the Linux formatter.
The focused column and live score panel tests passed, including repeated
groups, tied scores, track headings, unknown players and dates.

### Song scan resources

The Rust scanner borrows the desktop chart locale once per scan. Only
an XML export needs a private ICU collator. Rust clones it under the
browser lock with the row snapshot, then releases it after sorting and
before file writes. Removed the native scan visitor. Three focused cache
and export checks passed. A Linux session filtered two songs, rescanned,
played the selection and exited normally. Its exported XML matched the
prior desktop after normalizing the temporary song folder name.

### Stereo viewports and texture lifetime

Rust prepares the integer window rectangle and two floating-point eye
rectangles for direct, split and framebuffer passes. The GL adapter
submits the two eyes with one viewport-array call. A single texture
binding and shader guard now cover both compositing draws, including
cleanup after a failed eye. Four viewport and rendering tests passed.
Direct and red/cyan Linux gameplay each matched all 96,000 channels in
the same stationary lyric region, with no OpenGL errors logged.

### Translated counts

Rust substitutes the count fields used in the shipped song-load, player
score and list-size messages. Percent placeholders in older catalogs
stay literal, as with the native formatter. Custom format specifications
and format errors still go through fmt. Three label and player-view tests
and the native startup and score panel checks passed.

### R128 stream gain

FFmpeg lends its metadata bytes to the worker. Rust reads the signed
Q7.8 tag or a legacy numeric prefix before selecting R128 or ReplayGain.
The effective numeric value matched the Linux strtod path on all 65,536
signed 16-bit integers and 2,019 other inputs. The gain selection,
resampling and stem tests passed. A generated Ogg tagged -256 logged
4.00 dB and a linear gain of 1.58 in both preview and singing, matching
the previous desktop.

### Installation and settings startup

The Rust launcher initializes installation paths after PortAudio and
before logging. After platform setup it loads the live registry before
processing overrides. The embedded host can provide its preloaded
registry. Windows still supplies the roaming directory through the
known-folder API. Removed PathCache and both setup round trips. Four
Rust and three startup host checks passed. On Linux, --version ignored
a missing root, and --audiohelp loaded the schema and the same isolated
settings before and after the change. The Windows main, platform and
decoder adapters passed MinGW syntax checks.

### Session and library ownership

The Rust session starts the library before fonts, display, audio and
controllers. It retains the library until all screen, queue, controller
and audio state has dropped. The native Songs object only borrows it.
A Linux session loaded two songs, filtered, reloaded, sang and saved
the same two database entries before normal exit. The normalized export
matched. The startup and cache tests, the replay patch check and MinGW
syntax checks for the four affected host units passed.

### Font setup

Rust owns the initial Fontconfig handle while loading the theme, building
the font database and selecting the Pango map. The desktop retains its
own reference on activation. All 13 font and map log lines matched the
previous Linux session. The focused text test passed and a live singing
draw matched all 96,000 channels of the original lyric strip.

### Individual GL checks

The driver is queried at the same points. A successful individual check
now skips the nested trace allocation and bridge calls. Rust formats
errors with the same enclosing draw labels. Both diagnostic tests passed
and all 96,000 lyric color channels matched with no GL errors. In a Linux
release GL context the median time for five checks around shader binding
and vertex submission fell from 112 ns to 11 ns across nine runs of
200,000 pairs. This measures only diagnostics.

### Window and sample startup

The Rust session starts SDL directly after scanning and registering fonts.
The joystick tester can still open its window without a game session.
The frame loop uses the panel's audio session to load the twelve samples
before creating screens. Startup holds the game until the final save or
fatal diagnostic so a failed load cannot write a partial database.

The two launch and library cleanup tests and the Rust sample list check
passed. A damaged final notice.ogg in a temporary theme produced the same
decoder message and exit status after eleven successful opens. No database
was written. A normal Linux run saved its song, matched all 96,000 lyric
channels and exited normally. The joystick tester matched all seven key lines.

### Instrument draw batches

The Rust neck renderer submits all drum fill pads with separate strip
ranges in one upload. It appends flame triangles in fret order and flushes
on an animated star power texture change. It still samples power per fret
and clears the kick lane. Four focused Rust checks passed. A Linux GL
fixture with four independent strips and five overlapping flames produced
identical values for all 230,400 RGB channels in two draws versus nine.

### Song picker locale

Search and sort now borrow the same chart locale used for preview notes
and scores. The separate browser locale adapter and second locale field
on the picker frame are gone. The MSVC path comparison remains separate
from ICU. Seven catalog tests passed. A Linux session selected the second
song by text, rescanned, previewed it and entered singing with that song.
The exported list matched after normalizing the temporary directory.

### Playlist and artwork shuffle

Rust now permutes both lists. With libstdc++ 11 and newer it uses a
fresh MT19937 and paired uniform draws through length 65,535, then single
draws. Other STLs supply a permutation of indices only. Rust applies it in
place without cloning live charts. The seed still comes from the original
random_device, independent of the shared CRT sequence.

Both Rust paths matched 246 seeded native orders including the pairing
boundary and multiple engine cycles. Linux and the Windows MinGW reference
under Wine agreed on all 1,686,342 indices. Playlist snapshot and background
handoff tests passed. The Linux release target linked successfully.

### Direct effect mixing

Effect playback now sums decoded samples straight into the output block.
It preserves the intermediate rounding after the stream gain, signed
zero, seek behavior and the ring cursor. An effect keeps only its position.
Nine focused mixer, callback and stream checks passed, including a sample
bit comparison with the previous two-pass mix. Median Linux release time
for one active effect at 128, 512 and 2048 samples went from 57, 215 and
779 ns to 33, 117 and 424 ns over eleven runs of 20,000 blocks each.

### Steady song volume

Once the fade reaches exactly one with zero slope, the mixer can apply
the volume directly. The full stereo fade loop still handles ramps and
early stops. Four focused checks passed. The reference-loop comparison
covered every signed 16-bit value, six volume levels, both center-channel
modes and a trailing left sample. For 128, 512 and 2048 samples, median
release time for the steady volume pass alone went from 89, 331 and
1361 ns to 10, 35 and 140 ns over eleven runs of 20,000 blocks each.

### Preloading callback storage

The output remembers the largest interleaved buffer supplied by the
device. Enqueuing a song prepares its mix buffer on the producer thread
and reserves space for the new active and retired entries. Larger host
blocks can still grow the buffer. Four focused checks covered priming,
variable sizes, replacement, crossfade retirement and concurrent seeks.

### Windows desktop refresh at d6ca5943f

The Windows x64 release reached the song browser, played a generated
H.264 AVI with reordered frames during vocal gameplay and exited normally
under Wine 10 in Windows 11 mode. The captured frame contained all seven
test colors. The portable folder and ZIP matched all 722 staging files.
Physical Windows and macOS tests remain outstanding.

### Large audio and MIDI tables

On 64-bit little-endian GNU builds Rust now handles table growth through
10,273 entries. A rehash traverses the old groups in order and preserves
the first occurrence of duplicate device IDs or names. A full table
handed to the STL is restored at its current size before the next growth.
Other standard libraries still supply their own order. Linux and MinGW
agreed on all bucket counts used here. Five targeted checks covered
stems, microphone columns, effect reloads, sample bits, native handoff and
simultaneous MIDI priority including both sides of the size limit.

### Preview tempo analysis

Rust supplies the analysis window and one fixed 768-sample mono block.
The aubio adapter now returns the raw onset value. Rust reads beat times
and requests the period only on the first hit. The extrapolation limit
uses the actual stereo capacity and hop. Two decoder tests included a
beat-for-beat comparison with the reference aubio loop. Four targeted
Rust cases covered snapshot ownership, cancellation and publication.
The MinGW tempo translation unit passed a syntax check.

### Frame selection

Rust selects the loading or gameplay layer through one render operation.
A startup draw failure reaches the launcher before panel creation, while
a gameplay draw failure displays its notice once and resumes next frame.
Three launcher tests passed, including both failure paths. A live Linux
song entered singing through the loading screens and matched all 96,000
lyric channels. The final fixed-block aubio build also matched the original
beat loop.

### Catalog lookup

Rust indexes ASCII artist and title pairs once a byte-length group reaches
32 rows. Lower-ID Unicode candidates still pass through ICU in order. Five
Rust cases and four native catalog tests passed. In a release benchmark of
4,096 lookups among 4,096 equal-length numbered titles, median time fell
from 246 ms to 0.334 ms. Eight titles took 0.583 and 0.584 ms respectively.
This measures lookup alone, excluding scanning and media reads.

### Song sort keys

The scanner and saved catalog now borrow unchanged UTF-8 fields as Rust
byte slices. Transcoded, reordered and custom regex results move into
Rust-owned buffers. Restored records reuse owned bytes when validating
UTF-8. The C++ test helper now reads the actual saved catalog. Six Rust
and seven desktop checks passed, including a marked UTF-8 pair with
embedded NULs, locale changes, custom patterns and cache rebuilding.

### Paragraph direction

The ICU adapter returns the paragraph direction or the native error code
and name. Rust applies the original mixed-direction rule, logs the raw
text on failure and falls back to left-to-right. The live ICU test for
Latin, Hebrew and mixed text and a Rust error-path test passed.

### Paired drawing transforms

Rust changes both model and tint before uploading the shared matrix
block for a cover, its reflection, or a fret model. A change to both
now takes two uploads including restoration, previously four. The
color-only and unchanged cases still avoid full uploads. Three focused
tests passed, including bitwise comparison of all four matrices during
nested cover and mirror draws and after both pops. Linux captures of the
ten-song browser matched outside the selected cover and its reflection.
That cover pulses with the preview clock. Its channel values differed by
up to two between these two live runs.

### Nested OpenGL diagnostics

The driver passes a typed marker for each nested draw boundary. Rust
owns the operation and checkpoint names, keeping static slices in the
thread-local stack. Three tests passed for nested errors and parent
restoration. A Linux GL context running ten diagnostic checks per quad
took a median 66.61 ns per sequence, down from 110.23 ns over nine
200,000-iteration samples. This excludes geometry and actual draw time.

### Direct text rasterization

Rust owns the configured Pango drawing layout and opens a second layout
only when it needs tab measurements. Cairo paints directly into the
cleared ARGB pixels, avoiding a temporary group and a full-surface copy.
Four focused tests passed. A Linux comparison covering 1,656 combinations
of text, typeface, size, style, translucent fills and outlines matched all
107,290,752 bytes of dimensions and pixels, including tabbed labels followed
by plain text. Median paint time in those runs was 73.0 versus 65.3 µs.
A live song matched all 96,000 channels of the reference lyric strip.

### Shared controller startup

Both live entry points open the controller host in Rust after starting
SDL. Recorded input avoids hardware entirely. The tester starts the
same window class used in gameplay. Removed the extra window adapter and
controllers.hh. Two joystick cases and the launch-order test passed. The
live Linux tester printed the seven expected key and modifier lines and
closed normally on Escape.

### Desktop library access

The song picker, playlist, stage and player screens now borrow the Rust
library directly. CatalogView combines the current view with the loader,
history and chart locale for each operation. Removed game/songs.cc. The
remaining Songs header serves list consumers outside the game screens.
The library still lives through close_screen. Four native catalog and
three Rust view and playlist checks passed. In a Linux session, filtering
for the second song, rescanning and starting it kept the expected audio
selection, produced the same normalized song list and exited normally.
The six affected Windows translation units passed MinGW syntax checks.

### Packet retry policy

Rust reads the codec's EOF and EAGAIN values once per worker. It handles
raw send and receive results and requires the second submission to
succeed after draining. Error paths keep the native operation and path.
Two Rust checks and seven decoder tests passed, including a simulated
second EAGAIN, the delayed AVI rewind and a rejected packet.

### Resampler recovery

Rust handles swr_convert_frame results, tells the native handle when
to reconfigure and retries the current frame at most once. A skipped
conversion leaves the timeline untouched, while a successful conversion
with no output consumes its input. Two Rust tests and three desktop tests
passed, including stereo to mono to stereo, two sample rates, and a
second format-change error followed by a valid packet.

### Windows 11 x64 build b94fbf6e6

The release includes the new packet and resampling logic. The build
caught a missing explicit configuration include after the controller
header was removed. The corrected default-feature build reached the vocal
stage and displayed the generated H.264 AVI bars under Wine 10 in Windows
11 mode, then closed normally. All 722 files in the portable folder and
ZIP matched staging. Native hardware playback still needs verification.

### End-of-video cleanup

At EOF the decoder wakes to release returned image buffers outside the
queue lock. Late uploads no longer make the renderer free the final
pictures in a batch. Five Rust queue checks, four video integration
checks and four desktop decoder tests passed. In eleven synthetic runs
with twenty 1080p frames returned 2 ms apart, median total render-thread
queue time fell from 6.35 to 0.47 ms and the median slowest return fell
from 5.93 to 0.033 ms. The timing excludes conversion and GL upload.

### Shader block setup

Rust looks up each linked program's block index and skips missing
blocks without changing the slots or offsets of later blocks. It also
owns the range and binding diagnostic checkpoints. The missing-block
and stereo rebuild tests passed. A live Linux red/cyan singing frame
matched the reference across all 96,000 sampled lyric channels.

### Steady view setup

Rust tracks the exact stereo uniform bytes per GL context. Shader
rebuilds, eye compositing and GL errors invalidate the cached value.
Clear color, culling and framebuffer sRGB are set during initialization.
Each pass still restores blending, depth and the indexed viewports.
Three focused checks passed. Live mono and red/cyan singing each matched
all 96,000 reference lyric channels without GL errors on Linux.

### Stereo image formats

Rust now supplies the original color and depth attachment targets,
formats and element types. The GL adapter maps each target to its texture.
Both framebuffer tests passed, including failure recovery. Red/cyan
singing matched the 96,000 reference channels on Linux.

### Lyric vertex uploads

Rust groups contiguous visible syllables that use the same highlight
state, retains their original texture order and reuses a vertex vector.
Each group shares one vertex upload and shader binding. A single label
keeps the existing direct draw path. Six glyph tests passed and the
five-part Linux singing fixture matched all 96,000 reference channels.
A ten-texture GL comparison with overlapping quads matched all 76,800
RGBA bytes. At 320 by 60, median draw time over 21 alternating samples
was 58.14 microseconds with separate uploads and 53.92 with one. At a
one-pixel viewport width the timings were effectively equal.

### Per-context uniform buffers

Each Rust shader collection queries the driver's offset alignment once
when allocating its buffers. The allocation size, program bindings and
draw offsets share the same layout through shader resets. This removes
the native process-wide layout cache. Four ShaderPrograms checks passed,
including one allocation and alignment query across a stereo reset. The
Linux red/cyan capture matched all 96,000 reference lyric channels.

### Per-session microphone feedback

Singers owns the live notes and stars by vocal part. Multiple microphones
on the same part apply their updates in order. A part with no microphone
draws with the original NaN power and no stars, without allocating a
feedback vector for all its notes. Leaving or reselecting parts drops the
feedback independently of the song. Player entry, the staff and scoring
now read the chart. The native mutable player-entry accessor is gone.

The shared-microphone test reuses the same immutable chart for a second
take and checks that no stars or power carry over. Six focused Rust unit
tests, the microphone startup integration test and the desktop TXT
reload test passed. The Linux singing capture matched 96,000 channels.

### Audio backend and startup flags

The PortAudio adapter returns the native API index or error. Rust treats
only paHostApiNotFound as a missing backend and sets the output priming
flag for playback and duplex streams. All eight DeviceSetup cases passed,
including input-only startup, duplex startup and error fallback.

### Audio callback commands

A stage command resolves the stem once for both gain and pitch. The
producer marks batches containing effects so ordinary mixes skip a
callback scan. A busy effects bank still defers the entire marked batch.
The preloader prepares the completion log text and hands its buffer to
the log writer when playback starts. Three unit and three integration
checks passed. Median submit-and-update time in a release harness with
one, three, six and twelve reversed-order stems changed from 23, 40,
72 and 166 ns to 18, 32, 53 and 109 ns. These timings exclude decoding,
device latency and PCM mixing.

### Last screen exit

Rust now saves configuration, releases the browser guard, stops the
optional list consumer and leaves the active screen while the session
and window are live. The Game destructor no longer calls into the screen.
Four launch checks passed, including a failed loading draw before the
consumer starts. A Linux session exited normally from the singing screen
and matched all 96,000 reference lyric channels.

### Packet selection and seek completion

Rust now distinguishes demux read failures from codec backpressure,
skips other streams before advancing a transport seek and drains delayed
AVI pictures only at genuine EOF. It flushes video only after a successful
backward seek. Three unit checks and seven desktop decoder checks passed,
including failed seeks, the reordered AVI rewind, rejected packets,
cancellation, retry and stereo/mono transitions.

### Webcam frame exchange

The renderer takes the latest complete frame while the camera worker
copies BGR rows outside the queue lock. The worker reuses up to two
spare buffers and checks a generation before and after the copy to
discard reads superseded by pause, shutdown or another frame. The GL
thread checks running state and takes the frame in one lock.

Both Rust camera checks and two desktop capture cases passed. With a
synthetic 3840 by 2160 frame, a concurrent running-state query took
1.64 ms before and 0.35 microseconds after the change, measured as the
median of nine 32-query runs' 90th percentiles. This measures queue
contention only. No physical camera was used.

### Windows 11 x64 package at 984f6d502

The incremental MinGW release build includes the revised packet and
seek handling, microphone feedback, mixer, camera exchange, shader
layout, lyric uploads and screen shutdown. Wine 10 in Windows 11 mode
entered vocal gameplay, displayed generated H.264 AVI color bars,
saved the song database and exited normally. All 722 runtime files in
the portable folder and root ZIP matched staging. No user video is in
the package. Physical Windows audio, video and input devices are untested.

### Instrument drawing lifetime

Rust now owns the fretboard and sustain program bindings, depth pass and
outer GL error checkpoint. The same renderer handles strips, fret models,
flames and the meter. Removed the C++ instrument batch and its per-stage
allocation. The Rust pass restores the saved program before disabling depth
on an early return.

Five focused tests passed. A 320 × 240 Mesa comparison with the old batch
matched all 230,400 RGB bytes across board, bar, tail, model and triangle
draws. A temporary Rust harness exercised the pass with a recording painter
and forced errors after an explicit release and during a sustain. It restored
each binding once and left depth mode last.

### Video conversion results

The FFmpeg adapter checks native frame pointers, formats and buffer sizes,
then returns the row count from sws_scale. The Rust reader reports a negative
result with the codec diagnostic and rejects a short frame before publication.
The new decoder fixture reproduced both bad frames reaching the queue with
these checks disabled. Four targeted tests passed with the checks enabled,
including the next frame's AVI timestamp, delayed frames after rewind,
rejected packets and cancellation while the frame queue is full.

### Singing screen state

Removed the singing screen's generated C++ interface. Timing, playback
shortcuts, grading, menus and instrument frames now use Rust types directly.
Stage drawing reuses the panel frame. Rendering, preparation and notifications
borrow the chart immutably. The separate song edit is limited to loading,
inserting missing mix stems and releasing notes on exit.

Sixteen stage, control and guide tests, eleven singing integration tests and
the lyric rewind test passed. A Linux desktop run entered vocal playback,
matched the reference lyric crop (96,000 RGB bytes) and exited normally.

### Vocal scoring and graph data

Vocal notes, readings, feedback, stars and per-player updates now stay in
safe Rust. The graph and score models also use ordinary Rust fields for
staff geometry, lyrics, themes and placements. The graphics bridge retains
the driver calls and the note range used by the native scaler tests.

Twelve focused microphone and drawing unit tests, fourteen scoring and
layout integration tests and seven native note scaler tests passed. The
Linux vocal gameplay capture matched the same 96,000 reference RGB bytes.

### Shared vocal parts

Each performance now prepares one immutable set of scoring notes per
selected part. Microphones keep separate cursors, feedback, pitch history,
line scores and lights. The shared notes remain valid after chart teardown.
A new test first detected separate note buffers on a repeated part, then
verified shared storage and independent hit, miss and silent scores.
Seven focused scoring, assignment and restart cases passed.

In an isolated Linux release measurement of scoring session construction
and destruction (2,500 syllables, median of 15 runs of 400), one microphone
took 1.64 µs before and 1.65 µs after. Two went from 3.25 to 1.65 µs, four
from 43.0 to 1.70 µs and eleven from 180 to 1.85 µs on a shared part. These
timings exclude device setup and thread startup.

### Playlist and artwork order on libc++

The Rust shuffle now detects libc++ using the host compiler. It draws low
bits from the same MT19937 engine and chooses among the remaining entries
from the front. The GNU paired shuffle is unchanged. The fallback stays
available for other libraries and lists longer than the 32-bit draw range.

Both shuffle tests passed against libstdc++ and libc++ on Linux. An
independent libc++ 21 reference matched all 462 permutations across six
seeds and sizes through 65,537 entries. This checks the library convention
used on macOS, with native macOS testing still outstanding.

### Audio mix and controller order on libc++

Rust now reproduces the libc++ bucket growth and iteration order for
song stems, effects, microphone columns and MIDI ports. Names use the
host's string hash, including the platform ABI. Unrecognized libraries
and tables above the verified sizes retain the original fallback.

A generated comparison exposed a collision that moved two ports out
of order. The regression case now keeps the current group open when a
collision is moved to an earlier bucket. All 30,848 generated port lists
then matched libc++ 21. Six targeted tests passed on each of libstdc++
and libc++ on Linux, including bitwise comparison of mixed samples,
effect growth and removal, port priority and duplicate stem selection.

### Equal-time dance steps and artist ties on libc++

The Rust sort for libc++ 18 and newer preserves the order of tied
panels in dance charts and equivalent collation keys in song list
exports. It reproduces both the normal partitioning and the depth
limit's heap ordering. The existing GNU implementation stays in use
with libstdc++. Other versions retain the host comparator.

Three targeted tests passed on each library. A separate libc++ 21
reference matched every index of 15,132 generated lists in both normal
and heap ordering. The corresponding libc++ 22 outputs for sort, MIDI
tables and shuffle were byte-identical to the libc++ 21 references.

### macOS desktop core at e75796d7f

Cross-compiled the Rust desktop core for aarch64-apple-darwin and
x86_64-apple-darwin with Rust 1.88, Zig 0.14.1 and the macOS 11 deployment
target, with the web server disabled. Both LLVM 22 universal archive
slices matched their corresponding individual builds byte for byte.
This did not link or run the macOS application.

### Stereo texture lifetime

The Rust stereo scope now saves the color program change after a
successful bind. It restores that change after the last eye or on a
setup or eye failure. The window owns the binding directly. Immediate
driver calls borrow it without reference counting.

Four focused tests passed, including failures before binding, during
setup and on the second eye. Linux Mesa matched both the red/cyan
gameplay crop (96,000 RGB bytes) and the existing 230,400-byte
instrument reference.

### Image lifetime on screen changes

Each Rust screen image owns its upload ticket and releases it before the
texture handle. The renderer only creates the GL handle and lends its
upload interface. Movie, camera and glyph buffers still use their own
direct upload paths. Dropping an applied ticket no longer locks the
decoder queue. Cancellation and shutdown release completed pixel buffers
after unlocking.

Seven focused Rust tests and ten desktop texture queue tests passed.
A Linux gameplay capture matched 96,000 reference RGB bytes. A separate
browser run filtered to the second song, rescanned, kept the selection,
played it and exited normally with the same exported song list.

### Legacy song and theme text

Rust decodes valid UTF-8, UTF-16LE, UTF-16BE, Windows-1252 (including
CP1252) and ISO-8859-1. The chart parser borrows valid UTF-8 and ASCII
in compatible encodings. ICU still handles unsupported names, malformed
input, case mapping, collation and bidirectional text. Signature removal
stays with the caller so explicitly declared encodings keep the original
chart parser behavior.

Six Rust checks and four desktop tests passed. A Linux release comparison
against ICU matched all 98,400 generated inputs, including malformed
sequences and embedded zeros. Median time per 300-line chart over 11
batches of 700 conversions fell from 9.1 to 6.1 microseconds for Windows-1252,
7.5 to 6.2 for Latin-1, 7.4 to 0.24 for UTF-8 and 9.2–9.3 to 6.7–6.9 for
UTF-16 in both byte orders.

### Resampler output capacity

The codec returns a nonpositive output capacity to the Rust reader.
Zero consumes no input time. A negative capacity reports the original
swr_get_out_samples error even if the numeric code matches a format
change. Only an actual conversion can trigger the format retry. Native
plane checks and allocation still protect the borrowed sample buffer.

Four decoder tests passed, including a failed size query followed by a
zero capacity and a good packet, repeated format changes, packet retry
and stereo/mono transitions at two sample rates.

### Playlist edits during drawing

Playlist navigation, popup commands, layout and countdown are ordinary
Rust types. The queue and snapshots share an Arc of chart handles. Edits
copy the vector only when another reader still needs the old order.
An invalid index leaves the snapshot alone. The native consumer borrows
a slice for the lifetime of its snapshot.

Twelve playlist tests and seven screen and browser checks passed,
including concurrent edits, stale choices and playback selection.
On Linux a swap and snapshot with no older frame held took 11 ns for
both 256 and 4,096 entries, down from 999 ns and 26 microseconds.
With an older frame still held, 4,096 entries took about 26 microseconds
in both versions. Reading an unchanged snapshot went from 10 to 6 ns.

### Windows 11 playlist and audio build

Refreshed the root x64 folder and ZIP from 1ada7a936. All 722 files
matched staging. Under Wine in Windows 11 mode the build entered the
browser, started a generated H.264 AVI, displayed its color bars with
the vocal layout active and exited normally. This check covers the
portable build under Wine. Native hardware checks remain open.

### Video buffers across resolution changes

The Rust video queue takes the newest correctly sized RGB allocation
from the pool. A different stride can stay available for the next frame
when space permits. A full pool makes room for a new frame size. Old
buffers evicted by the decoder and uploads rejected by the renderer are
released outside the queue lock. The 20-frame and 512 MiB limits remain.

Seven queue checks and four reader checks passed. These cover mixed
strides, a full pool, pixel padding, cancellation, AVI rewind, delayed
pictures and failed conversions.

### Stereo capability lifetime

Rust queries viewport array support once after creating each supported
OpenGL context. Shader compilation and frame setup share that result,
including after a theme reset. The desktop reads the current fullscreen
state alongside it and avoids a driver lookup on each stereo draw.
Five viewport and render checks passed. A Linux red/cyan singing frame
matched the 96,000 reference lyric RGB bytes with no GL error.

### Texture filtering

The GL adapter reports anisotropic filtering alongside viewport array
support at context creation. Rust selects the original factor of 16 for
supported contexts when configuring a texture. Repeated movie uploads
use the existing filter. This removes a driver query from each new glyph
and image. All seven upload checks passed and the reference Linux lyric
capture matched all 96,000 RGB bytes.

### MIDI input ownership

The Rust controller keeps the opened MIDI streams and their device IDs
in polling order. Only IDs cross the compatibility sort boundary.
Permutation cycles move the handles in place and also serve the native
shuffle fallback. The adapter returns PortMidi's read count alongside
the message. Rust accepts exactly one event, advances after an empty
read or error and restarts at the first port after a note.

Six MIDI tests, the shared shuffle permutation check and a desktop
startup test passed. The input adapter also compiled without PortMidi.
The desktop joystick diagnostic matched all seven expected keyboard
lines and exited normally. No physical MIDI device was available.

### Dance step records

Removed the dance CXX bridge. Step records, release times and scoring
now stay in Rust for every ordering path. The compatibility sorter
receives only end times and returns indices. Sprite draws use the
existing renderer interface. The Linux desktop linked and four focused
tests passed, including 553 comparisons with the platform sort, the
stopped clock and sprite batches split by feedback and texture.

### MIDI file reader

Removed the MIDI file bridge and moved its six disk-based C++ fixtures
to Rust. Tempo, lyric, track and arrangement records no longer have a
C++ layout. The six old tests passed before removal. All twelve focused
Rust cases passed, including the translated fixtures and the browser to
gameplay reopen test.

### Instrument parts

Removed the guitar CXX bridge. The shared song retains its vector of
parts, with each part, fret lane and note span opaque to the native host.
The desktop cache test now checks the guitar, drums and keyboard flags
regenerated from the restored parts. It passed together with six Rust
checks covering cached charts, guitar holds, drum fills and chords.

### Chart parsing and staff ranges

Rust owns the intermediate metadata, XML sentences, voices, syllables,
corrections and dance chart data. Removed unused parser exports, the
native note header and the graph scaling bridge. Each vocal display now
owns its graph directly. The fixed range and mode selection cases moved
from C++ to Rust. They check all six modes, single notes, time windows,
pitch bounds and rests.

The 13 original scaler cases passed before migration. Fourteen selected
Rust chart tests, three staff tests and ten desktop parser checks passed.
The two Rust live lyric imports also passed after moving syllables.

### Changing labels

Changing single labels reuse their texture and configured Pango layout.
Static labels release the layout immediately. Repeated lyric syllables
still share images and a failed upload leaves the label eligible for retry.

Seven focused tests passed. A comparison of 600 label updates matched
19,497,468 GPU readback bytes. Median upload time dropped from 5.58 to
3.02 microseconds on the local Mesa driver. Typing a song search in both
builds produced identical 640 by 360 RGB captures.

### Mid-song audio format changes

The Rust decoder now checks both FFmpeg resampler calls when the input
format changes. It initializes only after successful configuration and
retries conversion only when both operations succeeded. Native code
keeps the FFmpeg frame and context pointers.

Five decoder tests passed, including a stereo to mono to stereo stream
with two sample rates. New failure traces exercise each operation and
verify the diagnostic, next packet and first sample after recovery.

### Shader selection for screen and instrument draws

Rust now chooses the color, texture, object or dance program and owns
the scoped restore across drawing failures. Background drawing keeps
the texture program active. A primitive that already has the desired
program cannot change it, so it avoids an extra call into the window.
The diagnostic stack advances directly on a successful GL check.

Ten focused tests passed. The instrument harness matched 230,400 RGB
bytes. Normal and red/cyan karaoke matched 96,000 bytes each. In three
paired runs of 15 batches of 12,000 quads on Mesa the median of the
run medians was 643 ns per draw before and 633 ns after. The ranges
overlap, so this is a check for regressions rather than a speed claim.

### Player and song identity during score entry

The profile rows, prompts, actions and localized strings are Rust types.
Song and player lookups return optional IDs, including zero as a valid
match. The live score store owns the book directly. Selection still
credits the first matching ID when the same name occurs more than once.

Twenty selected Rust cases and seven desktop tests passed. The empty
picture fixture moved to Rust and now exercises an explicit zero ID.
The desktop tests cover accented names, duplicate and restored catalog
entries, retained selections, score ordering and database recovery.

### Window shader state

Startup, direct rendering, the stereo buffer and composition now use
the same Rust shader binding as screen draws. The window receives the
initial lyric block and offset explicitly while Rust updates the shader
handles. Invalidating saved bindings before compilation also prevents
restoring a deleted program when a rebuild fails.

Six focused Rust tests passed, including failed draw cleanup and reuse
of driver IDs. Both live lyric strips matched their references again.
The Rust desktop core and CXX bridges compiled with Rust 1.88 for Intel
and Apple Silicon macOS. Both slices of the universal archive matched
the original target libraries. This does not exercise the Apple window,
driver or installed bundle.

### Guide playback and idle sound effects

Guide notes, preparation states and decoder requests stay in Rust.
The callback locates the first eligible guide note by binary search
for ordered tracks. Nonmonotonic and unordered ends keep the original
linear traversal. Turning the guide off skips copying the vocal track.
Idle sound banks skip the lock and sample loop. A busy bank leaves
the pending effects active for the next block.

Eight Rust checks and four desktop audio cases passed. The guide
matched sample and phase bits for seeks, ties, rests, overlapping notes
and NaNs. With 24 idle effects the median time to finish a 256-sample
block went from 52 to 3.3 ns on this host. Past 4,000 ordered guide
notes it went from 1,240 to 88 ns.

### Cache memory during rescans

Rust consumes each JSON row independently. Malformed rows still count
as skipped, and an invalid document still discards the entire list before
drawing any random indices. A zero timestamp keeps only the lookup path.
It still causes a stat and a new parse, as in the original loader.

After a matching header is restored, the scanner reuses its strings in
the outgoing cache. It captures collation keys and derived fields before
publishing the live song. Repeated roots retain the song and timestamp
so browser edits remain visible. A failed link preserves the input row
for retry.

Fifteen focused Rust cases passed. A Linux desktop launch with 12,000
stale records reached the main loop at a high-water mark of 215,928 KiB,
down from 260,712 KiB. Rewritten files matched. A second check refreshed
two matching cache rows with obsolete keys, compared the exported song
list and started the selected song while the search filter was active.

### Installed settings lookup

The registry publishes the installed name table once at setup. Normal reads
borrow bindings directly. Late names still get persistent defaults on first
access and appear in sorted restart snapshots. Group reads skip missing
names without adding them. The late-name lock is released before reading
individual values.

Seven registry tests and five desktop launch, device and sort cases passed.
The five-value snapshot check with 115 keys stayed near 60 ns per call.

### Stage and retained song selection

Rust resolves the active chart through NowPlaying and constructs the player
screen's score view from the same session. A missing selection now returns
a gameplay error before reading the chart or loading notes. The native
adapter still lends the mutable chart for loading, stem insertion and
teardown. Input claims use the practice screen's existing router access.

Seven Rust stage tests and four desktop score history tests passed. The
results test checks that a later selection changes the active chart while
the retained vocals still belong to the graded song. A Linux desktop run
rescanned two songs with a filter active, played the selected second song,
reached vocal layout and exited normally. The exported list matched.

### Reader-owned audio conversion

The decoder worker owns one growable, 64-byte-aligned S16 stereo buffer.
It checks the output frame count against the signed FFmpeg byte limit
before allocating and lends only that region to the resampler. FFmpeg
retains a format descriptor between calls and clears the borrowed plane
on return. Capacity errors, skipped empty frames and successful conversions
that produce zero samples still have distinct clock and retry behavior.

Two Rust checks and seven desktop decoder, beat and preview cases passed.
The recording codec fills an unused tail with full-scale samples to detect
an overlong write to the ring. All 33,000 downmixed float samples from the
stereo to mono to stereo AAC fixture matched the previous Linux build byte
for byte.

### Texture wrapping

Rust tracks the wrap mode on each allocated texture and records the bound
texture checkpoint even when the previous mode is reused. The GL adapter
sets both axes together. A trial cache for the last bound name saved 5 ns
per repeated bind but added 3 ns when switching textures, so it was removed.

The sampler and nested diagnostic tests passed. The Linux stereo lyric
capture matched all 96,000 reference channels after removing the cache.
The final binding and diagnostic benchmark measured 47 ns for repeated
draws and 50 ns for alternating textures, within 1 ns of the earlier
medians rounded to whole nanoseconds.

### Practice and performance state

One Rust Performance owns the selected and graded songs, controller state
and audio session. The input batch releases its borrow before entering a
panel. Practice, singing and score entry now split the state in Rust. The
adapter only lends the mutable shared chart while a stage edit is active.
Menu commands, navigation state and row geometry are ordinary Rust types.

Five menu integration tests, the targeted practice, navigation and grading
cases and three desktop launch and history tests passed. The Linux desktop
entered Practice, played its music, returned to the menu, rescanned a
filtered list, played the second song and exited normally.

### Controller event ownership

Device kinds, source IDs, joystick events, actions and instrument claims
stay in Rust through dispatch. Claims keep the event queue handle directly.
The router still holds a weak reference so dropping a claim releases it and
the next event starts a new queue. The desktop bridge retains the navigation
button and menu codes used by the browser tests.

All twelve input integration cases and eight focused desktop event, practice,
join, scoring and drum tests passed. The raw device case checks the joystick
and MIDI bit fields including the channel. The Practice to Songs desktop
run also passed with these types.

### Rust audio device settings

The assignment grid, channel choices, command line requests and stream
routing plan no longer cross CXX. The device screen stores the assignment
directly and allocates its rows and channel columns from the known counts.
All eight device integration cases, two capture routing checks and the
focused device panel and assignment report tests passed.

### Microphone ring copies

The producer and consumer now split each copy at the ring boundary.
Acquire and release operations and the final cursor check are unchanged.
The new reference queue test compared sample bits for one, two, three
and eight channels with partial frames and overflow. Five capture tests
passed, including the monitored output across pause and the pitch checks.

On Linux, capture of one channel in a 480-frame stereo block took 292 ns
at the median, down from 633 ns. Reading a 1,024-sample analysis window
took 167 ns versus 692 ns. These measurements cover the sample copies.

### Microphone setup and pitch analysis

Each microphone now owns its sample rings and analyzer directly in the
shared input allocation. The fixed 1,024-point window and FFT weights are
initialized once. The transform reads pairs from opposite halves of the
input in bit-reversed order and folds the first butterfly into that copy.
Phase, levels, tones and working bins remain independent per microphone.

The impulse test and targeted worker, practice, device, capture and analyzer
tests passed. A Linux comparison at 8, 44.1, 48 and 96 kHz matched all
3,312,397 bytes of FFT bins, peak levels and tone records across 256 windows.
After the one-time setup, median microphone creation fell from 10.7 µs to
0.25 µs and a 200-sample analysis step from 11.1 µs to 10.0 µs.

### Song browser presentation

Rust owns the picker, cover cache, carousel geometry, captions and drawing
state together. A frame borrows the active performance directly for audio
and controller access. The host no longer constructs the browser layout
or initializes its menu position.

Seven Rust checks and four native browser cases passed. In a Linux desktop
run, filtering to the second song, rescanning and starting gameplay kept
the selected audio and produced the same exported song list.

### Score entry and native test clocks

The player screen owns its entry, artwork and score display directly.
Panel views no longer allocate a second box for the screen selector.
Profile filtering and score submission use Rust references for each
operation. The native integration tests keep their real ICU and chart
inputs through a separate fixture interface. CMake enables it for ON
and AUTO test builds. With BUILD_TESTS=OFF the application has no replay
clock override or native profile test interface.

Ten targeted unit checks, nine profile, score and database integration
checks and nine native cases passed. These include the 299/300 ms preview
boundary, accent matching, player selection, saving scores and launch.

### Stereo frame ownership

The SDL system keeps its stereo buffer in Rust through resize and nested
screen draws. Rust chooses the color attachment, scopes shader changes and
draws the two eyes in order. The GL adapter receives a quad and no longer
calls back into the window to fetch a buffer during a draw.

The render failure and ordering checks and both stereo layout tests passed.
A Linux singing frame matched each saved sample in normal and red/cyan
modes (96,000 RGB bytes per mode) with no reported GL errors.

### Shared texture upload path

Rust now prepares the new texture dimensions, filters, pixel format and
mipmap count from the last uploaded state before calling the driver.
Browser artwork and placeholders, video, camera frames and dynamic text
use the same preparation. A failed transfer plan leaves the target alone.

The native ticket test now inspects the placeholder and decoded image
metadata. Five queue cases and thirteen Rust texture checks passed.
The Linux vocal frame matched all 96,000 reference bytes and a separate
gameplay run displayed the expected colors of a generated H.264 AVI.

### Decoder ownership

Each decoder now shares a single allocation for its queue and cancellation
flag. The worker checks cancellation between packets without taking the
queue lock. Shutdown still wakes any producer waiting for space or a seek
before joining it. Tracks, effects and movies own their readers directly.
Only the native decoder fixtures transfer individual readers by box.

Twenty-one Rust checks and nine native cases passed, including blocked
writers, effect removal, replacing a pending song, preview analysis,
seeking at EOF and all pictures of the reordered AVI after rewind. The
macOS Rust archives built for Intel and Apple Silicon and the slices
extracted from the combined archive matched their separate builds.

### Beat delivery during preview

The picker no longer needs a mutable chart on every frame while waiting
for tempo analysis. The producer publishes a ready flag while it holds
the batch lock. A busy read still defers delivery and a successful
read clears the flag under that same lock. Restarting a preview gives
the new selection a separate flag and batch.

The restart check now covers the pending flag before and after each
delivery. Five Rust checks and five native cases passed. The root
Windows package is from the preceding decoder commit, 9ee060225.
The 722 files matched staging and the synthetic AVI was visible in
vocal gameplay under Wine in Windows 11 mode.

### Shared song list snapshots

The browser and exporter can hold the same list of chart handles. The
first append to a shared list copies the previous prefix. A filtered view
retains only the matching charts. Clearing the store releases its old
list outside the publication lock and still signals an empty scan.

Eight Rust checks and six native cases passed. A Linux desktop run kept
the selected media during a filtered rescan and entered the vocal stage
with both cover links in order and the same song records. The test
supplies a working-directory covers folder as the original exporter uses
relative paths for those links.

On Linux, taking an unchanged 12,000-song snapshot fell from 90.4 µs to
7 ns at the median. Publishing those handles with a refresh after every
512 songs took 1.24 ms versus 1.46 ms. This measures list ownership and
publication separately from disk reads, filtering and sorting.

### Desktop settings lifetime

Rust loads the schema and user overrides in a private registry and publishes
it once the paths, theme choices and profiler are ready. Native screens
borrow that registry. They no longer own a mutable global box. The
headless host maintains independent fixture settings for individual tests.
The replay patch still applies with the new lookup.

Nine Rust tests and five native cases passed. Linux startup with an
isolated configuration exercised the version and audio-help exits.
A normal desktop session then completed the filtered rescan, song list
export and vocal gameplay checks with no errors logged.

### Frame and scene drawing

A Rust frame now borrows the desktop and painter and uses the same
transform stack, shader selection, restoration and GL diagnostic scopes
as ordinary scene draws. The window lends its drawing state only for
individual changes so nested loading frames can still use the same
context. The host no longer implements a second set of these callbacks.

Six render, stereo and nested diagnostic checks passed. The normal and
red/cyan Linux samples each matched all 96,000 reference bytes.

### Window and text settings

SDL mode selection, resize, frame rendering and the lyric and graph
painters read the installed Rust registry directly. The window and text
interfaces no longer return the registry through C++.

All six surface and viewport checks passed. During Linux vocal playback
the window changed from 640×360 to 800×600 and back. The restored lyric
strip matched the 96,000 reference bytes and playback exited normally.

### Frame setup

The frame loop keeps a binding to the FPS option and reads its current
value before each draw. Ordinary builds no longer cross into C++ to look
up the option. Native fixtures retain the scripted frame callback. The
replay patch enables it explicitly even when tests are off.

Five Rust frame tests and four desktop launch cases passed, including
draw recovery and failed screenshots. The replay patch applies cleanly.

### Desktop session construction

Rust now builds controller, audio and current-song state by value inside
the performance. The same audio startup is used by the game and audio
diagnostics. Native test adapters box sessions only when a C++ fixture
needs to own them. Audio callbacks still have stable addresses and the
streams still close before their backing resources.

Six Rust event, joystick and queue checks and eleven native launch,
device and effect cases passed.

### Desktop configuration startup

The Rust launcher loads and installs settings immediately after logging
the build features. Only embedded launches ask their host to prepare a
registry. Three launch cases passed. The Linux executable returned its
version without loading data, then loaded the schema and isolated user
overrides before listing the audio backends in a separate run.

### Live display options

The window binds fullscreen and stereo controls once. Drawing still
reads the current mode every frame and only reads separation for active
stereo passes. Rust also copies the driver strings directly into the
diagnostic buffer while the window context is current.

Five surface and rendering tests passed, including live mode changes
and recovery. A red/cyan Linux song run matched 96,000 reference bytes,
reported the GL vendor, version and renderer and exited normally.

### Glyph and dance batches

Rust submits the texture and sprite draws after a shared vertex upload.
Skipped textures still consume four vertices and the shader is restored
on exit. The glyph images stay in a Rust vector without a C++ record for
each element. Native GL calls bind the image or submit the dance uniform
and draw the appropriate strips.

Eleven draw, glyph and dance tests passed. The five-syllable Linux sample
matched all 96,000 reference bytes. In a local StepMania fixture, keyboard
Up joined and Right started the chart. The captured frame showed moving
arrows and the blue hold tail. Neither run logged an OpenGL error.

### Vertex submission

Rust checks draw counts, selects whole or partial triangle strips and
submits the two stereo quads through the same path as other textures.
Single shapes use a combined upload and draw call. Multi-strip meshes
share vertex upload and diagnostic handling with glyphs and dance notes.
The separate C++ vertex helper has been removed.

Ten geometry and display checks passed. In a Linux software GL comparison
the ordinary and red/cyan samples each matched all 96,000 reference bytes.
With profiling enabled over four seconds of the same vocal chart the
previous build recorded 1,112 draws at 3.34 ms median and 3.85 ms p90.
The combined call recorded 1,103 at 3.38 ms and 4.00 ms. Hardware frame
parity is still open.

### Profiler buffers

The frame profiler reuses checkpoint slots and labels after a report.
Only the active prefix participates in the next report, so an interrupted
frame cannot leave old timings in a later one. Frame and loader reports
transfer their string buffers to the log writer.

The two profiler tests and five frame tests passed. A repeatable release
microbenchmark of six checkpoints and a report took 637–662 ns before
and 510–519 ns after over two runs of eleven samples each.

### Synchronous texture uploads

The Rust display code borrows the image target for each movie frame,
camera frame and glyph. It no longer creates a shared pointer to the
base class per upload. Asynchronous artwork still uses weak references,
and its temporary owner lives until the driver's upload completes.

The movie reuse test and five queue cases passed. In Linux playback a
generated H.264 AVI displayed the expected bars and the lyric strip
matched all 96,000 reference bytes. The game exited without errors.

### Device names

The SDL and PortMidi adapters lend each available name to Rust for one
copy. Joystick and MIDI labels share the same presence flag and raw
bytes. A missing descriptor still produces the original fallback text.

Seven controller hardware tests passed. A Linux virtual SDL joystick
also preserved the six original name bytes, including an invalid UTF-8
byte, after the device was detached. An absent instance had no name.

### Controller access during dispatch

The desktop now lends the existing performance object to the event
router. Only Rust accesses the controller state. A screen callback still
ends the batch before it can join or release an instrument. Native test
hosts use an idle performance without opening any devices.

Four routing cases and four native launch cases passed. In a Linux run,
typing a song filter and rescanning with Ctrl+R retained the second
selection through playback. Both covers and the normalized song list
matched the reference. Intel and arm64 macOS Rust cores built and matched
their combined archive slices. The macOS application has not been run.

### Singing controls

The singing stage keeps live bindings for video delay, autoplay, karaoke,
lyric style, pitch and difficulty until the next song or reset. Each pass
samples the values at its original point in the frame and releases all
guards before entering another pass.

Twelve stage and frame tests passed, including a change to karaoke and
autoplay between the singers and timer. During Linux playback Ctrl+K
still produced a byte-identical 96,000-byte lyric sample.

### Instrument settings

The registry reuses the four keyboard bindings at chord boundaries and
the six penalty and volume bindings when updating a band player. Only
complete schema groups are cached. Installing a schema again or replacing
a fixture entry releases the old group.

Three focused tests passed for live keyboard and penalty edits, difficulty
order, schema replacement and missing or late settings.

### Native string transfer

Paths, localized menu labels and numeric grouping patterns now cross into
Rust as one byte slice per string. The focused Rust test covers embedded
zeros and non-UTF-8 data. Four desktop tests passed for score dates,
backend labels, screenshots and catalog locale changes. The Windows
logging adapter passed the MinGW syntax check.

### Display texture ownership

Rust owns the storage, blend mode, placement and mip chain of glyphs,
covers, backgrounds, video and camera frames. Each texture owns one GL
handle. Labels share repeated glyphs with Rc and the decoder queue holds
only weak references on the display thread. Video and camera images live
directly in their streams. The old shared C++ upload target serves the
native queue fixtures only. The driver still binds and deletes GL names
and applies the transfer plan synchronously.

Sixteen Rust checks passed for texture state, transfers and glyph reuse.
Five native queue tests passed for cancellation, lifetime, failed uploads,
raster delivery and display-thread affinity. A generated H.264 AVI
played behind the vocal track on Linux. All 96,000 RGB bytes in the lyric
strip matched the previous reference and the game exited normally.

### Browser score redraws

The score history retains the first eight track groups for each displayed
song and difficulty. A newly admitted score discards that grouping.
The browser still reads player names, local dates and number formatting
when drawing, appends into the existing label and skips the hidden panel
in jukebox mode.

Four Rust score tests, two browser tests and the native browser panel
test passed, including ties, track headings and timestamp columns.

### Window blending and texture wrap modes

Rust tracks blend factors beside each window's shader handles. A shader
rebuild resets both. Preparing a viewport restores alpha blending after
text or additive stereo drawing. Each Rust texture and stereo color
attachment also tracks its own wrap mode. The GL driver applies changes
and keeps the original error checkpoints after binding and wrapping.

Nine targeted shader, texture and rendering cases passed. Linux gameplay
with the generated AVI and a separate red/cyan stereo run each matched
all 96,000 RGB bytes in the corresponding reference strip.

### Rust-only texture geometry

Layout, anchors, sizing, UV coordinates, meters, quads, storage and
decoder jobs are Rust types. The renderer no longer publishes the
layout or matrix helpers through CXX. Only native fixtures receive the
four upload fields needed by the mock texture and camera controls.

Six focused Rust geometry and storage checks passed, including the GLM
strip comparison. Both Linux targets built and seven native camera and
queue cases passed. The replay instrumentation patch still applies.

### Live media and preview settings

The song browser keeps handles to video delay, score date format and
difficulty until closing. Each movie keeps the stereo flag through
resizes and paused draws. Background transforms read the live stereo
pair from the installed registry, which clears the pair on replacement.

Two targeted Rust tests covered preview boundaries and changes to
stereo, separation and the schema. The generated AVI gameplay strip
matched all 96,000 reference bytes on Linux.

### Shared charts during stage mixing

The stage builds vocal and band commands from an immutable chart.
Only a missing map entry requests a mutable song from the native host.
An empty entry remains distinct from an absent entry. The first band
mix uses the old stem count before adding the instrumental placeholder,
preserving the next frame's order and the original single-track gain.

Three unit checks and three integration checks passed for missing stems,
pause and help ordering, stream reuse, and actual output samples. The
Linux desktop loaded a generated dance chart, received the Up and Right
pad events and exited normally. The replay patch still applies.

### SDL frame presentation

With BUILD_TESTS=OFF the frame loop borrows the SDL system for each
buffer swap and applies window changes directly after event processing.
Scripted launch fixtures have no SDL window. CMake and Cargo select
their callback interface together.

Nine focused Rust event and frame checks and four launch cases passed.
A separate Linux release started at 640×360, resized to 800×450, toggled
to 1280×1024 fullscreen with F11 and restored the 800×450 window before
exiting normally. The live check reads console output because the file
log can still be buffered during the resize.

### Screenshot capture

The release frame loop takes screenshots through the Rust SDL system.
Only the aligned RGB read goes to OpenGL. The driver validates the
writable slice before reading. Dimensions, crop rectangles and PNG
output remain in Rust. The launch fixture keeps a failing capture path
and rejects any attempt to touch a real framebuffer.

The Rust PNG padding and numbering test and two native cases passed.
Print Screen and Ctrl+F12 both saved 803×451 PNGs after a fullscreen
round trip under Xvfb. Use X11 keycode 96 for F12 here. The symbolic
xdotool name also sent Alt, as confirmed by the joystick tester.

### SDL input ownership

The release frame loop and joystick tester now borrow the SDL system
and read its event pump directly. The controller borrow ends before
dispatching a screen callback. Recorded queues and fake window swaps
remain available to scripted hosts. The core-only CXX build also uses
the scripted interface, since it has no SDL system.

Five SDL input and diagnostic tests, four core-only event tests and
the native launch override case passed. The Linux release reported
F12, Ctrl+F12 and Print Screen with the expected modifiers, resized,
toggled fullscreen twice and exited normally.

### Frame and panel rendering

The Rust frame loop and panel progress display now call the renderer
directly. A draw borrows the desktop, painter and a target from the
caller. Each host keeps a separate target so a nested loading pass
can draw and swap while the outer screen callback runs. The window
and banner borrows still end before screen callbacks. Rendering errors
reach the frame loop without an intermediate C++ exception conversion.

Seven render and frame tests passed with and without SDL. Four native
launch tests covered loading and drawing failures, screenshot recovery
and normal launch. A Linux release entered vocal gameplay with a generated
AVI. The 96,000 RGB bytes in the lyric strip matched the reference.

### View and glyph diagnostics

The GL driver returns the errors observed at the original call sites
for a view, glyph or texture wrap. Rust handles the nested labels and
checkpoints. Successful views skip diagnostic stack work. A repeated
wrap records the bind, and a wrap change retains both errors if binding
failed. Driver reads still occur in the same order.

Eleven focused tests passed, including new cases for all five view
errors and the checkpoint retained across repeated glyphs. The Linux
release reached vocal gameplay and matched the red/cyan reference
strip byte for byte.

### Direct GL operations

Removed the C++ diagnostic scopes. Vertex submission, shader binding,
texture upload and mip extension return the errors sampled by the
driver. Rust assigns their original operation and checkpoint names.
Initial vertex and uniform buffer allocation uses the existing Rust
shader scope. Restoring a saved program still skips error reads.

Thirteen Rust checks and the four native shader cases passed. A Linux
gameplay run with the generated AVI reproduced the saved RGB lyric
strip and exited normally.

### Window setup and shader reloads

Game startup, the joystick tester and the preferences menu now borrow
a common Rust window setup. The GL surface has no owner reference.
It receives the current matrices for the initial upload, so a shader
reset cannot borrow the window again through the driver.

The failed stereo reset and diagnostic sequence tests passed, as did
the native launch override and shader reset cases. In a Linux release,
the joystick tester reported the expected keys and modifiers. Navigating
to Configure → Graphic → Stereoscopic 3D and switching it on and off
triggered two shader rebuilds and a normal exit without GL errors.

### Per-window rendering state

The Rust SDL system owns the transform stack, blend state, shader
handles and uniform offsets. The driver receives only the data and
offset for each upload. Sprite, lyric and color draws read the same
state. Loading screens borrow that state only for the duration of a
draw. No shader or transform lookup calls back through a C++ window.

Fifteen focused Rust checks passed. The Linux release switched stereo
on and off in the menu and reproduced both the generated AVI and
red/cyan reference lyric strips exactly.

### Draw state borrows

All rendering code now borrows DrawState directly. Only the native
hosts, surfaces and drivers still require C++ pinning. Fifteen targeted
render, transform and shader checks passed. The Linux release loaded
the generated StepMania chart, accepted Up followed by Right after
audio preload and rendered the dance lane without GL errors.

An earlier run sent Up during preload and the lane disappeared. At
d7ed6e21, Audio::getPosition returns NaN while preloading, and
InstrumentGraph::dead treats a NaN join time as inactive. Rust keeps
both rules. For a live lane check, wait for the gameplay music's
preload completion before pressing Up. The existing participation
test covers a NaN join timestamp.

### Rust shader plan and transform types

The desktop now iterates over borrowed shader filenames, program names
and definitions. The stage kind, shader binding, transform stacks and
diagnostic actions are ordinary Rust types. Only native fixtures call
the shader builder through CXX. The GL driver remains available to both
builds. Compilation order and resource destruction order are unchanged.

Eighteen targeted unit checks, three source expansion tests and four
native shader cases passed. A Linux release rebuilt shaders on both
stereo transitions and exited normally.

### Audio output rate and seek timestamps

The Rust stream supplies the rate used for interleaved output positions.
The decoder still advances source time using the input sample count and
time base. DecodedFrame no longer sends the output rate back on each
audio and video frame. FFmpeg prepares the output descriptor with the
resampler and reuses it across input changes. Duration probes skip both.

A new 44.1 to 32 kHz seek check puts the first stereo sample at index
640 after 10 ms. Six Rust checks and seven focused native cases passed.
Using the same channel-change.aac file and the previous and current
Linux release test objects, 50,000 downmixed floats per rate at 32,
44.1 and 48 kHz matched byte for byte, including the zero tails.

### JPEG artwork reader

The Rust texture worker opens a reader that borrows the compressed
slice, selects the raster layout from the header and supplies the
destination to libjpeg. Both libjpeg calls establish their own native
error target so a malformed image cannot jump across Rust frames.
The native reader checks the actual output geometry against the slice
before passing any row pointers to libjpeg.

Three Rust checks and two Linux queued artwork tests passed. The latter
now exercise a truncated JPEG header followed by a valid grayscale
image, along with padded RGB rows and failed job recovery.

### Single-open raster covers

Queued PNG, WebP and JPEG artwork now reuse the buffered file from
signature detection. The worker backs up twelve bytes inside the buffer
and passes it to the decoder. SVG still uses its source path for linked
resources. Missing files and unsupported headers retain separate errors.

Five artwork unit tests, four image integration cases and the two native
queued artwork cases passed. The new signature test exercises a buffer
both larger and smaller than the header and compares every encoded byte.

### Drawing state during panel and banner passes

Panel and overlay adapters lend the SDL system directly. Rust narrows
that borrow to the drawing state before rendering the panel or banner.
The desktop no longer exposes DrawState through CXX or calls back to
retrieve it. The core-only panel bridge still accepts a drawing state.

The two render tests covered stereo pass order and recovery from a
failed draw. The core-only check passed. A Linux release entered Songs
and vocal gameplay, matched the 96,000-byte lyric strip and quit normally.

### Desktop configuration reads

The retail launcher, chart locale, audio probe, input batch and banner
feedback now use the Rust registry installed during startup. The
scripted host keeps replaceable registries for isolated settings and
input fixtures. The two desktop audio probe callers share one adapter.

Six Rust launch and input tests and six Linux launch and song catalog
cases passed. The release executable handled an early version exit and
loaded an isolated configuration for audio help. The joystick diagnostic
matched all seven keyboard lines with Ctrl, Alt and Shift modifiers.
The replay patch still applies.

### Borrowed media paths

The Rust reader and duration probe prepare one NUL-terminated native
filename. The codec lifetime is tied to that buffer. FFmpeg checks the
terminator before opening a file and excludes it from diagnostics. This
removes the filesystem path round trip and second owned string. Embedded
NULs are rejected before opening a truncated path.

Five Rust cases covered empty names, Unicode, Unix byte paths, diagnostics
and duration reuse. Five Linux decoder cases checked failed opens, worker
shutdown, real stems, preview open counts and every delayed AVI picture
before and after rewind.

### Windows and macOS builds at c1eca989a

The Windows 11 x64 portable directory and ZIP in the project root match
all 722 staged runtime files. The staged executable reached the vocal
stage under Wine 10 in Windows 11 mode, displayed the generated H.264
AVI color bars and quit normally. Both Rust 1.88 macOS release archives
built, and splitting the universal archive reproduced each input exactly.
Physical Windows and macOS device coverage is still outstanding.

### Session construction from the launcher

Desktop startup now builds SDL and the entire Rust game session before
transferring both boxes to the desktop host. Window construction no
longer calls back into Rust to open the library, configure inputs or
create the screens. Embedded launch fixtures supply a scripted host
without initializing real devices. The game still drops before SDL.

Two startup unit tests and four native launch cases passed, including
an interrupted loading screen. A Linux session reached vocal gameplay,
displayed the generated AVI, matched the 96,000-byte lyric reference
and exited normally. The autoplay patch applies.

### SDL startup and joystick diagnostics

Rust initializes the SDL system for both gameplay and the joystick
diagnostic. The stateless surface stays with the system through shader
reloads. Only scripted tests still need a native TestWindow. The live
diagnostic drops controller ports before releasing SDL.

The Linux retail joystick run matched the seven reference keyboard
events and quit normally. Turning stereoscopic mode on and back off
triggered the two expected shader rebuilds. Four launch cases passed,
including the scripted joystick and audio help precedence checks.

### Desktop session lifetime

Rust now gives the frame host one desktop session. The embedded game
drops first, with its library last. The SDL system releases the GL
context afterward. Removing the native Window owner also lets the frame
and panel targets share the painter used to create the banner artwork.
The replay generator still needs the selected song accessor.

Four native launch tests passed. A Linux gameplay run rendered the AVI
color bars, reproduced the 96,000 reference lyric bytes and exited
normally. The replay generator patch still applies.

### Stereo compositing on the Rust side

Rust now orders the direct view, blend enable, mono uniform upload and
per-eye additive blend. The native surface performs the GL operations.
The renderer reuses the same system borrow through each setup pass.
The earlier view errors are still reported after restoring mono settings.

The two render tests passed. A Linux release reached vocal gameplay and
quit normally in both normal and red/cyan modes. The two 96,000-byte
lyric strips each matched their respective saved references.

### Shared SDL access during drawing

A draw receives its SDL system once. Rust borrows the transform stack,
program binding and framebuffer for individual operations. It releases
the framebuffer before dispatching a screen, allowing a nested loading
draw to restore the previous projection. Exclusive SDL access remains
available between draws for resize, shader refresh and event processing.

Three renderer tests include a nested loading pass, projection recovery
and the stereo draw order. The core-only check passed. A Linux release
matched the 96,000-byte lyric references in both normal and red/cyan
modes. A separate dance run handled Up and Right, showed the scrolling
arrows and quit normally.

### Rust banner and overlay access

The frame and panel adapters lend a shared drawing context. Rust owns
the short borrows of dialog, text and label state. Each draw releases
these before returning. The separate native RenderTarget, its overlay
callback and the mutable banner references are gone. Only the launch
fixture borrows the raw message bytes under exclusive access.

Seven Rust banner and drawing cases and four native launch cases passed.
Linux reached vocal gameplay with visible AVI color bars, matched the
96,000-byte lyric strip and exited normally.

### Borrow screen resources at dispatch

A screen action receives its stage state once. The Rust host now lends
the player, audio, score history, labels, queue and desktop directly to
the active view. The native adapter lends the separate browser view and
graphics fields only when needed. The picker builds its catalog view
with the same borrowed score history used by the stage.

Seven Rust transition, playlist, stage and settings checks and five
native launch and catalog cases passed. A Linux run through Songs to
Sing matched the 96,000-byte lyric strip over a generated AVI. Both
stereo transitions rebuilt shaders and the game quit normally.

Screen controls and stage callbacks use ordinary Rust references. Only
the adapter itself needs pinning at the native boundary. Twelve focused
transition, stage, device and settings tests passed. The Linux game
accepted Up and Right on a keyboard dance pad, drew a generated dance
chart and exited normally. The replay generator patch still applies.

The same Rust panel host now spans setup, updates and rendering. Menus
and stage passes borrow drawing state directly from SDL, including the
background chooser and loading banners. Shader replacement is exclusive
to the display thread and invalidates the binding before deleting programs.
The native frame-resource, system and loading-draw callbacks are gone.

Twelve focused panel and stage tests passed and the core-only build
checked. Linux vocal play over a generated AVI matched all 96,000 bytes
of the reference lyric strip. Both live stereo settings changes reset
shaders and both runs exited normally.

The picker and folder rescan borrow the browser and loader directly
under the existing frame lock. This removes two virtual calls and the
temporary browser view. Four Rust browser checks and five launch and
catalog cases passed. A Linux run through song selection into vocal
play matched the reference lyric strip and shut down normally.

Screen dispatch now borrows its resources from the current frame.
The Rust panel host implements the render target itself, so drawing,
nested progress, preparation, events and transitions share one path.
The desktop no longer retains a native adapter that points back into
the game. The scripted fixture supplies names and a draw recorder
without allocating live screens. Native tests link the same locale and
clock callbacks as the game.

Fourteen Rust frame, render, input and transition checks and five
native launch and catalog cases passed. The Linux game rendered a
dance chart, received both keyboard arrows and shut down normally.

Decoder errors, skipped audio and gap reports now hand their owned
message bytes straight to the Rust log writer. The FFmpeg adapter
no longer calls back into Rust logging. Only the scripted codec needs
an observer to assert the exact diagnostics in tests. Seven Rust reader
tests and six targeted decoder failure and recovery cases passed.

A failed initial movie upload or refresh now leaves the last successful
image metadata and fade time intact. The next frame allocates storage
again before resuming subimage updates. The frame buffer returns to
the decoder in either case. Failed mip chain extensions can retry
during a pause.

A simulated GL failure originally reported success. The regression
test now passes alongside five focused texture and playback checks.
The Linux release rendered the generated AVI in vocal play, matched
the 96,000-byte reference strip and exited normally.

Refreshed the root Windows 11 x64 portable build at d6842cdc5.
Wine 10 reached vocal play with a generated H.264 AVI, displayed
the color bars and quit normally. All 722 ZIP and portable files
matched staging. Both Apple Rust release cores matched the slices
of the universal archive. Device tests on native hardware are pending.

Rust settings now open the same locale generator at startup, on a
language change and on save. The desktop launcher and panel adapter
no longer construct separate catalog wrappers. Unix preserves raw root
bytes and Windows retains the CRT conversion used by Boost.Locale.
The scripted host still provides an independent test catalog.

Six Rust settings and launch checks and four native launch cases
passed. A live Linux launch selected Dutch, found both search paths
under a root containing spaces, accented text and Japanese characters,
saved configuration and exited normally.

The Rust capture worker remembers whether the optional video writer
opened successfully. The original game kept that writer for the full
session. OpenCV no longer queries recording state on each frame. A
failed writer still leaves live capture enabled.

The new recording case detected a skipped frame before the change.
All three scripted capture cases and two Rust camera checks passed.
The Windows OpenCV adapter compiled with and without recording.
No physical camera was available.

The Rust stereo target owns its framebuffer, color and depth names.
It chooses each attachment, handles resize and releases all three
before the GL context closes. The C++ framebuffer class and its heap
allocation are gone. The driver still issues batched OpenGL calls.

All four focused render tests passed, including separate color and
depth selection, failure recovery and nested loading. The Linux game
rendered red/cyan vocal gameplay with no GL errors. All 96,000 bytes
of the reference lyric strip matched.

Ordinary images, covers, glyphs and video now own GL names in Rust.
The last Rust reference deletes the name. The driver is stateless and
shared, removing a native object allocation and deletion per texture.

Ten focused Rust texture and glyph cases passed. The Linux game
displayed a generated AVI and matched the reference lyric strip.
In two paired llvmpipe runs with the order reversed, median draw times
were 3.88 and 4.78 ms before, 4.77 and 3.94 ms after. The first run
was slower in both pairs. This shows no consistent timing advantage
and does not establish hardware parity. Both pairs matched all 96,000
lyric bytes and logged no GL errors.

Stereo color and depth attachments now use the same Rust texture
owner as uploaded images. Rust releases the framebuffer first, then
depth and color in the original order. Seven focused tests passed.
A Linux red/cyan vocal scene matched all 96,000 reference bytes.

The Rust launcher now pairs successful PortAudio initialization with
termination after the last stream and logger are gone. The host exposes
the three library calls. Five launch tests passed, including a failure
while resolving folders before logging starts. Linux --version and
--audiohelp also passed with an isolated home and virtual audio output.

Rust now chooses the Windows roaming folder call and performs the macOS
bundle checks and setup at the correct points around log startup.
Linux has no platform resource to construct or destroy. Scripted hosts
retain their ordering checks. Three platform tests and five launch
tests passed. A Linux retail build opened the isolated configuration
and enumerated audio. The Apple arm64 and x86_64 Rust cores built and
matched their slices in the combined archive. This excludes the native
CoreFoundation adapter and running on macOS.

Each Rust text label retains the compiled font and ink, including a
NUL-terminated family for Pango. New lyric layouts borrow those bytes
without constructing a C++ string. Tab measurement still applies the
quality multiplier twice. Invalid styles still surface on first upload.
Ten glyph and layout cases and seven theme cases passed. The Linux
vocal capture matched all 96,000 reference bytes over the generated AVI.

The live Rust session owns frame state, input, notifications, screens,
performance and SDL. The launcher selects its frame driver once before
the loop. Only the scripted driver uses the native window and runtime
callbacks. Screen operations retain the existing lock around the shared
library. The live host holds the queue and library through close_screen.
Its destruction releases the queued charts and joins artwork before
the GL context goes away. The replay patch now borrows the live runtime
and performance from Rust for its first-frame song selection.

Nine focused frame and input cases and five scripted launch cases passed.
The core checked without SDL. Linux test-enabled and retail games matched
all 96,000 lyric bytes during AVI gameplay and exited normally. The
updated autoplay patch passes git apply --check.

PanelHost is a Rust struct. No SDL system or banner artwork crosses
the native boundary. The session retains the chart locale, application
version and audio discovery service. GPU synchronization uses the GL
surface. Startup takes a progress handle before the browser is shared.
Nine frame and input tests and five launch tests passed. The Linux game
displayed the generated AVI with graphic/fps enabled, matched all 96,000
reference bytes and shut down normally.

Rust owns the MIDI session and closes all streams before terminating
PortMidi. Builds without MIDI skip the port filter. The native adapter
still supplies raw input names and PortMidi stream calls. Ten input
unit cases and two mapping cases passed. A Linux dance run handled
Up and Right and closed normally. No physical MIDI device was attached.

Rust now allocates, binds and releases the vertex array and both
buffers in order, and submits each interleaved field to the GL adapter.
Uniform block names use static C strings and dynamic lookups reuse the
Rust cache key allocation. Five shader driver tests passed, including
the four vertex offsets, reset reuse and cleanup after failed compile.
Toggling stereo on and off in the Linux game rebuilt shaders twice
without errors and exited normally.

The SDL system now keeps its program set inline and borrows a static
GL driver. Only recording tests need an owned driver. Rust initializes
matrices and lyric colors through the same painter used during gameplay.
The surface still selects texture unit zero before checking the entry
error. The five driver cases passed and a live stereo toggle rebuilt
the shaders twice and closed normally.

Fontconfig and librsvg borrow NUL-terminated filenames prepared in Rust
using native Unix bytes or Windows narrow conversion. Rust also reports
failed SVG opens. Three path and cache tests and two image and queue
checks passed. The Linux game loaded 39 SVGs, registered ten font files,
matched the lyric capture and exited without texture errors.

Rust now prepares the requested locale, selects the sorting and search
orders, installs messages and publishes collators in sequence. ICU
canonicalizes the locale once. Falling back to English messages does
not replace the requested sorting locale. Five launch and date tests
covered a missing catalog, failed sort setup and failed fallback.
Linux opened the Dutch UI from a path containing Zoë 日本 and exited
normally.

The Rust launcher owns the log guard. Rust serializes capture, restores
stderr, drains the reader and finishes the log on drop or a library exit.
Only the CRT descriptor, C++ stream buffer and exit hook stay native.
Five launch checks, four pipe tests and the binary log shutdown test
passed. A Linux probe matched the previous log and console output on
ordinary return and on std::exit from a library, including the latter's
failure status. The production version and audio help paths also passed.

Rust serializes fatal startup and native diagnostics, guards against a
recursive report and aborts with the original frames intact. The C++
adapter only inspects the active exception. Three Linux launch tests
passed, including a round trip through nested C++ handlers, a missing
exception, non-UTF-8 bytes and an empty standard exception.

Live session and joystick setup now use the same static display bindings
without borrowing the launcher. Five native launch and two CLI unit
tests passed. The playback instrumentation patch still applies.

The production launcher no longer constructs a C++ application or a
heap-allocated PortAudio driver. Rust selects a live or scripted host
at compile time. The Windows build owns the CRT console through final
teardown. On Unix, Rust writes and flushes CLI output directly.
The MinGW standalone tests need the exception callback isolated from
the desktop entry and an unavailable font database in core-only builds.
All eleven native launch cases passed. Under Wine, three Windows CLI
checks passed including Unicode and empty arguments. On Linux, version
and audio help worked, the device tester matched all seven keyboard
messages and the game played the generated AVI with a matching
96,000-byte lyric capture before a normal exit.

Decoded frames now report available stereo space and missing planes
alongside the timestamp. Rust reports invalid input after consuming
that timestamp and asks the resampler for capacity again only after
a successful reconfiguration. Seven decoder cases passed, including
a retry that needs a larger destination and the reordered AVI rewind.
The changing-channel AAC fixture matched all 150,000 captured samples
byte for byte at 32, 44.1 and 48 kHz combined.

Windows 11 x64 checkpoint at 37fc483ce. The game launched under Wine
with an existing infolog.txt, preserved it byte for byte in infolog.1.txt,
showed the generated H.264 AVI on the vocal stage and exited normally.
The portable directory and ZIP matched all 722 files in staging. Both
macOS core architectures also matched the universal archive slices.
These checks do not cover physical Windows or macOS hardware.

Shared songs and chart edits
----------------------------

The browser, catalog, preview, queue, stage and score entry now retain
the same Rust song handle. Reloads publish separate instances even for
identical metadata. A song guards its chart with an RwLock. Preview and
stage edits no longer dereference a shared C++ pointer for mutation.
Native list readers obtain owned metadata and replay selection runs in Rust.

The focused checks covered 29 Rust unit tests, nine catalog and queue
integration tests and 22 native catalog and score tests. A Linux vocal run
over the generated AVI matched all 96,000 lyric color samples and exited
normally. The production Linux game, MinGW list and path adapters and
the Rust portion of the autoplay fixture compiled. On this Linux host
the 12,000-row publication median went from 1.30 to 1.09 ms. Reading
the snapshot still took 7 ns. Detaching a 4096-entry queue for editing
went from 25.5 to 21.9 microseconds. These are local operation timings.

Desktop library ownership
--------------------------

The Rust session now owns the library, scorebook, artwork worker and
playlist through the last screen exit. Removed the C++ Game, Songs and
DesktopHost owners and the per-action native panel borrow. Each action
borrows the catalog within a closure. The queue retains its independent
snapshot lock, and the optional list reader holds only shared Rust data.
Release the frame lock before joining that reader. The title animation
still reads SDL_GetTicks. The frontend and transport are unchanged.

All 12 selected launch and library cleanup tests passed along with 16
Rust unit tests and six queue cases. A Linux vocal run matched the
96,000 reference lyric values. A dance run accepted the keyboard pad
events, drew the chart and exited normally. The Rust autoplay patch
compiled with the desktop features and the Windows x64 game linked.
These checks used local playback only.

Video converter lifetime
------------------------

The Rust video worker now owns the FFmpeg conversion context and reuses
it for frames with the same source dimensions and pixel format, including
after a seek. A change to any of those fields releases the previous
context before creating the next one. This avoids repeated calls to
sws_isSupportedInput and sws_getCachedContext during steady playback.
The adapter checks that the frame, converter and output buffer agree.

Four decoder tests covered converter reuse, format changes, frames with
different widths sharing a padded stride, failed and partial conversions,
rewind, rejection and cancellation. The 25-frame reordered AVI played
twice. All 460,800 RGB bytes were identical to the earlier native scaler
run. The Linux vocal stage also matched all 96,000 reference lyric bytes.

Reader-owned resampling
-----------------------

The Rust worker keeps the resampler and aligned PCM buffer together.
It opens the converter before publishing the audio queue and drops it
before destroying the decoder, even on cancellation. Audio receives
require an exclusive converter borrow and video receives need none.
The duration-only path opens the codec on the calling thread without
creating a converter, ring buffer or worker. Keep the FFmpeg adapter's
openAudio signature for the platform-specific error messages.

Thirteen selected decoder tests passed. They include a missing converter,
worker teardown order, a duration-only lookup, preview restart, input
changes and reordered video. The stereo/mono/stereo AAC fixture matched
all 600,000 reference PCM bytes across 32, 44.1 and 48 kHz.

Windows 11 x64 checkpoint at 13dcf50e2. The portable folder and ZIP
matched all 722 files in staging. Wine 10 in Windows 11 mode reached
the vocal stage, showed the generated H.264 AVI, rotated the existing
log byte for byte and exited normally. Both macOS Rust core builds
matched their slices in the combined archive. Physical hardware and
full macOS application verification are still pending.

Desktop labels and asset lookup
-------------------------------

Removed the last native list adapter and its two CXX bridges. The Rust
desktop resolves theme filenames and localizes the 41 interface messages
through the game settings and ICU. The frontend and transport stay in
place. The launcher reports the Cargo feature directly. Keep the matching
gettext extraction entries in game/translation_keys.h when editing labels.

The message keys and order matched the previous C++ source. Four Rust
asset and label tests and three native Unicode and startup tests passed.
Both Linux feature configurations linked. The release executable reported
the expected version. No network requests were made.

Text resources
--------------

The per-thread Rust cache owns the ICU converters and lends them to
mapping and comparison calls. Local Rc handles keep both sides of a
comparison valid when a second charset enters the cache. Font startup
owns a unique Fontconfig handle, mutably borrows it to add and build
fonts, then leaves the current configuration with Fontconfig. The font
map query returns both the map name and FreeType support.

All six SongText cases passed, including an added legacy-title comparison
and concurrent and failed opens. Linux startup loaded the same twelve
fonts in order and selected the same Pango map. The vocal-stage lyric
capture matched all 96,000 reference values.

Score date columns
------------------

Rust computes numeric UTC fields from Unix seconds in the common range
of the desktop clocks. Local time and localized formats still use the
platform locale and time zone. Keep the system conversion for negative
and out-of-range values. A score panel now classifies the pattern once
and reuses its numeric date buffer across the displayed scores.

Three Rust tests and four native date and score panel cases passed.
Native comparisons cover local formats, epoch zero, February 2000, the
2038 boundary, February 2100 and the last whole second representable
by a signed 64-bit nanosecond clock.

Decoder track selection
-----------------------

Rust keeps the selected stream index and the FFmpeg status codes returned
by the initial probe. The demuxer now supplies the packet's actual stream
index or a negative read result. The reader filters other streams before
applying the transport seek rule, even when they contain keyframes. The
FFmpeg adapter still checks the stream index at the send boundary.

Two focused Rust tests and twelve DecoderReader cases passed. The scripted
decoder selects stream 3 to expose accidental assumptions about stream 0.
The stereo/mono transition fixture matched 600,000 PCM bytes at 32, 44.1
and 48 kHz. Both passes of the generated reordered AVI matched 460,800 RGB
bytes including delayed pictures after the rewind.

Menu and playlist boundaries
----------------------------

The live frame and the scripted driver lend the Rust event router only
the controller state, event source, settings and desktop. The scripted
driver owns its controller state for the frame loop. Native score tests
access the selection through the fixtures bridge. Menu and playlist
code no longer need bridges of their own. SDL_GetTicks still drives
the intro via the SDL window adapter, without adding a timer thread.

Five focused Rust cases and six native launch and score cases passed.
A Linux keyboard run reached the dance chart, registered Up and Right,
displayed the arrows and exited normally. The panel extraction keys
matched byte for byte and the autoplay fixture still applies.

Artwork and text adapters
-------------------------

Only the native fixtures call the synthetic image decoder. Missing and
unsupported images now reach their existing Rust diagnostics directly in
the desktop build. The native text fixtures exercise the same byte decoder
as song sorting, including text after a UTF-8 signature. The old mutable
C++ string conversion interface has been removed. The unused paragraph
direction helper is still exercised by the compatibility tests.

The production Linux build linked. Six SongText, three SongCatalog and
three TextureJobQueueTest cases passed, including interleaved charset
opens, article edits, embedded NULs and worker recovery after a failure.

Single-byte song text
---------------------

Rust now also handles Windows-1250, 1251 and 1254, their CP aliases,
and ISO-8859-2, 5, 9 and 15. ASCII-only input still borrows its buffer.
The high-byte tables follow the desktop ICU mappings. Other encoding
names retain the ICU converter.

Four focused Rust and four native cases passed. The native comparison
covers every byte for all nine pages and four CP aliases. For a generated
300-line chart, median conversion across nine alternating batches of
400 was 5.85–5.91 microseconds with Rust and 7.99–9.51 with ICU on Linux.

Fixed-width song articles
--------------------------

The Rust byte matcher accepts dots and positive sets of ASCII letters
and digits in configured articles. It applies the current locale's case
and whitespace tables and preserves alternative order. Ranges, escapes,
captures, repeated endpoints and other unsupported syntax keep the
entire expression in the native matcher.

Four Rust checks and four native cases passed. The added comparison
covers 514 artist and title keys against std::regex_replace, including
every ASCII value at a wildcard, set, separator and suffix position.

Audio summation on libc++
-------------------------

On 64-bit little-endian libc++ hosts Rust determines mixer columns for
stems, microphone names and effects. The first use checks the linked
library's result for MAIN and background to distinguish the two short-name
ABIs. Keep the platform operation for unknown variants.

All six focused mixer ordering cases passed with libstdc++ and libc++ on
Linux. They include bitwise effect output, reloads and 513 UTF-8 names
with embedded zeros. Separate libc++ 21 and 22 comparisons agreed for
all name lengths from 0 to 2,048 in each ABI variant. This checks the
ordering algorithm independently of macOS device playback.

Log record ownership
--------------------

The Rust logger now has one ordered list of subsystem names shared by
trace initialization and record formatting. The retired C++ logger,
its CXX record entry point and the song string formatter have no
remaining callers and have been removed. The native test runner still
starts the Rust logger with its original error threshold.

All 24 labels matched in order. The focused log drain test covered
binary messages, 3,600 concurrent records and profiler switches. The
desktop and test runner linked and the three selected launch, diagnostic
and song reload cases passed.

Controller message delivery
---------------------------

Format device, button and value directly into the string handed to the
logging queue. The controller path can transfer an owned string or raw
device bytes without a second copy.

Three focused input cases passed. A Linux dance run with keyboard
input reproduced all eleven mode and controller messages in order
after excluding wall-clock timestamps. In two alternating release runs
with the log worker inactive, median time for a mapped guitar key and
its delivery fell from 247–256 to 113–117 ns (15 batches of 20,000
alternating presses and releases). This measures dispatch alone.

Native build dependencies
-------------------------

The desktop and native test host no longer request nlohmann/json,
ICU I/O or a separate zlib link. Linked media libraries still carry
their own compression dependencies. The Mac bundler accepts the legacy
JSON option for existing invocations. The game and replay readers use
serde_json. Both Linux executables linked with the reduced package list
and the version and chart decoding checks passed.

The b0c86a877 Windows 11 x64 checkpoint includes these dependency
changes. All 722 portable and ZIP files matched staging. Wine 10
displayed a generated H.264 AVI with reordered frames during singing,
preserved the previous log on rotation and exited normally. Both
macOS Rust core slices matched the combined archive. Full Mac linking
and native hardware checks remain open.

Microphone callback
-------------------

The input channel and ring now split at the same frame so each span
copies only whole frames. In alternating Linux release runs, capture
into both rings for one microphone took 232–235 ns per 512 frames,
previously 440–442 ns (median of 15 batches of 3,000 calls for 1, 2,
4 and 8 channels). This measures the callback copy only. All five
capture tests and the bitwise wrap and overflow check passed.

Texture wrap recovery
---------------------

The C++ renderer set both wrap axes on each draw. Rust skips unchanged
settings after success and now retries both axes after either a binding
or parameter error. The new test reproduced the missed retry before the
fix. Both error paths, rebinds and repeated glyph checkpoints passed.

Audio converter startup
-----------------------

The Rust worker acquires the converter before setting options and
initializing it. The adapter no longer holds a second temporary owner
during setup. The previous openAudio diagnostic is retained by the
reader. Failures at either step drop the converter before the codec
on the worker, with no packets submitted. All 13 selected audio
decoder tests passed. The changing channel fixture again matched all
600,000 PCM bytes at 32, 44.1 and 48 kHz.

Stream opening errors
---------------------

Probe results carry either a stream index or the FFmpeg failure code.
Rust handles failures before reading gain tags and releases the shared
codec lock before formatting activation errors. The operation name is
borrowed from a static compiler string. The ten selected reader tests
passed, including a real missing track, rejected probe and activation,
preview playback, channel changes and reordered AVI rewind.

Decoder diagnostics
-------------------

FFmpeg lends the filename and copies its error text into a fixed
buffer. The reader formats open and playback failures directly in
Rust. This removes the callback into Rust through a throwing C++
adapter. Nine error scenarios checked the code, operation and path,
including missing files, seek failure and conversion failures.

Song library ownership
----------------------

The Rust library now owns the scanner and progress handle inline.
Collection creation, browser selection, live songs and snapshots no
longer need a desktop C++ interface. The native collection fixture only
checks startup and drops the Rust collection. Seven catalog cases and
three Rust tests covered validation, cancellation, snapshot lifetimes,
replacement, ranking and scan order.

High-score bindings
-------------------

Only the native fixtures build the score bridge. Retail browser
operations borrow the Rust scorebook, song index and publication
store directly. Both Linux configurations linked. All four score
history tests and three focused catalog tests passed.

Live song lookup
----------------

The catalog hashes a chart's identity while retaining a strong owner.
IDs stay sorted per chart, including duplicate links and replacements.
The ID list stores up to two entries inline using smallvec, already
present in the lockfile. A successful score lookup no longer reads the
chart behind its lock. Three Rust and five native cases passed. In
alternating Linux release runs, shuffled lookups of 12,000 live songs
took 177–180 µs, previously 1,068–1,108 µs. This excludes the sort and
the score history lookup itself.

Audio transport ownership
-------------------------

The mixer, transport, clock and preload ticket now move by value.
The transport becomes shared only on enqueue. The C++ test fixture
still passes the whole song by box, retaining its diagnostic identity.
Five clock and queue checks, eleven mixer and output cases and four
focused native preload tests passed. A Linux release benchmark of
replacing a pending single-stem mixer took 72–75 ns, previously
88–90 ns, excluding file I/O and decoding.

Controller device expressions
-----------------------------

Rust now handles quoted separators, punctuation sets, vertical tab
and word boundaries in joystick and MIDI filters. The new cases
matched GNU and libc++ native matchers on 4,608 byte patterns per
library. Unsupported classes and invalid syntax still use the host's
matcher and diagnostics.

Scanner data
------------

The cache, export rows, cover errors, media candidates, directory rows
and folder actions are ordinary Rust types in their owning modules.
Only native tests expose chart parsing and mutation methods to C++.
Ten focused Rust checks and six native source, cache and reload checks
passed.

Companion media lookup
----------------------

Classify each basename once before sorting candidates. Unrelated files
need no full path or repeated pattern checks. Five discovery cases
passed, including mixed-case extensions, extra dots, backups, explicit
missing movies and preview retirement. Linux release medians on tmpfs
for a seven-file chart were 7.0–7.3 µs, previously 7.4 µs. With 20
unrelated files the scan took 9.7–9.9 µs, previously 20.3–20.6 µs.
With 150 unrelated files it took 27.1–27.3 µs, previously 115 µs.

Article expressions
-------------------

Rust handles alternatives, quoted punctuation, whitespace classes and
negated alphanumeric sets when sorting titles and artists. A partial
or unsupported expression keeps the entire list in the native matcher
to preserve group numbering and priority. Five Rust cases and four
native locale checks passed. The fixed-pattern comparison now covers
1,030 artist and title keys, including NULs and whitespace bytes.

Chart access and mix order
--------------------------

The fallback mixer adapter sees borrowed stem names and their original
indices only. Rust decides which stems have audio on every host.
Retail rendering, catalog, playback and picker bridges no longer
import a native chart handle. Vocal and step accessors are exposed only
to native fixtures. Five stem and ordering checks, four native preview
and reload checks and the retail Linux link passed.

Each singer now retains just the syllables in their most recent current
and upcoming lines, with separate images for each style. The shared run
still decides breaks and applies zoom and highlight at draw time. A duet
regression reproduced repeated uploads when switching voices. Two distinct
two-word lines now need four uploads total over 60 more alternating frames.
Eight renderer checks and three theme checks passed. The visible second
line of a generated Linux AVI song matched the earlier renderer across
all 96,000 RGB bytes in the lyric strip.

The release playback bridge no longer exposes microphone inputs or an
output handle. The song picker uses the Rust output, settings and input
types directly. Only the device fixture borrows the microphone routes and
count. Three Rust control checks and nine native device and preview checks
passed, and the Linux release executable linked.

An idle display skips the texture queue lock. The decoder publishes
readiness under the same lock as the pixels. When images arrive the
renderer takes the ordered batch and consumes it directly, releasing the
lock before GL calls. The old path timed out with the decoder lock held.
The new path passed that test, seven other queue and worker tests and
six native upload checks. The release idle poll in the Rust queue harness
took about 11 ns compared with 15 ns previously.

Rust controller and MIDI name filters now handle bracketed whitespace,
word and digit classes, backspace, control characters and hexadecimal
escapes. Ranges involving high bytes retain the host matcher because
GNU and libc++ disagree on signed endpoints. Each library agreed with
the portable matcher in 10,240 byte comparisons. The device name and
invalid expression checks passed on both libraries.

A single stem at full fade now mixes directly into the audio callback
after countdown. Track gain and output volume retain separate float
roundings. Fades, negative positions and multiple stems keep the ordered
mix buffer. The new comparison checks 105 blocks bit for bit, including
seeks, ring wrap, preview, center suppression and EOF. Fifteen targeted
mixer, playback and output checks passed. In a release harness the
1,024-sample block fell from about 327 to 274 ns, and 4,096 samples from
about 1,120 to 900 ns.

Removed the desktop session CXX bridge and its window setup header. Rust
uses one set of static build strings and constructs the same title for
the game and joystick utility. Session startup takes the audio probe
used by the launcher. Only the three static graphics drivers come from
the SDL adapter. Eleven native launch tests passed, the scripted replay
patch compiled and the standalone library checked. The Linux joystick
window title matched --version and the song stage matched the 96,000-byte
visible lyric strip over a generated AVI. Both runs exited normally.

Desktop checkpoint d75d6f5d4 produced the Windows 11 x64 portable
folder and ZIP in the project root. Both matched the 722 staged files.
Wine 10 reached vocal gameplay with a generated H.264 AVI, rotated the
previous log intact and exited normally. Rust 1.88 built the arm64 and
x86_64 macOS cores, and both extracted slices matched the original
archives. A native Mac application run still requires the Apple SDK
and desktop libraries.

Banner layouts, dialog geometry and fade results are plain Rust values.
The display uses the Rust scene layer directly. Only scripted builds
generate the C++ driver for game.rs. Ten targeted input and rendering
checks, twelve native launch and navigation checks, and the Linux
retail link passed.

The catalog bridge now owns the ICU chart locale and artist collator
operations. The desktop no longer builds C++ chart or song library
bindings. Only fixtures and the native Windows path comparator need
the picker bindings. The MinGW build uses the Rust wide-path order.
Ten Rust checks and eight native search, sort and preview checks passed.
The Linux retail archive and Ninja dependencies contained none of the
former game, chart, library or picker objects or generated headers.

Database storage and asset lookup generate C++ bindings only for the
test fixtures. Rust stores the background worker and installation by
value. Only a native shader fixture requests a boxed installation.
Removing the old generated headers exposed an unconditional shader
include. Gating its whole declaration block fixed the clean release
link. Ninja dependencies and the compiled bridge archive confirmed
that no old asset or database header or object was used. Eight Rust
database and catalog checks, nine resource checks and the native
score, profile, catalog, shader and texture checks passed.

The release settings interface now contains the locale and translation
adapters and the associated device discovery handle. The settings
document, live registry, menu values and their C++ accessors are only
exported in fixture builds. The release executable linked with the old
settings header removed. Its bridge archive and dependencies omitted
the old interface. Five Rust settings checks, thirteen native startup
and device checks and the core-only compile passed.

Window placement, resize actions, stereo mode, eye viewports and GL
context attributes are plain Rust values. Context setup borrows a
fixed attribute table. Eleven Rust window and SDL checks and four
display integration checks passed. The Linux joystick tester reported
the expected title and keyboard modifiers and exited normally.

Desktop startup now gets audio discovery from the same settings labels
used by the device menu. Rust owns the options and joystick diagnostic
state. Only the scripted launcher needs the CLI bridge. The Linux
release linked without the old CLI header or archive member. Four Rust
startup tests, five command-line tests and eleven scripted launch tests
passed. The desktop audio help listed the PulseAudio inputs and outputs.

Rust checks the FFmpeg parameter copy before reading gain tags or
opening the decoder. A new scripted failure stopped at the expected
operation with the original error text, no resampler and no packets.
Fifteen focused decoder checks passed. The three sample rates matched
all 600,000 reference PCM bytes and the reordered AVI matched all
460,800 RGB bytes including rewind.

The output callback skips the preload queue and command locks while
the queue is idle. Writers publish the flag under the controls lock.
Busy effects, unavailable controls and preloading songs keep the retry
active. Seven Rust output and queue tests, six output integration tests
and six decoder and preview checks passed. In a release microbenchmark
on this host, beginning a silent 1,024-sample block took 46–50 ns
before and 32 ns after. This measures callback overhead only.

Catalog comparisons reuse the last four short charset checks per
thread. They still report unreliable guesses in the original sequence
and compare through ICU. Errors and fields over 256 bytes are never
retained. Eleven Rust checks and ten native checks passed, including
duplicate IDs, rescan, and score panel formatting. Across 8,192
comparisons of accented names with logging inactive, the median cost
per pair fell from 1,631 ns to 159 ns for a repeated pair and from
1,631 ns to 922 ns with 128 different right-hand titles.

Raster identification reads a twelve-byte header before allocating
the SVG scan buffer. An interrupted read now retries without losing
a split opening tag. Two Rust unit checks, the cross-buffer signature
integration test and seven native image cases passed. The release
linked without the image fixture header or archive member.

Each joined player keeps its live controller delay setting. Dance
players also retain the miss penalty. Frame and recording reads use
the same bindings and release their read guards before processing
events. The binding, penalty and shortcut checks passed, the autoplay
fixture compiled, and the Linux dance screen handled Up and Right on
a generated StepMania chart and exited without GL errors.

A rejected glyph transfer can leave every texture slot populated.
Keep the slots for that draw and retry the unchanged text on the next
frame, clearing the failed phrase from the singer cache. The test
first reproduced a skipped retry. Ten focused glyph and texture checks
and two theme checks passed. The Linux vocal scene matched all 96,000
reference bytes in the lyric strip.

Navigation buttons and menu axes are native Rust enums with the
original repeat threshold. The scripted browser now sends the same
generic controller names as the XML profiles. Nine focused Rust
mapping, repeat, navigation and controller checks passed, as did
the native live-selection and sort persistence test.

CMake writes the package, version, resource and locale paths and actual
MIDI and camera build choices into the Rust entry object. The launcher
keeps the Windows console through teardown and orders the termination
hook, SDL readiness, console and CRT seed calls. The C++ main source and
webcam feature header have been removed. The native adapters expose those
library calls, the ICU codec and the PortAudio lifecycle.

Both Linux configurations linked and printed the configured version.
Eleven launch tests passed. The desktop joystick tester matched that
version, reported MIDI enabled and camera disabled, accepted modified
keys and exited normally. Audio help enumerated PulseAudio. Both Apple
architectures cross-compiled. The universal core and entry object each
matched both inputs after extraction. This checks Rust compilation and
packaging only. The Apple desktop still needs an SDK link and live run.

Custom song articles with optional or repeated bytes now use Rust byte
expressions, including lazy matches and escaped pipes. Literal and
fixed-width words retain their direct comparison path. The expression
uses the active locale's byte classes and original alternative order.
Unsupported captures, ranges and malformed rules still use the host.
Seven checks passed on each of libstdc++ and libc++, comparing 2,048
keys per library against its replace operation. Four native article and
locale checks passed.

Singer score textures now follow the microphone index across changes in
activity. The fifth and later inputs previously reused the first four
textures. Rank captions share one texture per caption, and all labels
use the same parsed theme. Nine focused Rust checks and two placement
checks passed. In a Linux game with six synthetic input channels, all
five visible microphone icons retained the same bounds and pixel counts.
Scores and fades depend on live timing.

Vocal score rows keep their text buffers between active and silent parts
of a duet. Only the active prefix is drawn. Each row formats its digits
again when its numeric value changes, while layout, tint and timing are
updated on every draw. Four singer tests passed, including a transition
from three singers to a silent part and back with a changed score.

Rust now sequences opening the FFmpeg input, discovering streams, picking
the track and activating the codec. A failure at any step stops startup.
The input and resampler diagnostics again identify the original FFmpeg
constructors. The original signature probes matched on Linux GCC, Windows
MinGW and Apple-targeted Clang. MSVC formatting remains unverified.
Seventeen targeted Linux checks passed. The channel-change fixture
matched all 600,000 PCM bytes across three rates, and the reordered AVI
matched 460,800 RGB bytes over the initial pass and rewind.

Stereo fades process pairs with fixed lengths and handle a trailing left
sample separately. The scalar comparison covered 1,000 combinations of
unequal input and output lengths, fades, clipping at full gain and center
suppression. Four focused playback and mixer tests passed. A Linux release
microbenchmark of 1,024 interleaved samples took 503 ns instead of 650 ns
per active ramp (median of eleven batches of 16,000 blocks). This measures
one part of an audio callback.

Custom song and artist sorting rules now handle counted repetitions,
non-capturing groups and consistent ASCII ranges in Rust. Mixed ranges
such as [A-z] stay with the native matcher because the two libraries
produced different results. Nine checks passed on each of libstdc++
and libc++, including 3,840 comparisons per library with native keys.

The MinGW folder picker now finds parent folders in Rust. It shares the
browser's drive parsing and recognizes one non-separator UTF-16 unit
before a colon. Removing the old assumption that a leading slash could
be a drive fixed ordering differences. All 12,177 parent results and
stable sort positions matched the MinGW filesystem reference under Wine.
Three Linux path checks and eleven Windows path and article checks passed.
Other Windows standard libraries retain native parent handling.

MinGW scans, chart keys, graphics filenames, locale paths and folder
labels now reuse UTF-8 bytes directly. Both directions of the MinGW
filesystem conversion reproduced the original 12,177 filenames. Invalid
sequences still call the native converter to preserve its error message.
Seven focused Windows checks passed under Wine and eight passed on Linux.

The MinGW media resolver now preserves the exact spelling of rooted,
drive-relative and relative chart hints. A Windows reference compiled
from the original two-argument absolute() matched all 513 combinations of
chart directories and media hints under Wine. This includes the MinGW
behavior of interpreting a leading pair of separators relative to the
current drive. The scanner preserves a configured trailing dot in the
cached folder. Eight Windows unit checks passed, as did six targeted
Linux checks for headers, media, diagnostics and the cache.

Standalone MinGW Cargo integration tests no longer link desktop-only
console, exception or GL driver bindings. Only CMake supplies those
objects. Both Windows media integration checks now link and pass under
Wine. The Linux CMake game linked, displayed the matching version in
the joystick window, accepted keyboard input and exited normally.
Standalone SDL builds can report unused desktop code because they no
longer compile the application entry. Use CMake for the linked game.

The loader now copies a retained song list outside the write lock and
rechecks its identity before publishing. A concurrent clear or append
forces a retry. Four snapshot tests passed, including two writers
appending 64 rows each. In a Linux release run with 12,000 songs and a
browser read starting 10 microseconds into each of 151 appends, median
read time fell from 41.8 microseconds to 70 ns. The 95th percentile
fell from 68.8 microseconds to 220 ns. Publishing 12,000 songs with
snapshots every 512 rows stayed near 1.09 ms.

CMake now links iconv on macOS and dbghelp on Windows as requested
by rustc --print native-static-libs. Checked arm64, x86_64 and universal
output paths and dependencies. Both Apple Rust archives and entry objects
matched their extracted slices. A linked Mac application still needs an
Apple SDK and native dependencies.

The root Windows package from 63355a408 matched all 722 staging files.
A Wine Windows 11 game opened drive-relative media filenames with accented,
CJK and supplementary characters. The same Ogg was selected for preview
and gameplay, all seven bars of the generated H.264 AVI were visible on
stage, the previous log rotated byte for byte and the game exited normally.

Dance ratings and singer ranks now keep a texture per fixed caption and
translation mode. Successful steps still translate twice. Installing a
message catalog invalidates captions, and a failed lookup or upload can
be retried. Dynamic popup text stays separate. With three overlapping
ratings over 60 frames the number of text changes fell from 180 to three,
with four lookups. Five targeted Rust tests and five locale/catalog checks
passed. A Linux StepMania run displayed the rating alongside the 222 score
and held arrows and exited normally.

Each joined player keeps the last translated mix key and instrument hint.
The key is still sampled after drawing, so a change made during the same
frame takes effect immediately. In a 60-frame check the stable track went
from 60 lookups to one. Four focused Rust checks and three stream/output
checks passed, covering catalog changes, retry, shared-stem correctness,
bends and active playback commands. Refreshed the replay patch for the
application header and checked application and Rust compilation.

Rust now owns DrawView and ViewErrors and executes context initialization,
blend restoration, shader selection and screen/eye viewport changes. The
raw driver reuses the same program and error calls as other draws. Seven
targeted viewport, shader and stereo checks passed. In a Linux vocal game
the 640 by 50 RGB lyric strip matched all 96,000 reference bytes both
with stereo disabled and with red/cyan stereo enabled. Both games exited
normally without GL errors.

Rust applies the FFmpeg converter options in order, stopping at the first
failure before initialization. The adapter handles FFmpeg's versioned
channel layout API and individual option setters. Injected an output-rate
failure and checked that neither format is set, initialization is skipped
and the converter is released on its reader thread. Seven focused decoder
checks passed. The changing-channel AAC produced identical PCM at 32,
44.1 and 48 kHz across all 600,000 captured bytes.

Rust now executes the texture transfer plan, including filter changes,
anisotropy, pixel byte order, image allocation versus update, mip extension
and the four GL checkpoints. The display thread checks the final active
row against the pixel buffer before calling GL. The test with short RGB,
BGR, RGBA and Cairo buffers reached the submitter before the change, then
rejected all four and accepted each complete image without final padding.
Six focused unit tests and two movie/camera tests passed. A Linux game
displayed video and matched the 96,000-byte lyric strip exactly.

Successive menu rows can reuse the parsed text template when the decoded
SVG is byte-identical. File lookup, decoding, warnings, independent label
styles and retry after errors are preserved. The 24-row test now parses
once, previously 24 times. Three focused label checks and two SVG checks
passed.

Each decoder lends FFmpeg a Rust cancellation flag for its lifetime. A
preview or song being dropped signals before waking blocked queues and
joining the worker, so interruptible input operations can finish early.
A simulated pair of stalled discovery/read operations reached both
two-second timeouts before the change and completed together in 2 ms
afterwards. This tests the callback contract, not timing guarantees for
drivers that never poll. Eleven targeted decoder tests and a live Linux
song transition passed with the reference lyric strip intact.

Dropping a queued song signals all its stem readers before joining any
of them, still off the audio callback. A two-reader fixture requiring both
signals timed out after two seconds with serial shutdown and finished in
2 ms with the grouped stop. Five focused native checks and three queue
and opening-order tests passed.

Rust explicitly closes audio devices after aborting all streams. The
session keeps each callback alive during close, reports the original
driver text on failure and releases the callback before the next close.
The native destructor remains a fallback for an unclaimed handle. Five
focused setup, restart and failure tests passed, including an injected
first-device close failure. The replay patch still applies.

Rust handles capturing groups in custom artist and song title article
rules. The first user capture takes the original third replacement slot,
even when a different alternative matches and leaves it empty. Repeated
groups that can retain an earlier capture stay with the native matcher.
Five focused tests passed with both libstdc++ and libc++ on Linux. Each
library matched all 12,800 captured-group inputs and 3,840 ordinary
variable article keys.

The Rust cover loader starts RGB expansion and advances by the number of
padded JPEG rows decoded. The adapter limits libjpeg row pointers to a
single 16-line block and catches jumps within each call. Three Rust and
two queued artwork or detection checks passed. Three generated covers
(3 by 35, 137 by 521 and 513 by 513) matched the one-line-at-a-time
libjpeg reference in all 1,338,604 bytes, including padding.

Each microphone keeps the leftmost pitch note per visible part. The
cursor resets on rewind, advances across rests and leaves the previous
note available for interpolation. Texture phase and accumulated clock
steps still start at the last gap. Four unit checks and the held-pitch
test passed. Against the previous optimized library, positions, UVs and
strip ranges matched in 631 frames with overlaps, gaps and seeks. Median
time to build one wave on a 4,096-note chart fell from 7.495 to 5.778
microseconds at 490 seconds and from 5.865 to 5.738 at 20 seconds.

Raw controller logs use the same Rust decimal formatter as the other
desktop diagnostics. All 65,536 joystick positions and 256 MIDI values
matched fmt. The original Rust display format differed on small exponents
and NaN. Three unit and two input checks passed after the change.

High-score labels now measure tab fields directly into 32 Rust column
widths without allocating a list of cells. Only the occupied slice of
pixel positions crosses into Pango. Three focused unit checks and the
theme tab test passed. The Linux desktop linked, and all 286,856 bytes
of five rendered score tables matched the previous layout, covering
zero, one, four and 32 positions and a reset to the default tabs.

Audio seeks invalidate one flag per 2,048 interleaved samples. The
first read or write clears just the touched pages, including partial
pages at a wrap. Tempo analysis substitutes silence for untouched
pages. This removes a synchronous 8,640,512-byte clear per stem from
the callback. Across three paired Linux runs the median reset took
0.41 microseconds versus 118 microseconds. Steady 1,024-sample reads
remained around 0.19 microseconds. The timings cover the ring operation,
excluding decoder latency. Six capacities and 1,500 randomized cases
matched the previous release library in all 14,418,292 output bytes.
Four unit checks, four playback checks and three real preview checks
passed. The channel-change fixture matched all 600,000 PCM bytes at
32, 44.1 and 48 kHz.

Preview analysis now consumes a preallocated snapshot once and copies
only live PCM pages. Untouched and invalidated pages already contain
silence except for the first sample touched by the loader. The callback
clears that marker. With 270,017 live samples the isolated median snapshot
cost fell from 252 to 23 microseconds, at half capacity from 291 to 143.
A full buffer still uses one copy (269 versus 275 microseconds). Six unit,
four playback and three desktop preview checks passed. The same 1,500
randomized cases still matched byte for byte.

Rust formats the cached desktop timestamp for the startup banner, file
and profiler. The CRT provides local fields and retains its own behavior
for years outside 1000 through 9999. The Linux desktop linked. Across
six timezones, 74,286 timestamps including clock changes matched every
byte of the previous strftime output. Two clock and one log sink check
passed.

The log writer records its label range as it appends the subsystem and
level. Rust now lends Windows the three checked console slices alongside
the full redirected line. The range test with binary data and the log
and profiler sink test passed.

Windows 11 x64 desktop package at 9635e7ec9 includes the decoder stop,
multi-stem seek, preview snapshot, pitch cursor, JPEG loader and console
changes. All 722 files in the portable folder and ZIP matched staging.
With a prior log already present, Wine 10 rotated it byte for byte,
opened Zoë.ogg for preview and gameplay, displayed all seven bars of
the generated H.264 AVI during vocals and exited normally. This
exercised redirected output. Live Windows console colors and physical
Windows devices remain unverified.

Native Unix CMake builds pass the selected C++ compiler to Cargo so the
bridges and decoder operation names follow the desktop compiler. A CMake
probe reproduced a missing compiler before the change. The native, arm64,
x86_64 and universal configurations now preserve a compiler path containing
a space. The Linux game linked. Both Apple Rust archives and both main
objects built with Rust 1.88 and matched their extracted slices. This
covers the Rust build and link inputs only. No Apple SDK was available.

The dance lane drops offscreen beat pairs before building its strip.
It retains the pair crossing the top edge and the exact texture phase,
including after stops and seeks. Two unit tests and the stop and strip
integration test passed. On a 4,096-beat chart at 990.52 seconds, the
Linux release build submitted 24 vertices instead of 7,944. Median time
to prepare the lane fell from 35.27 to 1.10 microseconds. The generated
StepMania chart displayed the lane and hit feedback under Xvfb, took
dance pad inputs and exited normally with no GL error.

Guitar and drum boards use the actual lane tilt and kick displacement
before omitting old beat pairs. The first retained row keeps the previous
beat's rounded time for solo tint and the full strip's texture offset.
Five focused unit checks and the cropped-neck integration test passed.
The Linux desktop linked. For an isolated release comparison of the strip
builder at 990.52 seconds, the submitted vertex count went from 7,940 to
32. Median CPU time fell from 161 to 1.52 microseconds on guitar and from
161 to 1.53 on drums. These timings exclude the rest of the frame.

Companion media discovery now lists every matching candidate in the
original rule and filename order. Only the last match is assigned and
removed. Older matches remain available for the next field. Explicit
paths are borrowed and checked once, with repeated missing-file entries
retained for repeated rules. The regression case previously logged five
names instead of nine. Three diagnostics and four media checks passed.
The Linux desktop linked. Three paired release runs on tmpfs took
6.33–6.44 microseconds for seven files, previously 6.89–7.06. With
150 unrelated files this took 23.17–23.25 versus 23.95–24.65.

Cache reads and writes now poll the scan state between rows. A cancelled
read never indexes a prefix, and validation still rejects trailing JSON
before taking any random draws. Saving checks again after flushing and
before replacing the live file. Cancellation discards the temporary file
and suppresses the successful-update notice. Four focused unit checks
and three cache integration tests passed. In five Linux release runs
with 12,000 headers, cancelling after the temporary file appeared kept
the original two-byte cache. The previous build replaced it with a
5,388,892-byte file. Median time to join fell from 14.96 to 0.36 ms.
The check cannot interrupt an operating system call already in progress.

The macOS bundle stays in Rust. Startup passes the language, font,
Pango and empty pixbuf settings in the same order as the original.
The native environment adapter takes a single name and owned value.
Four platform tests passed. The Linux desktop linked, and both Apple
Rust cores, entry objects and the isolated setenv adapter compiled for
arm64 and x86_64. The universal slices matched. Actual bundle resource
lookup still needs a macOS run.

Rust now directs Pango path placement, optional preserved fill and
optional outline on a canvas borrowed for one synchronous draw. The
Cairo adapter keeps the surface and drawing context local. The Linux
desktop linked. Four layout checks passed. Twenty Pango rasterizations
covering five tab configurations and all four fill and stroke combinations
matched the previous renderer in all 1,147,424 bytes. Three paired
runs put the median outlined two-line score at about 343 microseconds
before and 344 after, within run-to-run variation.

Rust now configures the FFmpeg input layout and stereo output layout
separately. The native adapter borrows declared input layouts and makes
a temporary descriptor only when FFmpeg reports an unspecified layout.
Seven decoder tests passed. The setup test now injects failure at every
one of the six options and at initialization, checking the precise prefix
and worker-thread cleanup. Both the changing-channel AAC fixture and a
generated 44.1 kHz mono WAV with no channel layout matched earlier
output at 32, 44.1 and 48 kHz, all 1,200,000 PCM bytes combined.

### Song cache after an interrupted run

When a previous save leaves a temporary file and the process ID is reused,
the loader now claims a numbered sibling with exclusive creation. It only
renames or cleans up its own file. The two-collision fixture reproduced
AlreadyExists before the change. It passed with both earlier files intact,
along with four cache integration checks and four cancellation checks.

### Direct song cache serialization

The writer borrows header fields and streams JSON keys in the sorted
order used by Songs::saveCache. This removes the per-song property tree
and temporary key allocations. On Linux, saving 12,000 headers took
14.50 ms versus 36.51 ms median over eleven runs. All 10,562,672 bytes
matched the prior writer, including Unicode, escaped strings, omitted
fields, non-finite times, all 14 stems and capped load status. Six loader
unit tests and five integration checks passed.

### Reading cached song headers

The loader reads keys into fixed slots shared with the writer. It waits
for the last occurrence of each property before checking types. Non-object
rows and wrongly typed headers count as skipped. Invalid JSON still fails
the whole cache. Unknown values are parsed and discarded.

The same 12,000-row file read in 21.36 ms versus 52.26 ms median over
eleven runs. The writer took 15.22 ms and matched every prior byte. The
3,000 complete rows round-tripped all 47 properties. The remaining 9,000
had a deliberately non-finite end time stored as null and were skipped
by both versions. Six loader unit tests and six integration tests passed,
including duplicate keys, invalid types, cancellation and syntax errors.

### Stereo attachment storage

The color and depth attachment descriptions now stay in Rust. Each
display-thread texture binds its name, defines empty storage and selects
mip level zero before the framebuffer is bound. The GL adapter only
receives the dimensions, format and element type for glTexImage2D. Four
stereo/render checks passed. The stereo vocal gameplay run exited
normally and all 96,000 RGB bytes in the lyric strip matched the earlier
red/cyan capture.

### Camera capture and optional recording

The Rust capture worker now orders capture, optional write and borrowing
of the completed BGR image. A failed capture skips the writer and a
failed write skips that frame's publication. Both retry on the next
iteration. Four native worker tests and four Rust camera checks passed,
including an injected write failure. The MinGW adapter compiled against
OpenCV 5 with recording enabled and disabled. This host has no physical
webcam for a device run.

### Audio callback during overlapping previews

A fifth overlapping song previously grew the renderer list inside the
device callback. Enqueue now stages empty storage whenever the transport
list grows. The callback transfers the songs newest first, leaving the
old allocation for reuse. Completed gain, bend, fade and sample commands
stay alive until the producer reuses the command buffer. The callback
no longer drops their strings or shared names.

Twelve focused mixer, queue and output tests passed. The storage test
tracks the actual allocation and transport order through 17 overlaps.
A Linux release comparison ran 680 song changes with pending replacements,
center suppression, guitar gain and bend, drum triggers and fades. All
2,560,000 output bytes matched. Across five paired runs the median
command update took 50 ns versus 70 ns. This measures the update alone.

### Joystick and MIDI device filters

Rust now handles escaped separators, NUL and four-digit escapes in the
single-byte range for raw device names, including bracket expressions.
A high byte used as a range endpoint still follows the linked standard
library. Control-letter escapes also stay native because libstdc++ and
libc++ give different results. All three filter tests passed against
both libraries, including comparisons over all 256 byte values. Three
profile integration tests passed for shipped devices and overrides.

### Shared save behavior for game data

The database, settings, song list and image cache now use the same
exclusive temporary creation and collision retry as song headers.
Durable saves still sync before renaming. Cache saves still skip that
sync and song scans can cancel before replacement. An overlapping save
previously failed with AlreadyExists. The regression test now verifies
that an outer failure keeps an inner completed save intact. Two cache
cancellation checks and seven file format integration tests passed.

### Video shutdown during screen changes

Media teardown interrupts the movie before joining the webcam worker
and deleting GL textures. The video queue detaches queued frames and
spare buffers, wakes the worker and frees the pixels outside the lock
while FFmpeg closes. A final in-flight texture upload cannot repopulate
a stopped queue. Eight video unit tests, four queue integration checks
and four native reader cancellation and seek tests passed. The Linux
preview-to-gameplay run displayed the generated AVI, matched all 96,000
RGB bytes of the reference lyric strip and exited normally.

### Late media startup completion

A buffered FFmpeg call can return success when a browser preview has
already been cancelled. Rust checks the stop signal after input open,
stream discovery and parameter transfer and inside the codec-open lock.
The injected late-success fixture reached codec activation before the
fix. It now exits each stage without further startup or an error message.
Six targeted decoder startup, cancellation and seek tests passed.

### Translated counters without a C++ formatter

The Rust formatter handles the unsigned replacement fields used by
translated item counts, load messages and scores. It handles repeated
index zero, escaped braces, dynamic width, alignment, fill, alternate
bases and locale grouping. The locale facet uses decimal digits even
when a base was specified. The C++ Labels interface no longer has a
formatting callback. Three label and grouping tests passed. A comparison
with fmt 10.1 matched 4,606 templates and values including formatting
errors, Unicode fill and the maximum unsigned 64-bit count.

### Remove the fmt library

Rust now formats high-score dates, including the classic English names
used by the original unlocalized format call, local or UTC fields, time
zone offsets and ISO week boundaries. The CRT supplies calendar fields
and the zone. The game and tests no longer include, discover or link fmt.
Package inputs and build instructions were updated for all platforms.

Against fmt 10.1 all 124,040 date results matched in Paris, New York,
Kathmandu, Adelaide and UTC. Six Rust checks and the four original
native checks passed, followed by five checks without fmt using fixed
reference strings and CRT fields. The Linux game and tests linked
without fmt. The clock adapter compiled for MinGW, Apple Silicon and
Intel macOS. No new Windows archive was produced.

### Remove Boost.Locale and Boost.Predef

Rust loads each GNU MO table from the first matching locale and path,
caches the configured choices, and switches the active messages before
publishing the ICU collators. Settings, chart parsing and screen text
share this lookup. The scripted launch fixture still injects failures at
each step. Windows supplies its default language and country when the
locale environment variables are empty. The platform guards use compiler
macros. The desktop, tests, installers and CI no longer request Boost.

A local Boost.Locale reference and Rust matched for 14,472 lookups across
the 16 shipped translations, fallback languages, regional overrides,
modifiers and legacy French encodings. Nine focused Rust tests and 11
launch checks passed. Both Linux desktops showed the same French menu
text and layout under Xvfb. The animation phases differed. MinGW compiled
the affected host sources. Catalog input assumes the UTF-8 encoding of
the shipped files. Auto supports UTF-8 and the game's single-byte pages,
with ASCII for an unspecified codeset.

### Classic punctuation and byte classification

The old message generator used empty numeric grouping in all 26 tested
locale settings. Its byte lowercase and whitespace tables matched Rust
for all 6,656 inputs including vertical tab. Rust now supplies both
tables and the score and count punctuation. Only a scripted test host
can replace the classification facet. A new localized count test failed
with "Missing song loader adapter" before removing the dependency.
Fourteen Rust tests and eight native language, article and score checks
passed after the change.

### Custom article and device expressions

Rust handles ordered alternatives, capture history, lookaheads,
backreferences, byte classes and counted repeats for the expressions
outside the regular subset. Controller and MIDI matching still use raw
device bytes. Article replacements use the original capture numbering
and original case. GNU and libc++ differ on range ordering, control
escapes, repeated captures and assertion scope. C++ matchers are now
test references only. The production Linux executable had no native
regex matcher symbols.

A separate comparison of 105 patterns in search and replacement mode
matched both libraries, including compile failures and 1,105,920 valid
input comparisons. Twenty focused checks passed with each library,
five controller integration tests passed without the reference code
and eight native checks passed. MSVC expression behavior still needs
verification. The parser bounds expression nesting at 128.

### Remove CompactEncDet from desktop and test builds

Chart, device and catalog text now use the Rust detector. It implements
the original unhinted WEB_CORPUS call with seven-bit mail encodings
ignored. It preserves the model's sample limits, rescoring, tie order,
MIME spelling and confidence flag. The BOM shortcut and the per-operand
uncertain-encoding diagnostics remain outside the detector. ICU handles
the remaining conversions, case mapping, collation and search.

The model and state machines are adapted from Google CompactEncDet 2.2
at 28f46c18c60b851773b0ff61f3ce416fb09adcf3, the revision used by the
Windows dependency lock and the Linux reference. Copyright 2016 Google
Inc. The Apache 2.0 license is in docs/license/Apache-2.0-CompactEncDet.txt
and is installed with the game. The model contains only byte tables.
In order, model.bin stores the 65,536 kMostLikelyEncoding entries, b1,
b2 and b12 for each of 67 ranked unigram_table entries, four hires
selectors per rank (255 for absent), then the 22 distinct 1,024-byte
hires tables in first-use order. The other tables in data.rs include
the no-hint starting scores, family and encoding metadata, UTF state
machines and Latin trigram weights.

The original detector and Rust agreed on both outputs for 107,758
inputs. These include all zero-, one- and two-byte inputs, chart
fixtures, multilingual metadata, mixed encodings and 135 cases around
the 256 KiB sampling boundary. One boundary case exposed a final byte
outside the capped sample. Rust now uses the full chart end for that
check. Eleven focused Rust checks and ten native checks passed. Both
Linux builds linked without the detector library.

### Unicode and collation

The desktop now builds with ICU's C++ API disabled in its ICU adapters.
Rust supplies UTF-16 input, owns the conversion buffers and retry logic,
prepares both collation orders, and publishes the selected locale for
chart readers after the collators open. The C interface still provides
legacy conversion, full folding and locale-sensitive case, search and
sort operations. Each search keeps the original query and current row
alive until ICU releases them. Export uses a separate collator snapshot.

The Linux release executable has no undefined ICU C++ symbols. The 15
Rust encoding tests and 27 focused native checks passed. They include
direct comparisons with ICU C++ for stateful and damaged text, search
rows, title and uppercase mapping and both artist key strengths across
eight locales. All explicit menu locales matched in a separate comparison
of canonical IDs and order keywords. The C canonicalizer can retain a
legacy system alias such as iw_IL where the C++ version reports he_IL.
The game only inspects the language subtag for Turkish and Azerbaijani.
MinGW compiled the changed translation units. Physical Windows and macOS
runs remain open.

### Webcam driver

Removed OpenCV from desktop capture, build and package inputs. Rust
selects video4linux2, DirectShow or AVFoundation, retries the default
device and negotiates the original minimum size. The capture thread
owns an interruptible FFmpeg decoder, converts frames to BGR and retains
the existing pause, generation and shutdown rules. The optional writer
still uses the home directory, PIM1 (MPEG-1 video) and the original
float frame-rate fallback. Rust chooses the corresponding MPEG-1 rate
including the exact fractional NTSC values. FFmpeg handle operations
and encoding calls still go through CXX.

With ENABLE_WEBCAM set to AUTO, installing the libavdevice development
library enables the driver. Set SAVE_WEBCAM_VIDEO=ON to build the
optional recording support. Both camera-enabled and camera-disabled
Linux executables linked. Two camera unit checks and eight targeted
camera and decoder checks passed. The generated FFmpeg input produced
BGR red and both 25 and 30000/1001 fps recordings contained twelve
packets with the expected codec, dimensions and durations. MinGW compiled
the capture and decoder code with and without recording. This host has
no physical camera. Device ordering, mode selection, colors and latency
on actual hardware still need comparison, particularly for Windows
DirectShow and macOS AVFoundation.

### Audio and MIDI table order

Rust now handles the full sequence of bucket growth for little-endian
64-bit GNU and libc++ desktop builds, including MinGW. The growth
points follow the GNU prime rehash policy and libc++ next-prime rules.
The previous size limits were 10,273 and 12,853 entries. The reference
tables stay isolated in src/platform/tables.rs for tests, the Microsoft
STL and other word sizes or byte orders. A Linux release link showed
no C++ unordered container symbols. The fallback compiled separately.

Ten focused checks each on GNU and libc++ covered stem and microphone
tables up to 64,000 entries, MIDI gaps and collisions up to 51,438
ports, effect removal and reload, and bitwise output of the effect mix.

### Target-specific sorting and shuffling

Cargo now preprocesses the target standard library headers with the
same cc toolchain used by CXX. Rust selects the hash variant, expression
rules, tie ordering and shuffle algorithm at build time. The desktop
omits the reference bridge when the target's algorithms are available.
Compatibility builds can still call the original algorithms. Playlist
and artwork shuffles receive independent 32-bit seeds from the Unix
random device or Windows CRT. The game and audio clock still share
their original CRT sequence.

Fourteen focused comparisons each passed against GNU and libc++, with
uniform draws across the 32-bit boundary, full shuffles up to 65,537
items, dance chords and artist exports. A live queue shuffle test passed.
The compatibility branches compiled separately. The Linux release
executable linked without native sort, shuffle, unordered container or
random_device symbols. The MinGW probe chose GNU rules and the Windows
seed adapter compiled. Both Apple Rust archives chose libc++ and their
universal slices matched the original archives. The full Apple desktop
still requires the SDK and native libraries.

### Windows path adapters

MinGW now validates both narrow and UTF-8 filenames in Rust. Wine
comparisons against 36 native conversions in the C and UTF-8 locales
gave one identical diagnostic for malformed input in either direction.
The eight selected Windows path and shuffle checks passed before and
after removing the converters. The known-folder adapter now returns
the original UTF-16 units to Rust. The Windows translation units passed
a MinGW compile check. Non-MinGW Windows builds retain the STL path
codec and path comparison for their distinct filesystem semantics.

The Windows, AppImage and MacPorts package lists now use FFmpeg for
camera support. Removed stale glibmm, sigc++, OpenCV and obsolete C++
JSON and networking package requests. CMake configuration passed and
the MinGW runtime dependency check for the retained libraries plus
libavdevice found no TBB, OpenCV, Boost or fmt imports. No remote
workflow was run.

Score timestamp conversion now uses the target clock's signed tick
range in Rust. Only the CRT calendar and timezone query remain native.
Four date tests each passed on GNU, libc++ and MinGW under Wine,
including imported times that wrap at the clock boundary.

The Windows 11 x64 portable directory and ZIP at 341abb492 both
matched all 698 files in the clean install, including libavdevice.
Under Wine 10 in Windows 11 mode the previous log rotated byte for
byte. Preview and vocal play opened the drive-relative Unicode audio
path, the stage displayed all seven bars of the generated H.264 AVI
with reordered frames, and the game exited normally. Hardware checks
on Windows remain open.

### Preview tempo without a C++ adapter

The Rust preview worker now owns aubio::Tempo. The binding uses
SpecFlux explicitly because aubio 0.4.9 maps the tempo method "default"
to specflux. The generic onset default differs. CMake keeps the same
single-precision library for the reference and the game, including
cross-builds. The snapshot still feeds 768 mono frames per hop into a
1536-frame window. Standalone Cargo tests can omit aubio.

The Linux release passed the DecoderReader comparison of every click
track beat and the one-shot handoff with the original aubio loop.
Three Rust tests passed for the snapshot, sparse pages and cancellation.

### Text layout and painting in Rust

The desktop now uses pangocairo for font map selection, both layouts
of a tabbed phrase, pixel measurement and Cairo paths. Fontconfig still
registers bundled fonts. Cairo takes ownership of a cleared ARGB buffer
for the draw. Its final release returns the vector to the phrase.
The Rust bindings require pangocairo 1.40 or newer and cairo-gobject.

Compared all 90 Linux renders with the previous C++ TextRenderer using
the same DejaVu Sans font. Dimensions and every ARGB byte agreed for
three weights, alignments, caps and joins, filled and outlined text,
tabs, multilingual text, empty runs and damaged UTF-8. Invalid sequences
need one replacement glyph per byte. The Rust text tests passed with
and without the optional desktop backend (six and four, respectively).
Both Linux builds used PangoCairoFcFontMap and exited normally under
Xvfb. The 1,133 solid black or white pixels in the menu label region
agreed. The animated background and loading notice differed in time.
Windows and macOS have not been retested since this change.

### SVG theme artwork

With librsvg 2.52 and newer, Rust opens the document and uses its
intrinsic pixel dimensions or its viewBox. The safe bindings call the
installed renderer. Glyphs and SVGs share one Cairo buffer owner.
Older systems retain the integer size API under game/legacy. The
modern build omits the SVG C++ file, types and calls. The queue tests
already use decode_other for missing files, so they no longer need a
second scripted SVG reader.

On Linux, ten default theme files and a fractional viewBox fixture at
0.75, 1 and 1.375 scale matched all 33 original renders byte for byte.
Five Rust checks covered SVG dimensions, damaged cache recovery,
Unicode filenames, alpha, glyphs and buffer reuse. Two measurement
and cache tests passed without the desktop renderer. The native
cancellation test passed. The compatibility source compiled against
the deprecated APIs here. A pre-2.52 runtime was unavailable.

### WebP covers

Rust now calls the same WebPGetInfo and WebPDecodeRGBAInto functions
through the safe libwebp crate. CMake supplies libwebp on every target
and no longer links optional WebP muxers. The new test failed on the
standalone stub and passed after the change. It checks all four RGBA
channels and the different errors for a bad header and a short payload.
The native queued artwork comparison passed on Linux.

### JPEG artwork in Rust

The artwork worker uses libjpeg-turbo-rs with the original integer
transform, grayscale expansion and progressive block smoothing. It
supplies the end marker that jpeg_mem_src used at EOF. RGB rows expand
backwards to four-byte boundaries. The previous renderer also started
four-component rows at the RGB pitch. The Rust worker preserves that
overlap and the unused bytes at the end of the allocation.

On Linux, compared the full buffers from the old adapter and Rust for
16 bundled images, 160 generated baseline and progressive images with
different sizes, sampling factors, grayscale and CMYK, and 30 interrupted
downloads. Initial results differed on four interrupted progressive
images. Enabling block smoothing fixed those differences. All 206
rasters matched byte for byte. Three focused Rust tests and the queued
artwork comparison passed. The executable has no direct libjpeg
dependency. Packages can still need it through other libraries.
Malformed JPEG diagnostics from the old native decoder can differ.

Fontconfig registration now uses a small typed Rust binding. It owns
one reference until the end of startup, borrows a C string for each file
and leaves the current configuration with its own reference. The only
unsafe declaration is the C ABI contract. All callers use safe Rust.
The rejected-font test passed. The previous and current Linux release
builds agreed on the order and result of all 12 font attempts, selected
PangoCairoFcFontMap and exited normally under Xvfb.

### Desktop startup and platform defaults

The Rust entry signals SDL readiness, owns the Windows console guard
and seeds the shared CRT sequence. The game still uses the platform's
rand and RAND_MAX for music, timing and instruments. Windows playlist
shuffles use the separate rand_s call. The platform CXX bridge and
random.hh are gone. Only Windows and macOS compile platform.cc.

Linux comparisons matched 32,768 draws, normalized doubles and
centered floats across four seeds. Five Rust checks passed for scaling,
platform defaults and SDL events. Two native device tests passed,
including fallback to the preferred host. Windows and macOS startup
still need runtime checks.

The production label provider is now a Rust value. Device names come
from the PortAudio discovery adapter directly. Scripted frames retain
their translation and device overrides. The Linux retail game linked
with the web frontend enabled and printed the configured version. Three
Rust label checks, native version output and device label reload passed.
The replay patch applies after the audio header removal.

Link aubio through performous_core so the static MinGW library follows
its Rust caller. The Linux native preview beat comparison passed. The
Windows 11 x64 package reporting a6eb86ede includes this fix. All 698
files matched staging in both the ZIP and the portable folder. Wine 10
reported the configured version, displayed the menu, switched to the
Fontconfig font map, rotated the prior log intact and exited normally.
This build has not been tested on physical Windows hardware.

## Desktop diagnostic capture

On Linux and macOS the capture guard owns a duplicate of stderr and
uses rustix to switch the descriptor to the pipe and back. Only the
scripted C++ host borrows that descriptor for std::cerr. Windows keeps
its CRT console adapter. Rust registers the process exit callback on
all three platforms and drains pending messages before reporting failure
if a library exits while the desktop log is active.

Six pipe checks passed, including child processes that write directly to
stderr and exit with an open log. Two native launch checks passed. The
Linux retail game opened its menu, redirected four native diagnostics
and exited normally. Windows and macOS runtime checks for this change
are outstanding.

## Score and log calendars

Rust now owns the broken-down calendar fields. src/calendar.rs uses
libc::tm and the reentrant system time functions. It keeps Windows CRT
range checks, UTC fallback, timezone offsets and the original partial
writes outside four-digit years. Unix uses strftime for the zone
abbreviation with a 4096-byte buffer. The original Unix code read
tm_zone directly. A custom abbreviation exceeding the buffer would
produce an empty zone. Windows retains the original 256-byte limit.
Only Windows builds logplatform.cc. Unix retail builds no longer
generate the C++ logging bridge.

The original and replacement Linux retail builds gave identical score
strings and log clock bytes for 14,126 timestamp and timezone pairs,
including DST boundaries and out-of-range values. A MinGW probe under
Wine matched all 22 UTC and local calendar records. Six Rust tests and
three native score date checks passed.

## Controller hardware

Removed the desktop controller C++ adapter. The live Rust controller
state keeps its SDL handles through name lookup and copies the original
bytes with abistr. The MIDI adapter checks the common PortMidi record
layout at configuration time. It keeps PortMidi initialized until every
stream is closed, requests the original 1,024-event buffer, reads one
event at a time and retains the signed return code. Recorded input
cannot initialize the driver. Only native comparison tests build the
controller expression bridge.

Twelve Rust hardware and dispatch tests and the native launch test
passed. A Linux probe used a virtual SDL joystick with a non-UTF-8
name and a PortMidi test driver built against the installed headers.
It checked initialization errors, empty and missing names, unavailable
devices, single-event reads, errors, empty reads and close order.
The retail game loaded the live controller profiles, accepted Cancel
and Start, and exited normally. Physical MIDI and joystick checks
remain outstanding.

## PortAudio setup and discovery

The desktop launch guard now calls Pa_Initialize, Pa_GetErrorText and
Pa_Terminate directly. The retail catalog reads the PortAudio host and
device descriptors in Rust, copying each raw name during the query.
The C++ reference discovery adapter is confined to scripted builds.
The native stream adapter still lends input and output buffers to the
Rust callback and owns the PortAudio stream through close.

With the same virtual PulseAudio sink the previous and current Linux
retail executables printed identical audio help after normalizing the
build ID and clock. The report contained two ALSA devices and four
PulseAudio devices. Six Rust checks and four native checks passed for
backend selection, startup failure, enumeration and label reload.
The scripted test host now intercepts the PortAudio entry points directly.
The replay patch applies cleanly.

## Windows startup

The Rust launcher now attaches to the parent console between CRT setup
and stream connection, then detaches on drop. It reads the roaming known
folder with KF_FLAG_CREATE and copies all UTF-16 units before releasing
the shell allocation. A missing locale environment falls back to the
same two ISO fields with GetLocaleInfoA. The Windows binding uses abistr
0.2.0-rc3 for both narrow and wide C strings.

A MinGW comparison under Wine 10 configured for Windows 11 matched
the C++ locale key and the full UTF-16 path. Five focused Rust tests
passed. The development executable reporting 7bad59ff3 printed the
version, opened the menu, rotated the existing log intact and exited
normally. The portable ZIP still reports a6eb86ede.

The Unix calendar now copies tm_zone directly through a borrowed
abistr string. Compile-time checks verify the size, alignment and
field offsets against libc::tm. This removes the temporary 4096-byte
limit above. A glibc child-process regression reproduced the missing
zone before the change. Seven focused tests passed. The Linux probe
matched all 14,126 previous cases and 2,018 more timestamps with a
4,100-byte abbreviation. The 22 Windows calendar records still matched.

## ICU locale preparation

Rust now prepares the canonical locale ID and the standard and search
collation keys through the ICU C library. The target headers provide the
actual symbol suffix and initial buffer allowance. This also handles ICU
builds without versioned names. The scripted host can inject a failure
at the original points. C++ still owns the two published collators.

All 3,138 input keys matched the prior implementation byte for byte,
including 1,401 errors, existing keyword lists, language tags, empty
IDs, embedded NULs and long values. The Linux retail game linked.
Four native launch tests passed including all three locale fallback
checks. The Linux and MinGW headers both selected the _78 suffix.

## ICU conversion and case mapping

Rust owns each thread's cached ICU conversion handles and calls the
same ICU C functions for transcoding, locale-sensitive lower, upper
and title case, and full case comparison. Input and output arguments
pair the borrowed buffer with its checked length in a scoped call.
The desktop no longer uses the C++ converter class.

Nine Rust encoding and catalog checks and eleven native text and
parser checks passed. These include interleaved failed opens, a second
thread, malformed multibyte data, embedded NULs, expanding title and
case mappings, and locale changes. The Linux retail game linked.

The codec host is gone from both the desktop and scripted interfaces.
Song reads, XML documents, device labels, command line parsing and
catalog lookups reach the Rust conversion functions directly. Eleven
focused Rust tests, eleven native text and parser cases and five
launch and device checks passed. The Linux retail game opened its menu
and exited normally under Xvfb.

### ICU collation, song search and language switching

Rust now validates the search and sort locales before publishing them.
Each search retains its UTF-16 pattern, current row and primary-strength
ICU collator until the iterator closes. Song list exports open their own
ICU collator using the published locale and strength under the browser
lock. No ICU pointer crosses threads. The C++ chart and search hosts
only serve scripted tests. The native direction check uses the same ICU
paragraph API from Rust. The MSVC folder comparator moved to the
Windows platform adapter.

Twenty-one native cases passed, including comparison against fresh ICU
iterators, switching from English to Turkish during a query, sticky
failure on an empty row, artist keys at both strengths in eight locales,
scripted locale fallback and browser selection. Seventeen focused Rust
checks and seven checks with native test bindings passed. The Linux
retail game linked, opened the menu and exited normally under Xvfb.

### Windows console log output

Rust writes log records through the Win32 console or file APIs. A
MinGW comparison under Wine matched the old adapter on stdout and
stderr for all six colors, prefix and body attributes, restored console
state and binary redirected lines. Null and invalid standard handles
were skipped. The separate CRT stderr redirection still needs its own
lifetime guard.

Rust now preserves the CRT streams inherited by a GUI launch and
reopens missing streams on CONOUT$ or NUL. The capture guard duplicates
the pipe handle for the CRT, closes the temporary descriptor and
restores the original stderr before joining the reader. Argument
diagnostics still bypass capture. Only native fixtures intercept
std::cerr. The Windows CRT locale and Fontconfig setup remains native.

Six Linux capture checks and the native exception fixture passed.
A MinGW probe under Wine captured binary lines through 15 consecutive
install and restore cycles. The Windows child-process test also checked
the original LF diagnostic and restored CRT CRLF. Help and invalid-option
output matched the previous desktop after accounting for the version
string and the Xvfb shutdown messages. The Windows game reached the
menu, rotated the old log unchanged and exited normally.

The Windows 11 x64 portable folder and ZIP now report 0e566c963.
All 698 files matched staging. Under Wine 10 configured for Windows
11, the staged game opened the menu and exited normally after checking
the bundled fonts and rotating a prior log without changing its bytes.

### macOS resource directory and preferred language

The Rust Core Foundation adapter obtains the absolute resource URL and
copies its path without unescaping it. The preference must be an array
with a string as its first item. The retained values are released in
reverse order. The existing native setter still installs the resulting
environment values.

Rust 1.88 emitted arm64 and x86_64 Mach-O objects with the expected
Core Foundation symbols. Seventeen simulated bundle and preference
cases matched the former C++ implementation, including null results,
type mismatches, percent escapes and UTF-8 conversion failure. Three
Rust bundle tests passed. No macOS SDK or hardware was available to
link or run the application.

### Window and OpenGL surface

Rust now handles SDL ticks, GL attributes, context capability queries,
the framebuffer and viewport operations, stereo uniform writes and
screenshot readback. The readback consumes the dimensions and aligned
buffer of one validated Screenshot. SDL attribute values are asserted
against the SDL2 bindings. cmake/epoxy.c only returns libepoxy's current
function pointers. Its mutable dispatch slots cannot be imported as
immutable Rust statics. The game no longer compiles graphic/window.cc.

Eight focused Rust checks and the native launch diagnostic passed.
Both Linux configurations linked. MinGW and Linux compiled the epoxy
accessors. The Linux launch logged the same GL driver strings and
context release warning. Separate intro captures differed by up to
two RGB levels during the time-based hue rotation. On the stationary
song screen the game's 1024 by 768 screenshots matched byte for byte.
Both executables exited normally.

### Shader driver

Rust now creates GL buffers and programs, installs vertex attributes,
submits shader source, retrieves logs, binds uniform blocks and deletes
the GL names. The C++ driver interface is only compiled for native
test recorders. Uniform size and field offsets are checked at compile
time in Rust.

Thirteen Rust shader and uniform checks and all five native shader
fixtures passed. These include compiler rejection, link failure,
missing blocks, cached locations and cleanup. The Linux retail game
rendered a byte-identical song selection PNG through the new driver
and exited normally. Both Linux and MinGW compiled the extended
libepoxy accessor list.

### Drawing and texture transfers

Rust now uploads uniform blocks and vertex arrays, draws ranges
of glyphs and sprites, sets blend and depth state, and owns texture names,
samplers, mipmaps, and image transfers. Each upload borrows the validated
raster along with the transfer plan. The C++ GL adapters are gone.

Twenty-four focused Rust checks and 33 native shader, queue and launch
checks passed. Both Linux configurations linked. The stationary song
screen PNG matched the earlier C++ renderer byte for byte. A generated
642 by 360 H.264 AVI with reordered frames showed all seven test bars in
song preview and vocal gameplay. The game exited normally.

### Live PortAudio streams

Rust now opens each stream, publishes its callback before priming, aborts
all streams before closing any and releases each callback after close.
An open handle stays owned across a failed start. cmake/portaudio.c lends
the untyped device buffers as safer-ffi slices, finishing the input borrow
before initializing output. Only scripted discovery and device fixtures
use CXX. The replay generator still paces null output at the device rate.

Five Rust stream and playback checks and 11 native setup and launch cases
passed. A separate buffer check covered zero frames, mono capture, stereo
output, overlapping buffers and overflow. Linux and MinGW compiled the
adapter. Both Linux games opened the same PulseAudio input and output and
exited normally. After aligning the two monitor captures, 325,120 consecutive
stereo frames of vocal gameplay matched bit for bit at 48 kHz.

### Webcam device selection and MPEG recording

Rust registers libavdevice once, selects the requested DirectShow video
source and owns the MPEG-1 recorder. The recorder opens the output, sets
the encoder time base and GOP length, converts BGR to YUV420P, rescales
timestamps and drains delayed packets before closing. cmake/av.c accesses
fields whose offsets depend on the target FFmpeg headers. The camera
uses the same decoder as other video sources.

Two Rust capture checks and five native camera tests passed. The old
and new writers produced byte-identical MPEG files from the same 12
frames at both 25 and 30000/1001 fps. Linux linked the game and test
host. MinGW compiled the FFmpeg field accessors and the Windows Rust
target compiled the camera and recorder modules in isolation. No
hardware camera was available.

### Decoder and converters

The production FFmpeg decoder now lives in src/av/decoder.rs and its
audio and video modules. Rust owns input, stream selection, gain tags,
packet and frame lifetimes, seeks, resampling, pixel conversion and the
interrupt callback. cmake/av.c reads fields using the installed C headers.
The build selects channel masks or AVChannelLayout from libavutil.
testing/codec.hh provides only scripted faults. Real files in those
same tests open through the Rust decoder.

Twenty Rust reader and timeline checks and 38 native decoder and camera
cases passed. The two-rate AAC fixture matched all 33,000 floats against
the C++ driver. For the reordered AVI, both passes of 25 pictures matched
all 464,000 bytes including padding. Both MPEG camera outputs still
matched. The Linux retail game showed the same seven color bars in
preview and vocal gameplay and exited normally. Both Linux and MinGW
compiled the C field accessors.

### Retail link and desktop diagnostics

On the standard 64-bit Linux build, the game now links with the C linker
and has no direct C++ runtime dependency. The game uses plain Rust records
from the same declarations as the native fixtures. crates/shared-types
retains the declared integer discriminants, unknown values and C layout
without generating exported C++ callbacks. The original CXX diagnostics
and console bridge moved to testing. Rust panics reach the desktop fatal
dialog with their original text. Rust now sets the macOS bundle environment
through GLib and initializes the Windows CRT. The two GPU preferences are
exported from Rust via graphics.def.

Five Rust launch and platform cases and two native launch cases passed.
The Linux retail song selection screenshot matched byte for byte and
the application exited normally. The Rust renderer for pre-2.52 librsvg
passed the intrinsic-size, viewBox, alpha and malformed-file checks using
the compatibility entry points on the installed library.

Cargo still includes CXX as a build dependency. The toolchain probes
select compatible sort, shuffle and hash behavior. MSVC paths and a few
standard library variants still have native fallback implementations.

### Windows retail executable

The Windows 11 x64 package reports a89a7041a with the graphics.def linker
fix. MinGW needs the definition file on the executable link line to retain
the AMD and NVIDIA exports. Both are present. The executable no longer
imports libstdc++ directly. Third-party DLLs still use their own runtimes.
Wine 10 in Windows 11 mode opened the menu, rotated the old log unchanged,
displayed the generated H.264 color bars in preview and vocal gameplay
and exited normally. All 698 installed files matched the new ZIP and
the project-root folder.

### Optional native compatibility tools

The retail CMake configuration selects its Cargo features explicitly.
Standard 64-bit little-endian Linux and MinGW packages use the Rust
implementations of GNU ordering (GCC 11 and newer). macOS uses the
libc++ 18 ordering with the default stable ABI. The native-compat feature
probes other standard libraries and enables the comparison fixtures for
Cargo tests. Use cargo test --features native-compat or --all-features to include
these checks. The native-tests feature adds scripted C++ hosts. A standalone Cargo
test build now correctly falls through to the missing desktop decoder
diagnostic when no scripted reader exists.

With CXX set to a nonexistent path, the Linux release game linked,
reported its version, and four focused Rust cases passed. The full game
Cargo dependency tree had no cxx, cxx-build or link-cplusplus. Six native
ordering and encoding comparisons, four all-feature Cargo cases, eleven
launch fixtures and nine device setup fixtures passed.

### Isolating the native test host

Building performous in a tree with GoogleTest now uses the same Rust
game features as the release build. CMake saves each archive before
Cargo switches features. Only performous_test uses the scripted
interfaces. The duplicate desktop codec, camera and audio hosts and
C++ termination hook are gone. The exception inspection fixture remains.

The Linux test-enabled game linked with the C linker and reported its
version without CXX symbols or a direct libstdc++ dependency. A second
build found no work to do. All 22 selected native launch, device and
decoder cases and five all-feature Cargo cases passed. Automatic test
detection configured Linux without a C++ compiler. The MinGW release
configuration also selected the C linker with CXX unavailable.

### MSVC song folders

The folder picker and stable folder ordering now use Rust on MSVC.
The original spelling of a UNC server or device prefix participates
in the comparison. The parent of a single filename below the root keeps
the full root separator run. MinGW retains its separate drive rules.

Six focused Rust path cases passed. A temporary Linux harness used
16-bit characters for the [Microsoft STL filesystem algorithms](https://github.com/microsoft/STL/blob/main/stl/inc/filesystem).
All parents and the full stable ordering matched for 21,109 generated
paths with drive-relative names, UNC servers, device prefixes, repeated
separators and Unicode. This comparison did not run the MSVC executable.

### Windows filesystem conversions

The MSVC path from configuration bytes to song and log filenames now
uses the current CRT code page and Win32 conversion APIs from Rust.
The UTF-8 path validates without replacement. Other code pages reject
substitution and retry without strict flags only for unsupported flags,
following the [Microsoft filesystem conversion routines](https://github.com/microsoft/STL/blob/main/stl/src/filesystem.cpp).
Only scripted diagnostics include testing/logplatform.hh.

Four focused tests cross-compiled for Windows GNU and ran under Wine with
the UCRT. They covered embedded NULs, invalid UTF-8, Windows-1252, best-fit
substitution, unmapped characters and the current code page. Both Linux
startup and exception-message fixtures passed. MSVC itself remains untested.

### MSVC audio and MIDI order

64-bit MSVC builds now use Rust for track mixing, effect reload order,
microphone columns and MIDI port priority. The implementation uses
[Microsoft STL key hashing](https://github.com/microsoft/STL/blob/main/stl/inc/type_traits)
and its [container traversal and growth rules](https://github.com/microsoft/STL/blob/main/stl/inc/xhash).
Ten focused cases passed, including MSVC ordering examples and GNU
comparisons with the linked C++ containers. The same comparison tests
remain enabled on MSVC for native verification.

### MSVC playlist and artwork shuffle

Rust now handles both MSVC shuffle distributions for the same MT19937
seed. A temporary C++ driver using the [17.14 adapter](https://github.com/microsoft/STL/blob/vs-2022-17.14/stl/inc/algorithm)
and the [newer adapter](https://github.com/microsoft/STL/blob/main/stl/inc/algorithm)
provided expected permutations and draws across the 32-bit boundary.
The [toolset changelog](https://github.com/microsoft/STL/wiki/Changelog)
dates the change to 14.51. Five shuffle checks passed, including the
existing GNU reference comparisons.

### MSVC tie ordering and release build

The Rust sorter mirrors the [Microsoft median and partition rules](https://github.com/microsoft/STL/blob/vs-2022-17.14/stl/inc/algorithm)
for dance notes and artist export. A temporary C++ comparator used the
STL sample and partition functions on Linux. All 1,768 index permutations
matched across repeated keys, ordered, reversed and random inputs through
65,536 items. Nine focused ordering and folder checks passed.

MSVC now follows the C and Rust release build path. A C preprocessor
probe chooses the shuffle rule from the toolset version. With CXX
unavailable, Cargo checked the core for both Windows targets and both
macOS architectures. The MSVC check used the GNU preprocessor with the
19.51 macro to select the newer distribution. Native MSVC linking and
Apple SDK game builds remain unverified.

### Default Cargo build and fixture headers

Cargo's default feature set now builds the Rust library without CXX.
Use native-compat to run the standard library comparisons or native-tests
for scripted hosts. All-feature builds keep both. CMake generates the
test configuration header only for the test executable. The last game
header consumers have moved into testing and cmake/compat. The disabled
translation key list in game/translation_keys.h is gettext input only.

With CXX unavailable, four default Cargo integration tests passed for
asset paths, folder ordering and device enumeration. Seven all-feature
Cargo checks and 22 native launch, device and decoder cases passed after
the header move. The replay generator patch still applies.

### macOS build helper

The macOS bundler accepts a C-only compiler setup for a game build.
Explicit native tests still require a C++ compiler. With --no-regenerate
the bundler keeps the configured build directory and skips compiler
checks and CMake generation. Seven command-generation cases passed in
a Linux harness that captured the requested CMake arguments.

### Earlier GNU shuffle rules

GCC 7 through 10 desktop builds now use the Rust equal-interval draw
for playlists and artwork. A standalone C++ driver using the
[GCC 10 distribution](https://github.com/gcc-mirror/gcc/blob/releases/gcc-10.5.0/libstdc%2B%2B-v3/include/bits/uniform_int_dist.h)
and [shuffle](https://github.com/gcc-mirror/gcc/blob/releases/gcc-10.5.0/libstdc%2B%2B-v3/include/bits/stl_algo.h)
matched all 30 permutations through 65,537 items and 18 range draws.
Six focused Rust checks passed, including modern GNU comparisons.

### Earlier libc++ tie ordering

Rust now handles the [libc++ 16 partition rules](https://github.com/llvm/llvm-project/blob/llvmorg-16.0.6/libcxx/include/__algorithm/sort.h)
and selects the existing newer implementation starting with [libc++ 17](https://github.com/llvm/llvm-project/blob/llvmorg-17.0.6/libcxx/include/__algorithm/sort.h).
For macOS, CMake reads the version if the selected toolchain supplies
the header. With a C-only SDK the compiler version supplies the default.
Neither path compiles a C++ probe in a standard game build.

Linux test drivers compiled against libc++ 16.0.1 and 17.0.0 each
matched all 4,168 permutations. Four CMake toolchain selection cases
and four focused Cargo sort checks passed.

### Windows release without a C++ compiler

The Windows 11 x64 portable directory and ZIP now report 10d08a80c.
CMake and Cargo built the release with CXX set to a nonexistent path.
Performous.exe exports both GPU preferences and has no direct libstdc++
import. Third-party DLLs can still have their own runtime dependencies.
All 698 files in the ZIP and installed directory matched the staging
tree. Wine 10 in Windows 11 mode preserved the rotated log byte for
byte, loaded the bundled fonts and switched to Fontconfig. Both song
selection and vocal gameplay showed the seven bars of a generated H.264
AVI before a normal exit. Windows hardware was unavailable.

### Scripted and live driver checks

A standalone Cargo native-tests build now skips PortAudio's callback
adapter and hardware stream handles. The callback and buffer parameter
tests still run. Decoder conversion rejects a mismatched driver only
when live and scripted drivers coexist. PortMidi selection checks now
compare each opened ID to its handle as well as the attempted IDs.

The all-target, all-feature Clippy check and cargo fmt --check passed.
Cargo separately reports that the Rust data macro dependency is unused
when the CXX reference bridges supply those types. Clippy also passed
with the CMake desktop flags for camera, MIDI and webserver enabled
and CXX pointing to a missing executable. Standalone Cargo
with desktop features but no CMake entry point reports unused code.
The focused checks passed for 24 Rust units, five integrations, 22
native startup, device and decoder cases, and three additional audio
conversion cases including a live stereo to mono to stereo switch.

### Windows Clang toolchain behavior

[MSYS2 CLANG64](https://www.msys2.org/docs/environments/) uses libc++.
CMake now selects its ordering, Unix-epoch file timestamps and path
rules even when Cargo uses x86_64-pc-windows-gnu. MINGW64 and UCRT64
retain the GNU behavior. Standalone Cargo can set PERFORMOUS_LIBCXX=1.
The selected implementation handles server roots in the folder browser,
diagnostics and chart media. The GNU implementation prepends the current
drive to a double separator, which was incorrect for CLANG64.

A Linux driver using LLVM's Windows [path parser](https://github.com/llvm/llvm-project/blob/main/libcxx/src/filesystem/path_parser.h),
[parent and compare operations](https://github.com/llvm/llvm-project/blob/main/libcxx/src/filesystem/path.cpp)
and [path append](https://github.com/llvm/llvm-project/blob/main/libcxx/include/__filesystem/path.h)
matched all 21,109 folder parents, their sorted order and 15,330 chart
media combinations using the original game/fs.hh helper. The MSVC
folder comparison still matched. Nine CMake selection cases passed.
Wine ran 12 focused Windows Rust tests with each set of rules, using
the MinGW cross compiler with CXX disabled. Both macOS core targets
passed cargo check and Linux linked the game through the C compiler.
A native CLANG64 desktop run remains outstanding.

### Windows cross-build dependencies

The game lock contains 129 packages. G++ and GoogleTest moved to the
optional comparison lock. The old JSON source is unused in both builds.
The installer reuses a complete comparison SDK for subsequent game builds.
The runtime libstdc++ DLL remains available to third-party DLLs.

The package selections matched the original pins after those exclusions.
Three cache reuse checks passed. CMake generated the game without a C++
compiler or GoogleTest and generated the test target with both installed.
With the smaller SDK, the C compiler built Aubio and all three adapters,
then linked the existing Windows Rust archive and entry object with
both GPU preference exports. No new portable package was produced.

### GNU 32-bit song mixing

The Rust mixer now selects the 32-bit GNU string bucket rules for
little-endian 32-bit Linux. This determines the order of microphone
columns, stems and effect additions. The 64-bit table growth limits
remain available without overflowing a 32-bit usize. The reference
implements [GNU string buckets](https://github.com/gcc-mirror/gcc/blob/releases/gcc-15.2.0/libstdc%2B%2B-v3/libsupc%2B%2B/hash_bytes.cc).

Under qemu-i386 a regression case passed without CXX and the resulting
Rust test executable had no C++ dependency. Eight checks against the
32-bit GNU comparison library passed, including effect sums, stem order,
MIDI priority, dance steps and playlist shuffling. Seven focused 64-bit
checks and eight CMake target selection cases passed. The i686 exercise
covered the core only. It did not link a 32-bit SDL desktop.

### Optional comparison environment

With BUILD_TESTS=AUTO, CMake now checks for GoogleMock as well as
GoogleTest before probing for a C++ compiler. The test executable
already has its own main. It no longer links gtest_main. The original
AUTO configuration failed to generate a game build with a partial
GoogleTest installation. The same setup now generates the game and
reports the missing test dependency. BUILD_TESTS=ON rejects that setup.
AUTO also selected the game with CXX unavailable and included the
native tests with all tools available. Three CTest cases passed for
version reporting, missing media and unavailable startup logs.

The i686 desktop Rust modules passed cargo check with CXX disabled,
using the local development headers and 32-bit Aubio bindings. The
64-bit Linux game linked again with the C compiler. Its version was
1.3.1-1330-g39b99bd97. Documentation links and shell syntax were
checked locally. The package lists were not installed on each platform.

### GNU MinGW i686

CMake selects the MinGW Rust target and compiler variables from the
target word size. The i686 game uses the 32-bit GNU mixer order above.
Pre-14 MinGW headers targeting MSVCRT need two C accessors for the
timezone and daylight bias macros. Linking previously failed on missing
_get_timezone and _get_dstbias. UCRT and newer MinGW use the CRT getters.

The Windows i686 Rust core test executable linked without C++ and used
the expected MSVCRT imports. The Rust desktop modules passed cargo check
using cross headers. The local Wine installation only runs x64. There,
the old macro and new getter paths agreed across 2,400 timezone samples
and five date and ordering checks passed. CMake passed ten ABI cases and
both MinGW target selection checks. Three installer fixtures covered
native SDL2 and SDL2-compat with and without its required SDL3.dll.
The MXE package list now includes the font, ICU and audio dependencies.
The complete MXE toolchain and 32-bit desktop package remain untested.

### 32-bit MSVC and libc++ audio ordering

The 32-bit desktop no longer needs a C++ library to determine the order
of stems, microphone columns, effects or MIDI ports. MSVC uses the target
word size for both names and port IDs. The 32-bit libc++ name calculation
shares the GNU byte loop with a different initial value.

Under qemu-i386 three new checks reproduced the differences before the
change, including the relative order of bass and drums. The corrected
Rust functions matched 4,130 inputs each against the original routines
from [Microsoft STL](https://github.com/microsoft/STL/blob/vs-2022-17.14/stl/inc/type_traits)
and [LLVM libc++](https://github.com/llvm/llvm-project/blob/llvmorg-17.0.6/libcxx/include/__functional/hash.h)
compiled into a local 32-bit driver. Six Rust checks passed without CXX.
Twelve focused tests passed on each of i686 and x86_64 Linux with the
GNU comparison library. Twelve CMake ABI cases passed. The i686 MSVC
desktop passed cargo check using MinGW for header preprocessing and a
simulated compiler version. This check did not use the Visual Studio
linker or execute an MSVC build.

### Calendar width on Windows

The MinGW probe now detects the actual time_t width used for the score
list and log timestamps. On i686 the UCRT headers selected eight bytes
while Rust libc selected four. The old conversion would truncate dates
past January 2038 on that combination. The UTC date range and both CRT
entry points now follow the same width.

The i686 MinGW test program linked with the 32-bit calendar functions
by default and the 64-bit functions with _TIME_BITS=64. The desktop
modules passed cargo check with UCRT headers selected. Five score date
cases passed both on i686 Linux under qemu-i386 and on Windows x64 under
Wine. Six date and calendar cases passed on x86_64 Linux. Both macOS
Rust desktop targets passed cargo check with CXX disabled. This used
Linux headers to preprocess media and ICU constants, so Apple SDK
linking, packaging and execution still require a Mac.

### Translation extraction

Poedit can now use its C extractor for game/translation_keys.h. The
file is translation data only. The previous list omitted all 18 language
names, two playlist hints and the unassigned audio label. A language
test failed on Auto before the repair and all four language tests passed
afterwards with CXX disabled. GNU xgettext 0.23.2 extracted all 258 IDs
from the original game at d7ed6e21 with identical format flags, plus the
two existing Rust entries for Instrumental and No audio devices found!
This preserves catalog updates without changing the shipped translations.
