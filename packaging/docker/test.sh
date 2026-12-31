#!/usr/bin/env bash
# Exercise the delivered image against bind mounts using host file ownership.
set -euo pipefail
tag=${1:?Pass a local image tag}
trial=$(mktemp -d)
cleanup() {
  if [[ -n ${server:-} ]]; then docker rm -f "$server" >/dev/null || true; fi
  rm -rf -- "$trial"
}
trap cleanup EXIT
mkdir "$trial"/{card,work}
rustc --edition 2021 test_data/image/fixture.rs -o "$trial/fixture"
"$trial/fixture" "$trial/card/portrait.dng"
ffmpeg -loglevel error -f lavfi -i testsrc=size=320x240 -frames:v 1 -threads 1 "$trial/card/portrait.JPG"
cp "$trial/card/portrait.JPG" "$trial/card/solo.jpeg"
echo 'Lightroom' > "$trial/card/portrait.xmp"
echo 'darktable' > "$trial/card/portrait.dng.xmp"
echo 'JPEG only' > "$trial/card/portrait.JPG.xmp"
opts=(--read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges
  --user "$(id -u):$(id -g)" -v "$trial/work:/photos")
engine() {
  docker run --rm "${opts[@]}" --network none -v "$trial/card:/card:ro" "$tag" "$@" --json
}
args=(import /card /photos/shoot --backup /photos/second --rename 'shoot_{name}' --skip-paired-jpegs)
engine "${args[@]}" --dry-run | jq -e '.files==2 and .paired_jpegs_skipped==1 and .sidecars==2'
test ! -e "$trial/work/shoot"
engine "${args[@]}" --yes > "$trial/copied"
jq -e '.completed and .new==2 and .copied==8' "$trial/copied"
report=$(jq -r .manifest "$trial/copied")
jq -e '.skipped_jpeg_paths==["portrait.JPG"]' "$trial/work/${report#/photos/}"
engine verify-import "$report" --library /photos/shoot --backup /photos/second
test ! -e "$trial/work/second/portrait.JPG"
test ! -e "$trial/work/second/portrait.JPG.xmp"
for file in portrait.dng portrait.xmp portrait.dng.xmp solo.jpeg; do
  cmp "$trial/card/$file" "$trial/work/second/$file"
  cmp "$trial/card/$file" "$trial/work/shoot/"*/"shoot_$file"
done
engine "${args[@]}" --yes | jq -e '.duplicates==2 and .copied==0'
engine cull /photos/shoot --count 2 --no-export | jq -e '.kept==2'
engine gallery /photos/shoot /photos/proof | jq -e '.rendered==2'
test -s "$trial/work/proof/index.html"
server=$(docker run -d "${opts[@]}" --network host "$tag" review /photos/shoot --no-browser --port 0)
for i in {1..50}; do
  url=$(docker logs "$server" 2>&1 | sed -nE 's|^Open (http://127\.0\.0\.1:[0-9]+/).*|\1|p')
  if [[ -n "$url" ]]; then break; fi
  sleep .2
done
test -n "$url" || { docker logs "$server"; exit 1; }
curl --noproxy '*' --fail --silent --show-error "$url" -o "$trial/review.html"
test -s "$trial/review.html"
echo 'Docker import, backup, retry, RAW rendering and local review passed'
