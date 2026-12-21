#!/bin/sh -e
here="$(pwd)"
MXE_PREFIX="$here/mxe"
MXE_TARGET=i686-w64-mingw32.shared
mkdir -p build
mkdir -p stage
cd build
cmake ../../.. -DPKG_CONFIG_EXECUTABLE="$MXE_PREFIX/usr/bin/$MXE_TARGET-pkg-config" \
  -DCMAKE_TOOLCHAIN_FILE="$MXE_PREFIX/usr/$MXE_TARGET/share/cmake/mxe-conf.cmake" \
  -DCPACK_MINGW_SYSTEM_PREFIX="$MXE_PREFIX/usr/$MXE_TARGET" \
  -DBUILD_TESTS=OFF -DENABLE_WEBCAM=OFF -DCMAKE_INSTALL_PREFIX="$here/stage"
make install
