# Working with remote media in Studio

A sender can prepare a small file of block hashes alongside a complete Open Media List package. An editor can then read selected media from their own storage, cache a scene before editing and reopen those bytes after a disconnect. The read-only drive exposes only the files declared in that snapshot and its exact `Project.ml`. Save edits, renders and application databases elsewhere.

**For a deadline or a journey, pin the whole project.** The [storage workflow](OML-STORAGE.md) verifies the entire package and provides a checkout that survives eviction. The drive cache is disposable and may contain only part of a clip. It never marks a revision pinned.

## Try a local project

Use Linux with [Rust Studio](../RUST-PORT.md), FFmpeg and rclone. From the repository root run `cargo build --locked --release -p kehpt-studio`. If using the extracted binary bundle, replace `target/release/kehpt-studio` below with `./kehpt-studio`. This demo creates a temporary rclone configuration, scoped to this shell.

```sh
WORK=$(mktemp -d)
export RCLONE_CONFIG="$WORK/rclone.conf"
printf '[sample]\ntype = alias\nremote = %s/examples\n' "$PWD" > "$RCLONE_CONFIG"
studio() {
  target/release/kehpt-studio --vault "$WORK/vault" "$@"
}
MAP="$WORK/clip.drive.json"
studio drive-map examples/oml-review/Project.ml "$MAP" --block-bytes 65536
EXPECTED=$(sha256sum "$MAP" | cut -d' ' -f1)
```

In production the sender generates the map once from a trusted ordinary package. Share the map privately and deliver its reported `mapSha256` through a trusted channel. Computing it locally is appropriate here because this exercise creates its own map. Do not trust a digest obtained solely from the same untrusted source. An incorrect map could describe different bytes. The map includes the full list and its metadata but contains no media or rclone configuration.

```sh
warm() {
  studio drive-warm sample oml-review "$MAP" data/Sequence.mp4 \
    --expect "$EXPECTED" --cache-bytes 262144 "$@"
}
warm --offset 65535 --length 2
warm
warm --offline
```

The first request crosses a block boundary and prepares 131,072 bytes. The second downloads the remaining 92,921 bytes of the movie. The third checks all four cached blocks without contacting the origin. These checks cover the movie only. The captions are still separate.

```sh
studio drive sample oml-review "$MAP" --expect "$EXPECTED" --cache-bytes 262144
```

Keep the process running. Its first JSON line contains a private loopback URL. In another terminal set `BASE` to that value including its trailing slash and run the following.

```sh
ffmpeg -v error -ss 3 -i "${BASE}data/Sequence.mp4" -frames:v 1 -f md5 -
RCLONE_HTTP_URL="$BASE" NO_PROXY=127.0.0.1 rclone lsf :http: -R --files-only
```

Stop with Ctrl+C to see the session counters. Use `--offline` on the drive to prevent any origin reads. For online use, `--read-ahead` allows a background request for the next block when there is spare capacity. Every fetched block including read-ahead uses the workspace's [monthly pull policy](OML-STORAGE.md). A failed request can still consume a reservation. A drive hit uses no rclone command and incurs no modeled cost.

## Mount on a compatible Linux machine

A read-only rclone mount can turn that stream into ordinary paths. In the original shell, inspect the plan first.

```sh
mkdir "$WORK/mount"
studio drive sample oml-review "$MAP" --expect "$EXPECTED" \
  --cache-bytes 262144 --mountpoint "$WORK/mount"
```

On an authorized FUSE host append `--execute` to start the foreground mount. Unmount with `fusermount3 -u "$WORK/mount"` from a shell with the same variable set. The plan disables the additional rclone VFS disk cache. OS and editor buffers can still retain bytes. Keep the mountpoint empty, private and outside the vault. The older `remote-mount` command gives access to the whole configured prefix and lacks this verification layer.

## What happens under load

