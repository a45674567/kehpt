#!/usr/bin/env bash
set -euo pipefail
mkdir -p build/notices
cp -R build/native/licenses build/notices/
cp build/native/{LICENSE,LICENSES-THIRD-PARTY.md,OPENCV-LICENSES.txt,NATIVE.md} build/notices/
cargo tree --locked -p kehpt -p kehpt-desktop --prefix none --format '{p} {l}' |
  sed -E 's/ \(.*\/crates\/kehpt(-render|-desktop)?\)//; s/ \(\*\)$//' | sort -u > build/notices/dependencies.txt
