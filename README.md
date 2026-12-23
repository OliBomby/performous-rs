![alt text](https://performous.org/imgs/title.png "Performous")

# Performous

[![Build Status](https://github.com/performous/performous/actions/workflows/build_and_release.yml/badge.svg?branch=master)](https://github.com/performous/performous/actions?query=branch%3Amaster+workflow%3A%22Build+and+Release+Performous%22+is%3Asuccess)

An open-source karaoke, band and dancing game where one or more players perform a song and the game scores their performances. Supports songs in UltraStar, Frets on Fire and StepMania formats. Microphones and instruments from SingStar, Guitar Hero and Rock Band as well as some dance pads are autodetected.

[Manual](docs/man/performous.h2m)

Website at https://performous.org/ << If you can't reach it try the mirror https://performous.asgardsings.nl  
Wiki at https://github.com/performous/performous/wiki  
Discord at https://discord.gg/NS3m3ad

## Build from source

### Windows 11 x64

From PowerShell on Windows or a shell on x86-64 Linux, use a working Rust
1.88+ toolchain installed with rustup and run

```sh
cargo dist windows
```

The first build downloads and caches the compiler and libraries. On Linux,
you also need curl, dpkg-deb and pkg-config. Start `Performous.exe` from
`target/dist/windows`. Keep the whole directory together.
With NSIS installed, `cargo dist windows --installer` also builds an installer.
See the [Windows build guide](.github/CONTRIBUTING.md#windows) for details.

### Linux and macOS

Install [the desktop dependencies](.github/CONTRIBUTING.md) and Rust 1.88 or later.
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

# Pre-compiled builds
Performous runs on Windows, macOS and Linux.

- Latest Performous Release: https://github.com/performous/performous/releases/latest
- Development builds from pushes to `master`: https://nightly.link/performous/performous/workflows/build_and_release/master?preview

MacOS users may need to launch Performous from the Terminal to get microphones working. Be sure to launch `Performous.app/Contents/MacOS/Performous` not just the .app itself.
