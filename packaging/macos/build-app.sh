#!/bin/sh
# Packs the Apple silicon and Intel builds into one universal app, then a .dmg (drag to
# Applications) and a .zip of it.
# Usage: packaging/macos/build-app.sh <version> <output name without extension>
# Needs both `cargo build --release --workspace --target aarch64-apple-darwin` and
# `--target x86_64-apple-darwin` done first, and dist/THIRD-PARTY.txt (tools/notices.py).
# macOS only (lipo, iconutil, codesign, hdiutil).
set -eu

version="$1"
out="$2"
work="$(mktemp -d)"
app="$work/Photo Cold Storage.app"
images=app/assets/images
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

for program in PhotoColdStorage pcs-cli; do
  lipo -create -output "$app/Contents/MacOS/$program" \
    "target/aarch64-apple-darwin/release/$program" \
    "target/x86_64-apple-darwin/release/$program"
  strip -x "$app/Contents/MacOS/$program"
done
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
printf 'APPL????' > "$app/Contents/PkgInfo"

# The app icon is drawn inside Apple's icon grid, with the margin and shadow other apps have.
icon() {
  iconset="$work/$2.iconset"
  mkdir "$iconset"
  for entry in $3; do
    sips -z "${entry##*:}" "${entry##*:}" "$images/$1" --out "$iconset/icon_${entry%%:*}.png" >/dev/null
  done
  iconutil -c icns -o "$app/Contents/Resources/$2.icns" "$iconset"
}
small="16x16:16 16x16@2x:32 32x32:32 32x32@2x:64 128x128:128 128x128@2x:256 256x256:256"
icon app-macos.png app "$small 256x256@2x:512 512x512:512 512x512@2x:1024"
icon archive-256.png archive "$small"

cp README.md LICENSE NOTICE dist/THIRD-PARTY.txt "$app/Contents/Resources/"

# Not notarized: an ad-hoc signature, which Apple silicon needs to run the program at all.
codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"

ditto -c -k --keepParent "$app" "$out.zip"

dmg="$work/dmg"
mkdir "$dmg"
cp -R "$app" "$dmg/"
ln -s /Applications "$dmg/Applications"
hdiutil create -volname "Photo Cold Storage" -srcfolder "$dmg" -ov -format UDZO "$out.dmg"
