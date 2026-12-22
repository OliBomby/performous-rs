#!/usr/bin/env bash
# The Rust checks, CodeQL's build script analysis and AppImage need the same headers.
set -euo pipefail

sudo apt-get update
sudo apt-get install -y --no-install-recommends git gcc libc6-dev pkg-config gettext \
  libepoxy-dev libsdl2-dev libcairo2-dev libpango1.0-dev librsvg2-dev \
  libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev \
  libicu-dev libfontconfig1-dev portaudio19-dev libaubio-dev libavdevice-dev \
  libportmidi-dev libwebp-dev "$@"
