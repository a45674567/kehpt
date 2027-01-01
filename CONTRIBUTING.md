# Contributing to Kehpt

Start with the [build instructions](README.md#build-from-source) and use a small backed-up folder or generated test images. Keep original photos, catalog snapshots, personal paths, tokens and model files out of commits.

## Where to make a change

The [Cargo workspace](Cargo.toml) builds the native app and the engine as separate binaries. The desktop launches the adjacent `kehpt` executable. Keep the package names, command arguments and response formats compatible when changing either side.

| Change | Start here |
| --- | --- |
| Window startup and engine discovery | [kehpt-native/src/main.rs](kehpt-native/src/main.rs) |
| Native Library, Cull and Develop | [darkroom.rs](kehpt-native/src/darkroom.rs) owns the session. [Navigation](kehpt-native/src/darkroom/navigation.rs), [library](kehpt-native/src/darkroom/library.rs), [contact sheet](kehpt-native/src/darkroom/pictures/grid.rs), [panels](kehpt-native/src/darkroom/panels.rs) and [adjustments](kehpt-native/src/darkroom/adjustments.rs) handle the views. |
| Card import, delivery, library tools and background work | [workspace.rs](kehpt-native/src/workspace.rs) routes to [workflow modules](kehpt-native/src/workspace). |
| Fonts, colours or launcher icons | [Theme](kehpt-native/src/theme.rs) · [fonts](kehpt-native/assets/fonts) · [peregrine artwork and export instructions](kehpt-native/assets/app-icon) |
| Photo operations and CLI dispatch | [Engine entry point](crates/desktop/kehpt/src/main.rs) · [engine source](crates/desktop/kehpt/src) |
| Folder projects and Lightroom | [Folder projects](crates/desktop/kehpt/src/project.rs) · [sidecar saves](crates/desktop/kehpt/src/project/save.rs) · [classic decisions](crates/desktop/kehpt/src/project/decisions.rs) · [reconnect](crates/desktop/kehpt/src/project/reconnect.rs) · [backup recovery](crates/desktop/kehpt/src/project/restore.rs) · [catalog reader](crates/desktop/kehpt/src/project/classic.rs) · [camera orientation and crops](crates/desktop/kehpt/src/project/crop/adobe.rs) · [migration](crates/desktop/kehpt/src/project/migrate.rs) · [portable workflow tests](crates/desktop/kehpt/tests/portable.rs) |
| Image processing | [Shared renderer](crates/lib/kehpt-render/src) · [linear processing](crates/desktop/kehpt/src/project/linear.rs) |
| Browser review and proof pages | [Shared UI files](kehpt/ui) are embedded by Rust and shipped in the [Python reference](docs/python-reference.md). [Browser tests](frontend/browser) run against the Rust engine. |
| Media interchange | [Converter](crates/lib/oml-convert) · [Studio service](services/studio) · [standalone standard](standards/open-media-list) |
| Generated camera files | [Shared DNG fixture](test_data/image) for the RAW, installer, AppImage and Docker tests |
| Installers and upgrades | [Packaging](packaging) · [distribution scripts](script/rust) · [CI](.github/workflows/tests.yml) |

For a change to a Develop control, follow its value from the native panel through the project settings to the renderer. Check the preview, reopen the folder and compare an exported file. For migrations, cover missing files and interrupted copies as well as a successful run.

## Local checks

Use a current stable Rust toolchain from the repository root.

```sh
cargo fmt --all --check
cargo build --locked -p kehpt -p kehpt-desktop
./target/debug/kehpt-desktop --check-install
cargo test --locked -p kehpt-desktop --all-targets
cargo test --locked -p kehpt --test portable
```

Run `cargo test --locked -p kehpt-desktop -- scopes::` for [scope measurements](docs/LIGHTROOM.md#read-the-waveform-parade-and-vectorscope) and `cargo test --locked -p kehpt --test portable -- inspection::` for alignment of mask coverage and colour previews. To check the desktop and engine together, use the temporary directory described below and run the desktop test executable with `selected_mask_reads_the_edited_half_of_a_real_preview --ignored`.

To check [RGB pins](docs/LIGHTROOM.md#compare-rgb-readings) against a full render, run `cargo test --locked -p kehpt-desktop --bin kehpt-desktop --no-run`. Copy the test executable printed by Cargo and the built `kehpt` engine into the same temporary directory. Run the test executable with `rgb_pins_across_full_renders --ignored`. It generates a two-colour JPEG, changes exposure and framing, checks that Fit and 1:1 agree and verifies that the original stays intact.

With the same pair of executables, run the desktop test executable with `reject_review_survives_reopen --ignored`. This checks [reject review](docs/LIGHTROOM.md#review-rejected-photos) through the desktop save queue. It reopens a synthetic photo with two versions after clearing, undoing and redoing the flags. The test verifies both star ratings and compares the original bytes after each save.

To compare Library performance, run the same build profile on the same machine before and after your change. The optional test times initial filtering (including index creation), six search updates, 20 rating changes, 20 undo and redo pairs, and 2,000 navigation steps over 20,000 synthetic photo versions. It excludes file access, decoding, drawing and autosave.

```sh
cargo test --locked -p kehpt-desktop --bin kehpt-desktop large_library_profile -- --ignored --nocapture
```

To measure keyboard response as previews arrive, run the grid test. It simulates 50 right-arrow presses with 20,000 versions at 1280 × 800, first with no folders in the sidebar and then with 1,000. It reports median and 95th percentile times from input to prepared draw commands. It uses synthetic textures and excludes decoding, GPU work and display latency.

```sh
cargo test --locked -p kehpt-desktop --bin kehpt-desktop large_grid_profile -- --ignored --nocapture
```

To time the RGB preview resize step, compare the project filter against the reference Lanczos3 path. The test checks every output pixel and reports median microseconds over five runs per implementation. It alternates execution order for 24 MP landscape and portrait patterns at 300 and 1,600 pixels. Run it on an idle system. This excludes decoding, cloning the input, JPEG encoding, disk access and display. For the separate [preview cache checks](docs/release-checklist.md#desktop-and-browser-checks-on-main), run the regular tests first.

```sh
cargo test --locked -p kehpt --bin kehpt -- photo::preview::
cargo test --locked -p kehpt-desktop -- pictures::tests::
cargo test --locked --release -p kehpt --bin kehpt photo::preview::tests::preview_profile -- --exact --ignored --nocapture
```

To check [camera preview recovery](docs/release-checklist.md#raw-preview-recovery), use a folder of backed-up RAW samples you have permission to test. Set `KEHPT_RAW_SAMPLES` to its absolute path. For a standalone build without system LibRaw, set `KEHPT_LIBRAW` to the absolute path of your trusted decoder library. Only regular files directly inside the sample folder are considered. Each frame gets a fresh temporary home directory. The test truncates a disposable thumbnail there and compares the rebuilt JPEG with the first render. It checks the original’s digest before and after. Keep samples and logs outside Git.

```sh
cargo test --locked -p kehpt --bin kehpt -- photo::project_cache::
cargo test --locked -p kehpt --test portable -- preview_cache::
cargo test --locked --release -p kehpt --test portable preview_cache::camera_preview_trial -- --ignored --exact --nocapture
```

To reproduce the large Lightroom migration check, run the following test. It builds a synthetic 100,000-file catalog with one available photo, migrates it, reopens the folder, disconnects the catalog and checks the [offline review](crates/desktop/kehpt/src/project/missing.rs) against every missing path in the report. This measures catalog handling with offline drives. It does not measure RAW transfer speed.

```sh
cargo test --locked --release -p kehpt --test portable large_offline_lightroom_catalog -- --ignored --exact --nocapture
```

To measure edit backup growth and recovery, run the following check. It saves 40 successive exposure adjustments on one small JPEG and prints backup bytes after 1, 10 and 40 saves. It then removes the edit file and creates 9,999 additional synthetic files. Exactly 100 share the JPEG’s size. The check reports wall times including CLI startup, verifies that 101 originals were read by content and compares the recovered file byte for byte. The extra files exercise directory traversal and duplicate checks without decoding RAW images. Record storage type and build profile when comparing results.

```sh
cargo test --locked --release -p kehpt --test portable large_selected_edit_recovery -- --ignored --exact --nocapture
```

To measure proof review, the following test issues 1,000 proofs from copies of a 32 × 24 JPEG. It changes every edit and places the proof settings at the oldest of ten history entries. It times the check in reverse client order, including CLI startup, and reports the size of the response. Gallery creation, preview rendering and final export are outside the timed interval.

```sh
cargo test --locked -p kehpt --test portable large_proof_return_review -- --ignored --exact --nocapture
```

Before a broad change, run the workspace checks used by [CI](.github/workflows/tests.yml).

```sh
cargo test --locked --release --workspace
cargo clippy --locked --release --workspace --all-targets -- -D warnings
```

Browser checks use Node.js, npm, Chrome or Chromium and a built engine. Adjust the browser path for your machine.

```sh
npm ci --prefix frontend/browser --ignore-scripts --no-audit --no-fund
KEHPT_BIN="$PWD/target/debug/kehpt" CHROME_BIN=/usr/bin/chromium npm test --prefix frontend/browser
```

For native UI changes, attach a screenshot with non-sensitive images and include the platform and display scale. Check the keyboard path and compact window size. For packaging changes, use the [release checks](docs/release-checklist.md) on each affected platform. Keep [license notices](LICENSES-THIRD-PARTY.md) up to date when bringing in code, fonts or models.
