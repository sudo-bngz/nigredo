#!/bin/sh
# Makes the package for Debian and Ubuntu, and an archive for the others:
# linux.sh VERSION
set -eu
version=$1
cd "$(dirname "$0")/.."
CARGO_PROFILE_RELEASE_STRIP=true cargo build --locked --release

rm -rf target/package && mkdir -p target/package dist
root=target/package/nigredo_$version
usr=$root/usr
install -Dm755 target/release/nigredo "$usr/bin/nigredo"
install -Dm644 packaging/nigredo.desktop "$usr/share/applications/nigredo.desktop"
install -Dm644 packaging/nigredo.xml "$usr/share/mime/packages/nigredo.xml"
install -Dm644 packaging/icon.svg "$usr/share/icons/hicolor/scalable/apps/nigredo.svg"
install -Dm644 LICENSE "$usr/share/doc/nigredo/copyright"
python3 packaging/licences.py x86_64-unknown-linux-gnu >"$usr/share/doc/nigredo/THIRD-PARTY.txt"

# The same tree, to be put anywhere: /usr/local, or ~/.local.
name=nigredo-$version-linux-x86_64
cp -r "$usr" "target/package/$name"
tar -C target/package --owner=0 --group=0 -czf "dist/$name.tar.gz" "$name"

mkdir "$root/DEBIAN"
# The windows and the graphics card are opened by name while it runs, so that no
# tool can find these by itself.
cat >"$root/DEBIAN/control" <<CONTROL
Package: nigredo
Version: $version
Architecture: amd64
Maintainer: sudo-bngz <390582+sudo-bngz@users.noreply.github.com>
Installed-Size: $(du -sk "$usr" | cut -f1)
Section: graphics
Priority: optional
Homepage: https://github.com/sudo-bngz/nigredo
Depends: libc6 (>= 2.35), libgcc-s1, libasound2 | libasound2t64, libgl1, libegl1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxrandr2, libxkbcommon0, libxkbcommon-x11-0
Recommends: ffmpeg, xdg-desktop-portal
Description: Sketching instrument for the shapeless first stage of an idea
 The hand makes a gesture, and the program makes something stranger of it.
 Patches, layers, films with music, and a live view for the stage.
CONTROL
dpkg-deb --root-owner-group --build "$root" "dist/nigredo-$version-linux-amd64.deb"
