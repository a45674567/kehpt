#!/usr/bin/env bash
# Package only the installed CLI, its decoder and redistribution notices.
set -euo pipefail
bin=${1:-build/unpacked/usr/lib/kehpt}
version=$("$bin/kehpt" --version)
[[ $version =~ ^kehpt\ ([0-9]+\.[0-9]+\.[0-9]+(-rc\.[0-9]+)?)$ ]]
tag="kehpt:${BASH_REMATCH[1]}"
test -s "$bin/libraw_r.so"
test -s "$bin/notices/LICENSE"
test -s "$bin/notices/LibRaw-0.22.0.tar.gz"
docker build --platform linux/amd64 -f packaging/docker/Dockerfile \
  --build-arg "VERSION=${tag#*:}" -t "$tag" "$bin"
test "$(docker run --rm --read-only --network none "$tag" --version)" = "$version"
bash packaging/docker/test.sh "$tag"
mkdir -p build/installers
out=build/installers/Kehpt-Docker-amd64.tar.gz
docker save "$tag" | gzip -n > "$out"
sha256sum "$out"
