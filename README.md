![Performous](https://performous.org/imgs/title.png)

# Performous (Rust Edition)

[![Rust checks](https://github.com/OliBomby/performous-rs/actions/workflows/rust.yml/badge.svg?branch=rust-rewrite-2)](https://github.com/OliBomby/performous-rs/actions/workflows/rust.yml)

Performous-rs is an independent Rust rewrite of [Performous](https://github.com/performous/performous),
an open-source karaoke, band and dance game. The game and executable keep the
Performous name. Run `performous --version` to identify a Rust build by its
`(Rust)` suffix.

Performous supports UltraStar, Frets on Fire and StepMania songs. It detects
microphones and instruments from SingStar, Guitar Hero and Rock Band, as well
as some dance pads.

[Manual](docs/man/performous.h2m) ·
[Report a Rust port issue](https://github.com/OliBomby/performous-rs/issues) ·
[Original Performous website](https://performous.org/) ·
[Upstream wiki](https://github.com/performous/performous/wiki) ·
[Performous Discord](https://discord.gg/NS3m3ad)

## Create an off-vocal version

Highlight a song in the browser or start singing, then press **Ctrl+Shift+B**
to remove vocals from the full backing track. Press it again on the same
song to check progress. When the file is ready, use **Ctrl+B** on the
singing screen to switch mixes without restarting. For example, `song.mp3`
gets a sibling `song.off-vocal.ogg` (stereo Vorbis, about 192 kbps). The
song folder must be writable. Performous never overwrites an existing file.

The new file inherits the original's ReplayGain and R128 tags so the first
switch uses the same gain. If the original is untagged and normalization
is enabled, Performous uses the original's cached loudness or measures it.

Performous reuses matching mixes labeled off-vocal, instrumental, no vocals
or karaoke. For charts with separate vocals, **Ctrl+V** mutes them directly.
One separation runs at a time and can continue after you leave the song.
Closing Performous cancels unfinished work.

The first request that needs separation downloads and verifies
[UVR MDX-Net Inst HQ 3](https://github.com/Anjok07/ultimatevocalremovergui)
by the Ultimate Vocal Remover developers Anjok07 and aufr33, and
[ONNX Runtime](https://onnxruntime.ai/). Allow about 80 MB of downloads on
Windows or 190 MB on Linux and macOS. Subsequent runs use the Performous
cache. Processing is local and requires no Python installation.

Performous tries DirectML on Windows and Core ML on macOS, with CPU
fallback. Linux uses the CPU by default. To use an installed CUDA-enabled
ONNX Runtime, set `ORT_DYLIB_PATH` to the absolute path of its shared
library (version 1.24.2 recommended). Older PCs may take longer than the
song to finish. Some vocals or separation artifacts may remain.

## Build from source

### Windows 11 x64

From PowerShell on Windows or a shell on x86-64 Linux, use a working Rust
1.89+ toolchain installed with rustup and run

```sh
cargo dist windows
```

The first build downloads and caches the compiler and libraries. On Linux,
you also need curl, dpkg-deb and pkg-config. Start `Performous.exe` from
`target/dist/windows`. Keep the whole directory together.
With NSIS installed, `cargo dist windows --installer` also builds an installer.
See the [Windows build guide](.github/CONTRIBUTING.md#windows) for details.

### Linux and macOS

Install [the desktop dependencies](.github/CONTRIBUTING.md) and Rust 1.89 or later.
Run these commands from the project root.

```sh
cargo run --release --locked
cargo test --locked
cargo dist
```

`cargo dist` stages the game, themes, fonts and translations in `target/dist/<platform>`.
On macOS, use `cargo dist macos --dmg` to also create a disk image.
See the [packaging guide](.github/CONTRIBUTING.md#packaging) for macOS bundles
and Linux installation.

## Precompiled builds

Check [Performous-rs releases](https://github.com/OliBomby/performous-rs/releases)
for Windows, macOS and Linux downloads. Until the first release, build from
source or check [packaging runs](https://github.com/OliBomby/performous-rs/actions/workflows/build_and_release.yml)
for development builds.

macOS users may need to launch Performous from the Terminal to get microphones working. Be sure to launch `Performous.app/Contents/MacOS/Performous` not just the .app itself.
