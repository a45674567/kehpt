#!/usr/bin/env bash
# Keep the published baseline independent of the next release manifest.
set -euo pipefail
out=build/upgrade
mkdir -p "$out"
case "$(uname -s)" in
  Darwin)
    file=Kehpt-macOS-arm64.dmg
    expected=64ca0d896530d151a04f72d51037e1ac453f9378c748180a0a7a8c5b2b4ecf19
    ;;
  Linux)
    file=Kehpt-Linux-amd64.deb
    expected=b93c5e0a71aab4085097a8f314f3cb0da8062b626c164a8b9783f49156f3c2ae
    ;;
  MINGW*|MSYS*)
    file=Kehpt-Windows-x64.exe
    expected=fd226144960964392db63b2c41aa4a61f99123f1a09925250b5b2f2731addc6f
    ;;
  *) exit 1 ;;
esac
ext=${file##*.}
baseline="$out/previous.$ext"
if [[ ! -f "$baseline" ]]; then
  curl -fsSL --retry 3 --proto '=https' --proto-redir '=https' \
    "https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.1/$file" -o "$baseline"
fi
if command -v sha256sum >/dev/null; then
  echo "$expected  $baseline" | sha256sum -c -
else
  echo "$expected  $baseline" | shasum -a 256 -c -
fi
cp "build/installers/$file" "$out/candidate.$ext"
harness=$(cargo test --release --locked --offline --workspace --test upgrade --no-run --message-format=json |
  jq -r 'select(.target.name=="upgrade" and .executable!=null) | .executable' | tr -d '\r')
if [[ $ext == exe ]]; then harness=$(cygpath -u "$harness"); fi
test -f "$harness"
if [[ $ext == exe ]]; then
  cp "$harness" "$out/check.exe"
else
  install -m 755 "$harness" "$out/check"
fi
