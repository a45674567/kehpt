#!/usr/bin/env bash
# Test the actual portable file in Fedora without installing the DEB or FUSE.
set -euo pipefail
image=$(realpath "${1:-build/installers/Kehpt-Linux-x86_64.AppImage}")
test -x "$image"
version=$("$image" --appimage-extract-and-run --cli --version)
if [[ -c /dev/fuse && -w /dev/fuse ]]; then
  "$image" --check-install
fi
fixture=$(mktemp -d)
trap 'rm -f -- "$fixture/generate" "$fixture/camera.dng" "$fixture/Kehpt.AppImage"; rmdir "$fixture"' EXIT
rustc --edition=2021 "$(dirname "$0")/../../test_data/image/fixture.rs" -o "$fixture/generate"
"$fixture/generate" "$fixture/camera.dng"
chmod 444 "$fixture/camera.dng"
install -m 555 "$image" "$fixture/Kehpt.AppImage"
fedora=fedora:44@sha256:b189269dfee735c54ebcd3b4e43ff2dc0d4a4b07855468970217c9df57968eb0
# Only retry the pinned download. Never rerun a failed installer or launch.
if ! docker image inspect "$fedora" >/dev/null 2>&1; then
  for attempt in 1 2 3; do
    if timeout --kill-after=5s 90s docker pull "$fedora"; then
      break
    fi
    if [[ "$attempt" == 3 ]]; then
      echo "Failed to pull the pinned Fedora image after three attempts" >&2
      exit 1
    fi
    sleep "$((attempt * 5))"
  done
fi
# First run in the stock base image, with no extra packages or network.
docker run --pull=never --rm -i --network=none --user=nobody \
  -v "$fixture/camera.dng:/opt/camera.dng:ro" -v "$fixture/Kehpt.AppImage:/opt/Kehpt.AppImage:ro" \
  -e HOME=/tmp/photographer -e XDG_RUNTIME_DIR=/tmp/runtime-photographer -e "EXPECTED=$version" \
  "$fedora" bash -se <<'PORTABLE'
set -euo pipefail
mkdir -m 700 "$HOME" "$XDG_RUNTIME_DIR"
cd "$HOME"
image='./Kéhpt – 写真 trial.AppImage'
cp /opt/Kehpt.AppImage "$image"
chmod -x "$image"
rc=0
"$image" --cli --version 2>/dev/null || rc=$?
test "$rc" = 126
chmod +x "$image"
# Exercise a normal launch first. A runtime may automatically fall back
# to extraction, or it must explain how to recover without FUSE.
if normal=$(timeout 30 "$image" --cli --version 2>&1); then
  test "$normal" = "$EXPECTED"
else
  printf '%s\n' "$normal"
  grep -qi 'fuse' <<<"$normal"
  grep -q -- '--appimage-extract' <<<"$normal"
fi
test "$("$image" --appimage-extract-and-run --cli --version)" = "$EXPECTED"
# The portable engine must find its own LibRaw without a DEB or PATH override.
test ! -w /opt/camera.dng
sha256sum /opt/camera.dng > original.sha256
develop() {
  timeout 45 "$image" --appimage-extract-and-run --cli studio develop "$@"
}
develop -o result.tif /opt/camera.dng
test -s result.tif
develop --preview -o check.png result.tif
test -s check.png
sha256sum result.tif > result.sha256
if develop --exposure 1 -o result.tif /opt/camera.dng; then
  echo "Unexpected overwrite" >&2
  exit 1
fi
sha256sum -c original.sha256 result.sha256
PORTABLE

docker run --pull=never --rm -i -v "$fixture/Kehpt.AppImage:/opt/Kehpt.AppImage:ro" \
  -e "EXPECTED=$version" "$fedora" bash -se <<'FEDORA'
set -euo pipefail
cat /etc/fedora-release
dnf -y --setopt=install_weak_deps=False install \
  xorg-x11-server-Xvfb mesa-dri-drivers libglvnd-glx libglvnd-egl \
  libX11 libXcursor libXi libXrandr libxkbcommon-x11 libstdc++ zlib-ng-compat util-linux
test ! -e /usr/lib/kehpt
runuser -u nobody -- env HOME=/tmp/photographer DISPLAY=:99 LIBGL_ALWAYS_SOFTWARE=1 \
  XDG_RUNTIME_DIR=/tmp/runtime-photographer bash -se <<'TRIAL'
set -euo pipefail
mkdir -m 700 "$HOME" "$XDG_RUNTIME_DIR"
cd "$HOME"
image='./Kéhpt – 写真 trial.AppImage'
cp /opt/Kehpt.AppImage "$image"
chmod +x "$image"
"$image" --appimage-extract-and-run --check-install
Xvfb "$DISPLAY" -screen 0 1280x800x24 -nolisten tcp -noreset &
server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
for i in {1..100}; do
  if [[ -S /tmp/.X11-unix/X99 ]]; then break; fi
  sleep 0.1
done
test -S /tmp/.X11-unix/X99
timeout 60 "$image" --appimage-extract-and-run --test-window
echo "Launched $EXPECTED on Fedora as $(id -un)"
TRIAL
FEDORA
