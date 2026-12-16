#!/usr/bin/env bash
# Test the actual portable file in Fedora without installing the DEB or FUSE.
set -euo pipefail
image=$(realpath "${1:-build/installers/Kehpt-Linux-x86_64.AppImage}")
test -x "$image"
version=$("$image" --appimage-extract-and-run --cli --version)
if [[ -c /dev/fuse && -w /dev/fuse ]]; then
  "$image" --check-install
fi
docker run --rm -i -v "$image:/opt/Kehpt.AppImage:ro" -e "EXPECTED=$version" \
  fedora:44@sha256:b189269dfee735c54ebcd3b4e43ff2dc0d4a4b07855468970217c9df57968eb0 bash -se <<'FEDORA'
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
cp /opt/Kehpt.AppImage 'Kehpt trial.AppImage'
chmod +x 'Kehpt trial.AppImage'
image='./Kehpt trial.AppImage'
test "$("$image" --appimage-extract-and-run --cli --version)" = "$EXPECTED"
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
