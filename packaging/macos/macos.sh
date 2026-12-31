#!/usr/bin/env bash
set -euo pipefail
app=build/disk/Kehpt.app
contents="$app/Contents"
resources="$contents/Resources"
iconset=build/Kehpt.iconset
mkdir -p "$contents"/{MacOS,Frameworks,Resources} "$iconset" build/installers
cp target/release/{kehpt,kehpt-desktop} "$contents/MacOS/"
cp build/libraw_r.dylib "$contents/Frameworks/"
cp -R build/notices "$resources/"
cargo test --offline --locked --release -p kehpt-desktop --example mac_icon
cargo run --offline --locked --release -p kehpt-desktop --example mac_icon -- "$iconset" "$resources"
iconutil -c icns "$iconset" -o "$resources/Kehpt.icns"
cp packaging/macos/Info.plist "$contents/"
plutil -lint "$contents/Info.plist"
for code in "$contents/Frameworks/libraw_r.dylib" "$contents/MacOS/kehpt" "$app"; do
  codesign --force --sign - "$code"
done
codesign --verify --deep --strict --verbose "$app"
ln -s /Applications build/disk/Applications
dmg="build/installers/Kehpt-macOS-$(uname -m).dmg"
hdiutil create -volname Kehpt -srcfolder build/disk -format UDZO -ov "$dmg"
bash packaging/macos/verify-dmg.sh "$dmg"
mount=$(mktemp -d)
hdiutil attach -readonly -nobrowse -mountpoint "$mount" "$dmg"
trap 'hdiutil detach "$mount"' EXIT
test -L "$mount/Applications"
for asset in KehptMenuTemplate.png KehptMenuTemplate@2x.png; do
  cmp "$resources/$asset" "$mount/Kehpt.app/Contents/Resources/$asset"
done
cmp "$resources/Kehpt.icns" "$mount/Kehpt.app/Contents/Resources/Kehpt.icns"
test "$(plutil -extract CFBundleIconFile raw "$mount/Kehpt.app/Contents/Info.plist")" = Kehpt.icns
codesign --verify --deep --strict "$mount/Kehpt.app"
"$mount/Kehpt.app/Contents/MacOS/kehpt-desktop" --test-window
KEHPT_TEST_PACKAGE="$mount/Kehpt.app/Contents/MacOS" cargo test --locked --offline --release --workspace --test installed --test workflows -- --include-ignored
