#!/usr/bin/env bash
set -euo pipefail
mkdir -p build/notices
cp -R build/native/licenses build/notices/
for notice in Hack-Regular OFL UFL emoji-icon-font-mit-license; do
  test -s build/notices/licenses/epaint_default_fonts-*-"$notice.txt"
done
cp build/native/{LICENSE,LICENSES-THIRD-PARTY.md,OPENCV-LICENSES.txt,NATIVE.md} build/notices/
cargo tree --locked -p kehpt -p kehpt-desktop --prefix none --format '{p} {l}' |
  sed -E 's@ \([^)]*/(crates/(desktop|lib)/[^/]+|kehpt-native)\)@@; s/ \(\*\)$//' | sort -u > build/notices/dependencies.txt
