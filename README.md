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

## Webserver QR code

Enable **Webserver access** in the game settings. With **All connections**,
the main menu shows a QR code for the detected address and listening port
alongside the webserver notice.

To advertise an event address, close Performous and add this entry inside
`<performous>` in your `config.xml` (usually `~/.config/performous/config.xml`
on Linux). Replace the example with the full URL guests should open.

```xml
<entry name="game/webserver_url" type="string">
  <stringvalue>https://karaoke.example.org</stringvalue>
</entry>
```

The override changes the displayed address and QR code only. It also works
with **Localhost** access when a reverse proxy forwards requests to Performous.
Remove the entry to restore automatic detection.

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

## Precompiled builds

Check [Performous-rs releases](https://github.com/OliBomby/performous-rs/releases)
for Windows, macOS and Linux downloads. Until the first release, build from
source or check [packaging runs](https://github.com/OliBomby/performous-rs/actions/workflows/build_and_release.yml)
for development builds.

macOS users may need to launch Performous from the Terminal to get microphones working. Be sure to launch `Performous.app/Contents/MacOS/Performous` not just the .app itself.
