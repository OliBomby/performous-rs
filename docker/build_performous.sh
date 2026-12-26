#!/bin/bash
set -euo pipefail

version=${PERFORMOUS_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
export PERFORMOUS_VERSION="$version"
# Debian and RPM sort ~dev before ~rc1 and both before the stable version.
package_version=${version/-dev/~dev}
package_version=${package_version/-rc/~rc}
stage=$(mktemp -d)
cargo dist linux "$stage/usr"
mkdir -p "$stage/usr/share/man/man6"
help2man --no-info --section=6 --include=docs/man/performous.h2m \
    --output="$stage/usr/share/man/man6/performous.6" "$stage/usr/bin/performous"
mkdir -p target/packages
if command -v dpkg-deb >/dev/null; then
    arch=$(dpkg --print-architecture)
    mkdir -p "$stage/DEBIAN" "$stage/debian"
    touch "$stage/debian/control"
    depends=$(cd "$stage" && dpkg-shlibdeps -O usr/bin/performous)
    unlink "$stage/debian/control"
    rmdir "$stage/debian"
    cat > "$stage/DEBIAN/control" <<CONTROL
Package: performous
Version: $package_version
Architecture: $arch
Maintainer: The Performous Team <performous-devel@lists.sourceforge.net>
Section: games
Priority: optional
Depends: ${depends#shlibs:Depends=}
Description: Karaoke, band and dance game
CONTROL
    dpkg-deb --build --root-owner-group "$stage" target/packages/performous.deb
else
    cat > "$stage/performous.spec" <<SPEC
Name: performous
Version: ${package_version//-/.}
Release: 1
Summary: Karaoke, band and dance game
License: GPL-2.0-or-later
URL: https://github.com/OliBomby/performous-rs

%description
Sing, play instruments and dance to your favorite songs.

%install
cp -a "$stage/usr" "%{buildroot}/"

%files
/usr/bin/performous
/usr/share/applications/performous.desktop
/usr/share/icons/hicolor/scalable/apps/performous.svg
/usr/share/locale/*/LC_MESSAGES/Performous.mo
/usr/share/games/performous
/usr/share/man/man6/performous.6*
SPEC
    rpmbuild -bb --define "_rpmdir $PWD/target/packages" --define "debug_package %{nil}" "$stage/performous.spec"
fi
