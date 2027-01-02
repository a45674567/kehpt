#!/usr/bin/env bash
# Reuse the exact tested Linux binaries, LibRaw, artwork and notices.
set -euo pipefail
umask 022
deb=${1:-build/installers/Kehpt-Linux-amd64.deb}
out=${2:-build/installers}
test "$(dpkg-deb -f "$deb" Package)" = kehpt
test "$(dpkg-deb -f "$deb" Architecture)" = amd64
mkdir -p "$out"
work=$(mktemp -d "$out/.appimage.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
dir="$work/Kehpt.AppDir"
dpkg-deb -x "$deb" "$dir"
bin="$dir/usr/lib/kehpt"
test -x "$bin/kehpt"
test -x "$bin/kehpt-desktop"
test -s "$bin/libraw_r.so"
test -s "$bin/notices/LICENSE"

# The launcher must work from a read-only mount or an extracted directory.
# Preserve the caller's working directory for relative paths and CLI exports.
cat > "$dir/AppRun" <<'LAUNCH'
#!/bin/sh
set -eu
bin=${0%/*}/usr/lib/kehpt
if [ "${1:-}" = --cli ]; then
    shift
    exec "$bin/kehpt" "$@"
fi
exec "$bin/kehpt-desktop" "$@"
LAUNCH
chmod 755 "$dir/AppRun"
desktop="$dir/usr/share/applications/kehpt.desktop"
sed -i 's|^Exec=.*|Exec=AppRun|' "$desktop"
cp "$desktop" "$dir/kehpt.desktop"
cp "$dir/usr/share/icons/hicolor/256x256/apps/kehpt.png" "$dir/kehpt.png"
ln -s kehpt.png "$dir/.DirIcon"

# Upstream replaces its continuous runtime on each build. Keep using the
# reviewed ELF prefix of the RC 7 AppImage, pinned to the upstream digest.
revision=fedfad51acc2860b2916a1eef32ba4a500ff31ef
fetch() {
  local url=$1 expected=$2 dest=$3
  shift 3
  curl -fsSL --retry 3 --proto '=https' --proto-redir '=https' "$@" "$url" -o "$dest"
  echo "$expected  $dest" | sha256sum --check
}
fetch https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.7/Kehpt-Linux-x86_64.AppImage \
  617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46 "$work/runtime" --range 0-944631
fetch "https://raw.githubusercontent.com/AppImage/type2-runtime/$revision/LICENSE" \
  aa154fc9070614bbe7921f89db11efd1dba7a1f3a41685958110e2230f9c0ca1 "$bin/notices/AppImage-LICENSE"
printf 'Runtime source and build instructions\nhttps://github.com/AppImage/type2-runtime/tree/%s\n' \
  "$revision" > "$bin/notices/AppImage-source.txt"

# The runtime obtains the SquashFS offset from the end of its ELF sections.
epoch=$(stat -c %Y "$bin/kehpt")
env -u SOURCE_DATE_EPOCH mksquashfs "$dir" "$work/root.squashfs" \
  -noappend -all-root -no-xattrs -no-progress -processors 2 -comp zstd \
  -mkfs-time "$epoch" -all-time "$epoch"
image="$work/Kehpt-Linux-x86_64.AppImage"
cat "$work/runtime" "$work/root.squashfs" > "$image"
chmod 755 "$image"
test "$("$image" --appimage-offset)" = "$(stat -c %s "$work/runtime")"
# Check what desktop integrators actually extract from the finished image.
(
  cd "$work"
  for entry in kehpt.desktop kehpt.png .DirIcon usr/share/applications/kehpt.desktop 'usr/share/icons/*'; do
    ./Kehpt-Linux-x86_64.AppImage --appimage-extract "$entry"
  done
)
bash packaging/linux/check-icons.sh appimage "$work/squashfs-root"
"$image" --appimage-extract-and-run --check-install
test "$("$image" --appimage-extract-and-run --cli --version)" = "$("$bin/kehpt" --version)"
mv "$image" "$out/"
sha256sum "$out/Kehpt-Linux-x86_64.AppImage"
