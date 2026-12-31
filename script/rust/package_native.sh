#!/usr/bin/env bash
# Run after a locked release build, on the target machine.
set -euo pipefail
host=$(rustc -vV | sed -n 's/^host: //p' | tr -d '\r')
out=build/native
mkdir -p "$out/licenses"
cp kehpt-native/assets/fonts/OFL-Inter.txt "$out/licenses/"
exe=kehpt
if [[ $host == *windows* ]]; then exe=kehpt.exe; fi
cp "target/release/$exe" "$out/"
cp LICENSE LICENSES-THIRD-PARTY.md crates/desktop/kehpt/assets/OPENCV-LICENSES.txt NATIVE.md "$out/"
cargo tree --locked -p kehpt --prefix none --format '{p} {l}' |
  sed -E 's@ \([^)]*/(crates/(desktop|lib)/[^/]+|kehpt-native)\)@@; s/ \(\*\)$//' | sort -u > "$out/dependencies.txt"
cargo metadata --locked --format-version 1 --filter-platform "$host" |
  jq -r '.packages[] | select(.source != null) | [.name+"-"+.version,.manifest_path] | @tsv' |
  tr -d '\r' |
  while IFS=$'\t' read -r package path; do
    path=${path//\\//}
    base=${path%/*}
    # eframe embeds these fonts. The crate's top-level license only
    # covers its Rust code, so keep the individual font notices as well.
    if [[ $package == epaint_default_fonts-* ]]; then
      for notice in Hack-Regular OFL UFL emoji-icon-font-mit-license; do
        cp "$base/fonts/$notice.txt" "$out/licenses/$package-$notice.txt"
      done
    fi
    for notice in "$base"/{LICENSE*,COPYING*,NOTICE*,UNLICENSE*,LICENCE*}; do
      if [[ -f "$notice" ]]; then
        cp "$notice" "$out/licenses/$package-${notice##*/}.txt"
      fi
    done
  done
test -n "$(ls "$out/licenses")"
(
  cd "$out"
  "./$exe" --version
  "./$exe" library --help
  if command -v sha256sum >/dev/null; then
    sha256sum "$exe" > SHA256SUMS
  else
    shasum -a 256 "$exe" > SHA256SUMS
  fi
  # Exercise the actual staged application outside the package directory.
  read -r checksum _ < SHA256SUMS
  trial=$(mktemp -d ../install-test.XXXXXXXX)
  trap 'rm -rf -- "$trial"' EXIT
  PATH="" "./$exe" install "$trial/bin" --sha256 "$checksum"
  cmp "$exe" "$trial/bin/$exe"
  PATH="" "$trial/bin/$exe" --version
  PATH="" "$trial/bin/$exe" review --help
)
