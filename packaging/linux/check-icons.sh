#!/usr/bin/env bash
# Compare unpacked launcher resources with the artwork in this checkout.
# Verify live window grouping separately on each target desktop.
set -euo pipefail
root=${2:?expected extracted package root}
art=kehpt-native/assets/app-icon
desktop="$root/usr/share/applications/kehpt.desktop"
icons="$root/usr/share/icons/hicolor"
grep -Fxq 'Icon=kehpt' "$desktop"
grep -Fxq 'StartupWMClass=kehpt' "$desktop"
case "$1" in
  deb)
    grep -Fxq 'Exec=/usr/lib/kehpt/kehpt-desktop' "$desktop"
    ;;
  appimage)
    grep -Fxq 'Exec=AppRun' "$desktop"
    cmp "$desktop" "$root/kehpt.desktop"
    test "$(readlink "$root/.DirIcon")" = kehpt.png
    cmp "$art/kehpt-256.png" "$root/kehpt.png"
    ;;
  *) echo "Expected deb or appimage" >&2; exit 2 ;;
esac
for size in 16 24 32 48 64 128 256 512 1024; do
  cmp "$art/kehpt-$size.png" "$icons/${size}x${size}/apps/kehpt.png"
done
cmp "$art/kehpt.svg" "$icons/scalable/apps/kehpt.svg"
cmp "$art/kehpt-symbolic.svg" "$icons/symbolic/apps/kehpt-symbolic.svg"
