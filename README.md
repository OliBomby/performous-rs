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

## Upgrading from an earlier build

The first scan rebuilds the song index from your charts in `songs-v2.jsonl`.
The old `songs.json` stays in place. Your scores, playlists and XML settings
keep their existing formats.

The score display supports the four date choices in the settings menu and
`%F %T`. Other date patterns fall back to `%c`. Translations can insert a count
with `{}`, `{0}`, `{:d}` or `{0:d}`. Unsupported count directives fall back
to the English message.

The Rust interfaces for the cache, settings, menus and render batches have changed.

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

## Custom device and sorting patterns

Controller XML `device regex` attributes and the `game/midi_input` setting use
[Rust byte regex syntax](https://docs.rs/regex/latest/regex/bytes/index.html).
Matching is case-sensitive by default and works with non-UTF-8 device names.
The `game/sorting_ignore` list accepts literal words and patterns with ASCII
case-insensitive matching. Use noncapturing groups such as `(?:The|A)` to
keep the article and title captures in their usual positions.

When migrating a custom configuration, replace lookaround and backreferences.
For example, the device filter `^Pad(?=1)` can be written as `^Pad1`.
To match two equal digits, replace `([0-9])\1` with
`(?:00|11|22|33|44|55|66|77|88|99)`. Unsupported expressions produce a
configuration error. The bundled controller profiles need no changes.
