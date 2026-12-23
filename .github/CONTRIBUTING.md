# Contributing to Performous-rs

## Building

For Windows builds on either host, skip to [Windows](#windows).
For native Linux and macOS builds, use Rust 1.88 or later, Cargo, pkg-config,
a C compiler and the development packages for the desktop libraries.
Use a matching set of FFmpeg packages.
The web interface ships in the default theme.

### Ubuntu and Debian

```sh
sudo apt install git gcc libc6-dev pkg-config gettext libepoxy-dev libsdl2-dev \
    libcairo2-dev libpango1.0-dev librsvg2-dev libavcodec-dev libavformat-dev \
    libavutil-dev libswscale-dev libswresample-dev libicu-dev libfontconfig1-dev \
    portaudio19-dev libaubio-dev libavdevice-dev libportmidi-dev libwebp-dev
```

### Fedora

```sh
sudo dnf install git gcc pkgconf-pkg-config gettext cairo-devel librsvg2-devel \
    SDL2-devel libepoxy-devel ffmpeg-devel portaudio-devel portmidi-devel \
    libicu-devel fontconfig-devel aubio-devel pango-devel libwebp-devel
```

### macOS

Install the Xcode command line tools. With Homebrew, use

```sh
brew install pkg-config gettext cairo dylibbundler ffmpeg fontconfig icu4c \
    libepoxy librsvg webp pango portaudio portmidi sdl2 aubio
export PKG_CONFIG_PATH="$(brew --prefix icu4c)/lib/pkgconfig:$PKG_CONFIG_PATH"
```

### Windows

Use a working x64 Rust 1.88+ toolchain with rustup, including the host linker
needed to run Cargo programs. On Windows 11, use PowerShell with the system
`curl.exe`. On x86-64 Linux, use curl, dpkg-deb and pkg-config. For example,
on Ubuntu 24.04 install `build-essential curl dpkg pkg-config`.

Run the same command from the checkout on either host.

```sh
cargo dist windows
```

Cargo adds the Rust GNU target if missing, downloads the pinned MinGW tools
and libraries, verifies their SHA-256 checksums, and packages the game.
Copy the whole `target/dist/windows` directory to Windows and start
`Performous.exe`. To choose an empty output directory, use
`cargo dist windows Performous-Windows-11-x64`.

Use `cargo dist windows --setup` to prepare just the SDK and Rust target.
The SDK cache lives under `%LOCALAPPDATA%\performous\windows-x64-deps` on
Windows and `$XDG_CACHE_HOME/performous/windows-x64-deps` (normally
`~/.cache/performous/windows-x64-deps`) on Linux. Override the cache location
with `PERFORMOUS_WINDOWS_DEPS_DIR`. Changes to the relevant lockfiles in
`win32/mingw64` select a new cache directory.

To use your own MinGW installation on Windows, set `MINGW_PREFIX` to its
absolute Windows path. It must include the compiler, pkg-config, gettext and
the desktop libraries including single-precision aubio. Leave it unset for
the automatic setup. The SDK environment applies only to `cargo dist windows`.

### Running and testing

From the checkout, run

```sh
cargo run --locked --release
cargo test --locked --workspace --all-features
cargo check --locked --no-default-features
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
```

When building outside the project tree, set `PERFORMOUS_ROOT` to the checkout
directory so the executable finds its themes. The default features are
`midi`, `webcam` and `webserver`. For example, to omit the server, use
`cargo build --release --no-default-features --features midi,webcam`.
Camera and MIDI hardware support also require libavdevice and PortMidi.
The build reports unavailable optional libraries.

### Finding the code

Start with the [crate overview](../src/lib.rs) or run `cargo doc --no-deps --open`.
For changes that cross modules, these tests cover the handoffs.

| Change | Start here | Focused check |
| --- | --- | --- |
| Screen changes and input dispatch | [Game loop](../src/game/frames.rs) | `cargo test --lib game::` |
| Settings visible during playback | [Typed setters](../src/settings/access.rs) | `cargo test --test settings` |
| Starting, seeking or switching songs | [Audio output](../src/playback/output.rs) | `cargo test --test output` |
| Loudness analysis, cache or tag writing | [Background analysis](../src/playback/loudness.rs) | `cargo test --lib playback::loudness` |
| Scoring or timing | [Recorded performances](../tests/replays/README.md) | `cargo test --lib replays::` |

### Updating the manual

The [Linux packaging script](../docker/build_performous.sh) uses `help2man`
to combine the executable's `--help` and `--version` output with the
[manual text](../docs/man/performous.h2m). Edit the [CLI help](../src/cli.rs)
for command-line options and the manual text for controls and settings.
Check menu names and defaults against the [configuration schema](../data/config/schema.xml).

On Linux with `help2man` and `man` installed, preview the result from the
repository root using the default Cargo target directory.

```sh
cargo build --locked
help2man --no-info --section=6 --include=docs/man/performous.h2m \
    --output=target/performous.6 target/debug/performous
man -l target/performous.6
```

See the [translation guide](../lang/README) for extracting updated menu
labels and help text.

## Packaging

`cargo dist` runs the release build and stages resources and translations
under `target/dist/<platform>`. Use an empty destination directory to avoid
mixing files from different versions. Set `PERFORMOUS_VERSION` to override
the version. Local builds use the exact release tag when present. Otherwise
they use the version in `Cargo.toml` and include the Git revision when available.

- On Linux, run `cargo dist linux target/stage/usr` to stage the executable,
  shared data, desktop launcher and icon under a package prefix. Keep the
  directory layout intact. The game uses the system multimedia libraries.
- On macOS, run `cargo dist macos` to produce `target/dist/macos/Performous.app`.
  Packaging uses dylibbundler and Apple's command line tools to relink, sign
  and launch the app. Use `cargo dist macos --dmg` to also create and verify
  `target/dist/performous-rs-<version>-macos-<arch>.dmg`.
- For a [portable Windows build](#windows), run `cargo dist windows`.
  For an installer, install NSIS 3 and run `cargo dist windows --installer`
  on Windows or Linux. Set `MAKENSIS` to the compiler path if `makensis`
  is outside your PATH. The installer is `target/dist/performous-rs-<version>.exe`.

With a custom staging directory, the installer or disk image goes beside it.
Python is only needed to [regenerate replay fixtures](../tests/replays/README.md).

### GitHub releases

Before the first release, enable **Build and Release Performous** in Actions
and [enable release immutability](https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/establish-provenance-and-integrity/prevent-release-changes)
under **Settings → General → Releases**. GitHub only locks future releases.
The workflow checks the immutable flag after publishing.

To test packaging, run **Build and Release Performous** on the desired branch
with the tag field empty. This runs the checks and builds downloadable packages
without creating a release. Pushes to `master` and release candidate branches
also produce packages. Pull requests run Rust checks and CodeQL only.

Push a tag such as `2.0.0` for a stable release or `2.0.0-rc1` for a
pre-release. Both publish automatically once Rust checks, CodeQL and all
platform builds succeed. The publisher verifies the tagged commit and the
SHA-256 digests of all eight packages and `SHA256SUMS` before publishing.

For an existing tag, run the workflow manually and enter the tag. By default
it leaves a draft for review. Clear the draft option to publish automatically.
The workflow refuses to overwrite an existing release or draft. If an upload
fails, inspect and discard the incomplete draft before retrying. Use a new
version for corrections to a published release.

## How to Write a Good Issue

Search [Performous-rs issues](https://github.com/OliBomby/performous-rs/issues)
before opening a report. Use a short, descriptive title and the appropriate
[issue form](ISSUE_TEMPLATE/).

For bugs, include the output of `performous --version`, your operating system,
steps to reproduce the issue and the expected and actual results. Remove
personal information from logs and settings before sharing them.
For feature requests, describe what you want to do and how the change would help.

For general gameplay questions, ask in the [Performous Discord](https://discord.gg/NS3m3ad).

## How to Write a Good Pull Request

### Title

The title must be short and descriptive. (~60 characters)

### Description

Use the [pull request template](PULL_REQUEST_TEMPLATE.md) to explain the
problem, the change and how you tested it. Link related issues and update
the manual when controls, settings or command-line options change.

### Content

- Make it small.
- Do only one thing.
- Write useful descriptions and titles.
- Avoid re-formatting.
- Make sure the code builds.
- Make sure all tests pass.
- Add tests.
- Address review comments in terms of additional commits.
- Do not amend/squash existing ones unless the PR is trivial.
- If a PR involves changes to third-party dependencies, the commits pertaining to the vendor folder and the manifest/lock file(s) should be committed separated.


Read [10 tips for better pull requests](http://blog.ploeh.dk/2015/01/15/10-tips-for-better-pull-requests/).
