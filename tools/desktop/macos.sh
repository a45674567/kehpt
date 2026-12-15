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
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" tools/desktop/icon.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
  double=$((size*2))
  sips -z "$double" "$double" tools/desktop/icon.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$resources/Kehpt.icns"
cp tools/desktop/Info.plist "$contents/"
plutil -lint "$contents/Info.plist"
for code in "$contents/Frameworks/libraw_r.dylib" "$contents/MacOS/kehpt" "$app"; do
  codesign --force --sign - "$code"
done
codesign --verify --deep --strict --verbose "$app"
ln -s /Applications build/disk/Applications
dmg="build/installers/Kehpt-macOS-$(uname -m).dmg"
hdiutil create -volname Kehpt -srcfolder build/disk -format UDZO -ov "$dmg"
bash tools/desktop/verify-dmg.sh "$dmg"
mount=$(mktemp -d)
hdiutil attach -readonly -nobrowse -mountpoint "$mount" "$dmg"
trap 'hdiutil detach "$mount"' EXIT
test -L "$mount/Applications"
cmp "$resources/Kehpt.icns" "$mount/Kehpt.app/Contents/Resources/Kehpt.icns"
test "$(plutil -extract CFBundleIconFile raw "$mount/Kehpt.app/Contents/Info.plist")" = Kehpt.icns
codesign --verify --deep --strict "$mount/Kehpt.app"
"$mount/Kehpt.app/Contents/MacOS/kehpt-desktop" --test-window
KEHPT_TEST_PACKAGE="$mount/Kehpt.app/Contents/MacOS" cargo test --locked --offline --release --workspace --test installed --test workflows -- --include-ignored