- **Isolation.** A workspace can serve several distinct remote prefixes concurrently. One live process owns each remote and prefix in a workspace. Restart a drive before running a separate preload for that same origin. The cache key includes the trusted map digest, path and block number. Replacing the object under the same name cannot silently reuse a different version.
- **Quota.** The byte limit covers logical block payloads per workspace and origin, across map versions. A new limit applies on opening. Least recently used entries are removed first. Preloading rejects a range whose aligned blocks cannot fit. Metadata, filesystem allocation, application buffers and pins are outside this quota. Keep the vault private and on a local filesystem.
- **Integrity.** Map generation hashes blocks during whole-file verification, with a 4 MiB default and a 64 KiB to 64 MiB range. The map is capped at 64 MiB. The optional Studio JSON format has no effect on the OML grammar. Each block is checked on remote fetch and every subsequent read. A matching pin present at startup takes priority and is checked block by block. A corrupt pin requires recovery. A bad cache entry is discarded.
- **Recovery.** A miss on a disconnected source fails after the read attempt. The timeout per origin command is 20 seconds. Hits remain available while a miss waits. A failure before the first block returns HTTP 503. Later failures close the response short of its promised length. Reissue the range after reconnecting. A new version needs a new trusted map. Clients may need to reopen media after a short response.
- **Access.** The random URL grants read access to the entire mapped snapshot for this session. Keep it out of shared projects, command logs and screenshots. It changes on restart. Prefer a stable mountpoint or verified checkout for a saved edit. This is a trusted local operator tool. It has no guest access policy or hosted endpoint.

## Playback checks

The Rust integration test renders the same three cuts from local media, the drive with an empty cache and the reopened cache after disconnecting the source. It compares 72 decoded frames and 144,000 stereo sample frames and requires zero origin reads after reopening. Run it on Linux with MLT, FFmpeg and rclone.

```sh
cargo test --locked --release -p kehpt-studio edit_timeline_matches_after_disconnect -- --ignored
```

### Python reference measurements

These timings describe the Python server. Rust performance has not been benchmarked here.

**Preload known shots before cutting.** On this machine a seek with an empty cache took about three times as long as a local seek. The median was within 4 ms of local once the movie was cached. The synthetic clip is small enough to fit in this cache. Production results will depend on the codec, seek pattern, storage and network.

| Source | First frame, one run | Median seek | 95th percentile seek | Origin bytes across 20 seeks |
|---|---:|---:|---:|---:|
| Local file | 78.1 ms | 73.4 ms | 90.7 ms | 0 |
| Empty cache | 174.7 ms | 230.4 ms | 303.8 ms | 4,452,475 |
| Immediate repeat | 99.6 ms | 74.0 ms | 92.8 ms | 27,385 |
| Fully cached | 91.6 ms | 76.5 ms | 99.9 ms | 0 |

The [benchmark](../../services/studio/benchmark_drive.py) compared decoded frames from the same six-second 640×360 clip at 20 positions. FFmpeg launched a new process for each timing. Measured times include process startup and decoding. The Linux OS page cache was retained. Each position started with a fresh Studio cache, then repeated the seek, then ensured full cache coverage before the final timed seek. The repeat needed one extra fetch across all 20 positions. Operating conditions were a local rclone alias over loopback, 64 KiB blocks, 256 KiB quota and automatic prefetch off. [Raw observations and hashes](OML-DRIVE-CHECKS.json) cover every run.

MLT 7.30.0 rendered three cuts using source frames 72–95, 12–35 and 100–123 at 24 fps. Decoded output matched across the local source, a cold stream and the reopened cache with the origin disabled. All three produced identical sequences of 72 video frames and 144,000 stereo sample frames at 48 kHz. The reopened drive made 84 cache hits and zero remote reads. This offline render does not measure real-time dropped frames.

```sh
python3 -m unittest discover -s services/studio -p test_drive.py -v
python3 services/studio/benchmark_drive.py --runs 20
```

## Editor and platform readiness

| Client | Linux evidence | macOS and Windows | Fallback |
|---|---|---|---|
| FFmpeg and rclone HTTP client | Scoped listing, seeks, exact ranges and decoded frame comparisons | Untested | Local checkout |
| MLT, used by Kdenlive and Shotcut | Three-cut command-line render, audio and video compared | Untested | Relink local originals |
| Kdenlive and Shotcut desktop | Interactive sessions and dropped frames untested | Untested | Local package and local project file |
| DaVinci Resolve and Premiere Pro | No interactive or plug-in trial | Untested | Verified local checkout and relink |
| Lightroom Classic | No supported Linux desktop test | Untested | Local originals and companions, keep the catalogue local |
| Filesystem mount | Plan validated and rclone HTTP backend exercised. No `/dev/fuse` available | Untested | Checkout or loopback URL for compatible readers |

The next gate is a real FUSE host with two concurrent mounts, a representative multi-gigabyte timeline and a local checkout as control. Record startup, seek latency, dropped frames, disconnect recovery, save and reopen, and correct relinking after restart. Repeat with each editor and OS before advertising support. Leave writable mounts disabled.
