#!/bin/sh
# Makes the application for all Macs, and the disk image that brings it:
# macos.sh VERSION
set -eu
version=$1
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=11.0 CARGO_PROFILE_RELEASE_STRIP=true

for target in aarch64-apple-darwin x86_64-apple-darwin; do
    rustup target add "$target"
    cargo build --locked --release --target "$target"
done

rm -rf target/package && mkdir -p target/package/disk dist
app=target/package/disk/Nigredo.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/nigredo" \
    target/aarch64-apple-darwin/release/nigredo target/x86_64-apple-darwin/release/nigredo

icons=target/package/nigredo.iconset
mkdir -p "$icons"
for size in 16 32 128 256 512; do
    sips -z $size $size packaging/icon.png --out "$icons/icon_${size}x$size.png" >/dev/null
    double=$((size * 2))
    sips -z $double $double packaging/icon.png --out "$icons/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/nigredo.icns"
cp LICENSE "$app/Contents/Resources/LICENSE.txt"
python3 packaging/licences.py aarch64-apple-darwin >"$app/Contents/Resources/THIRD-PARTY.txt"

cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Nigredo</string>
    <key>CFBundleIdentifier</key><string>io.github.sudo-bngz.nigredo</string>
    <key>CFBundleExecutable</key><string>nigredo</string>
    <key>CFBundleIconFile</key><string>nigredo</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>11.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.graphics-design</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSMicrophoneUsageDescription</key>
    <string>Nigredo listens so that sound can move what you draw. Nothing is recorded.</string>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"

# Signed by nobody: Apple silicon runs nothing without a signature at all.
codesign --force --sign - "$app"
codesign --verify --strict "$app"

ln -s /Applications target/package/disk/Applications
hdiutil create -volname Nigredo -srcfolder target/package/disk -ov -format UDZO \
    "dist/nigredo-$version-macos.dmg"
