#!/usr/bin/env bash
set -euo pipefail
root=build/debian
bin="$root/usr/lib/kehpt"
mkdir -p "$bin" "$root/DEBIAN" "$root/usr/share/applications" "$root/usr/share/icons/hicolor/1024x1024/apps" build/installers
mkdir -p "$root/usr/bin"
ln -sfn ../lib/kehpt/kehpt "$root/usr/bin/kehpt"
install -m 755 target/release/{kehpt,kehpt-desktop} build/libraw_r.so "$bin/"
# Keep the declared Ubuntu 24.04 baseline even when build images change.
for file in "$bin"/{kehpt,kehpt-desktop,libraw_r.so}; do
  required=$(objdump -T "$file" | sed -nE 's/.*\(GLIBC_([0-9.]+)\).*/\1/p' | sort -Vu | tail -1)
  if [[ -z "$required" ]] || ! dpkg --compare-versions "$required" le 2.39; then
    echo "Unsupported glibc requirement for $file ($required), expected at most 2.39" >&2
    exit 1
  fi
done
cp -R build/notices "$bin/"
for size in 16 24 32 48 64 128 256 512 1024; do
  install -Dm 644 "kehpt-native/assets/app-icon/kehpt-$size.png" "$root/usr/share/icons/hicolor/${size}x${size}/apps/kehpt.png"
done
install -Dm 644 kehpt-native/assets/app-icon/kehpt.svg "$root/usr/share/icons/hicolor/scalable/apps/kehpt.svg"
install -Dm 644 kehpt-native/assets/app-icon/kehpt-symbolic.svg "$root/usr/share/icons/hicolor/symbolic/apps/kehpt-symbolic.svg"
cat > "$root/DEBIAN/control" <<'CONTROL'
Package: kehpt
Version: 0.5.0~rc12-1
Architecture: amd64
Maintainer: Kehpt contributors <a45674567@users.noreply.github.com>
Section: graphics
Priority: optional
Depends: libc6 (>= 2.39), libgcc-s1, libstdc++6, zlib1g, libgl1, libegl1, libx11-6, libxcursor1, libxi6, libxrandr2, libxkbcommon-x11-0, xdg-utils, xdg-desktop-portal
Recommends: xdg-desktop-portal-gtk
Description: Local photography culling, development, proofing and media library
CONTROL
cat > "$root/usr/share/applications/kehpt.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Kehpt
GenericName=Photo Manager
Keywords=Camera;Photos;Culling;RAW;Import;Editor;
Comment=Review, develop and deliver photos
Exec=/usr/lib/kehpt/kehpt-desktop
Icon=kehpt
StartupWMClass=kehpt
Terminal=false
Categories=Graphics;Photography;
DESKTOP
chmod -R a+rX "$root"
chmod 755 "$root/DEBIAN"
deb=build/installers/Kehpt-Linux-amd64.deb
dpkg-deb --root-owner-group --build "$root" "$deb"
dpkg-deb --info "$deb"
dpkg-deb --extract "$deb" build/unpacked
grep -qx 'Icon=kehpt' build/unpacked/usr/share/applications/kehpt.desktop
for size in 16 24 32 48 64 128 256 512 1024; do
  cmp "kehpt-native/assets/app-icon/kehpt-$size.png" "build/unpacked/usr/share/icons/hicolor/${size}x${size}/apps/kehpt.png"
done
cmp kehpt-native/assets/app-icon/kehpt.svg build/unpacked/usr/share/icons/hicolor/scalable/apps/kehpt.svg
cmp kehpt-native/assets/app-icon/kehpt-symbolic.svg build/unpacked/usr/share/icons/hicolor/symbolic/apps/kehpt-symbolic.svg
build/unpacked/usr/bin/kehpt --version
build/unpacked/usr/lib/kehpt/kehpt-desktop --check-install
if [[ -n "${DISPLAY:-}" ]]; then
  build/unpacked/usr/lib/kehpt/kehpt-desktop --test-window
else
  xvfb-run -a build/unpacked/usr/lib/kehpt/kehpt-desktop --test-window
fi
KEHPT_TEST_PACKAGE="$PWD/build/unpacked/usr/lib/kehpt" cargo test --locked --offline --release --workspace --test installed --test workflows -- --include-ignored
KEHPT_TEST_PACKAGE="$PWD/build/unpacked/usr/lib/kehpt" cargo test --locked --offline --release -p kehpt --test scale -- --ignored --nocapture
