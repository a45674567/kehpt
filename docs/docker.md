# Kehpt in Docker

Use the Linux amd64 image to import, cull, render proofs and run Review and Develop in a browser. The image includes the Rust CLI and LibRaw. For the desktop window, card detection and system file pickers, use the [AppImage or DEB](../NATIVE.md#desktop-preview).

## Load the release

Download [Kehpt-Docker-amd64.tar.gz](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.11/Kehpt-Docker-amd64.tar.gz) and [SHA256SUMS](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.11/SHA256SUMS) into the same directory. In that directory, run the following commands in Bash with Docker Engine on Linux.

```bash
grep '  Kehpt-Docker-amd64[.]tar[.]gz$' SHA256SUMS | sha256sum -c - &&
docker load --input Kehpt-Docker-amd64.tar.gz &&
docker run --rm --network none kehpt:0.5.0-rc.11 --version
```

Expect `kehpt 0.5.0-rc.11`. The image defaults to a non-root account. The examples use your user and group IDs so that you own new files.

## Try a small shoot

Create dedicated folders, then copy a few test photos and sidecars into `card`. The commands use the current directory. On Fedora with SELinux, the `Z` option sets a private container label on these test folders. Never relabel a home directory, system folder, original card or shared photo archive. For an already accessible memory card, replace the card mount with `-v "/path/to/DCIM:/card:ro"`.

```bash
mkdir -p card photos
image=kehpt:0.5.0-rc.11
options=(--rm --user "$(id -u):$(id -g)" --read-only --tmpfs /tmp
  --cap-drop ALL --security-opt no-new-privileges
  -e HOME=/photos -v "$PWD/photos:/photos:Z")
import=(docker run "${options[@]}" --network none -v "$PWD/card:/card:ro,Z"
  "$image" import /card /photos/shoot --rename '{date}_{name}')
"${import[@]}" --dry-run
```

Check the counts and destination. With an image built from main, append `--pair-raw-jpeg` to [keep both files together](../NATIVE.md#keep-raw-and-jpeg-together-during-import) through renaming. Add `--greycard` to [preserve Greycard edit files](../NATIVE.md#preserve-greycard-edits-during-import) with each included original. To leave paired JPEGs on the card, append `--skip-paired-jpegs` to the import array and repeat the dry run. This excludes those JPEGs from both the library and any optional backup. The default keeps both files.

```bash
"${import[@]}" --yes
docker run "${options[@]}" --network none "$image" cull /photos/shoot --no-export
docker run "${options[@]}" --network none "$image" gallery /photos/shoot /photos/proofs
```

Open `photos/proofs/index.html` locally. Photos, project records, settings and output persist under `photos` when the container exits. Keep the container path `/photos` consistent across sessions. Add a separate writable drive mount and use `--backup /backup` for a verified second copy.

## Review and edit in the browser

On Linux, run the following command and open the printed address on the same machine. Close the session with **Ctrl+C**.

```bash
docker run "${options[@]}" --network host "$image" review /photos/shoot --no-browser
```

Host networking lets the browser reach Kehpt’s loopback-only server. It also gives the container access to the host network. Use it on a trusted single-user computer. Keep batch jobs on `--network none`. Port publishing alone cannot reach a server bound to container loopback. No desktop display socket or privileged container is needed.

The base image omits FFmpeg, GPU drivers, model weights and optional AI runtimes. Camera support depends on LibRaw. Run `docker run --rm --network none kehpt:0.5.0-rc.11 --help` for the CLI.

## Build locally

After the Linux packaging steps in [Tests](../.github/workflows/tests.yml) have populated `build/unpacked/usr/lib/kehpt`, run `bash packaging/docker/package.sh` from the checkout. It uses Docker with BuildKit, Rust, FFmpeg, jq and curl. The test generates a DNG, imports with both XMP naming styles, rechecks both copies, repeats the import, renders proofs and fetches the review page. The resulting archive is in `build/installers`.
