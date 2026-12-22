# Blender 4.3 VSE dependency discovery

Run `python adapters/blender/check.py` from the kit root on POSIX. Use Python with the kit requirements and Blender 4.3.2 on PATH. Blender needs H.264 decoding, the Video Sequence Editor and WAV mixdown. The check takes no arguments and creates both native projects in temporary storage. No binary project is distributed.

## How the test works

1. Open only new projects authored by this test from the kit's hash-checked synthetic media. Blender runs in background mode with factory startup and automatic script execution disabled.
2. Reopen each saved project in a separate process. The scanner in `scene.py` walks the active scene's top-level strips. It reads movie paths from `strip.filepath` and sound paths from `strip.sound.filepath`. It records distinct project-relative references, issues and the saved project's SHA-256 in a temporary JSON report.
3. Pass the report to `tools/discover.py` with `--blender-report`. Discovery writes native manifests at `complete/Project.ml` and `offline/Project.ml`. The supported edit uses card B and a tone. The explicit `--paired-xml` option adds card B's XML to the archive. Blender itself does not reference that file. The same-named movie on card A must be absent from this package.
4. Remove the source directory. Recover only `data/cut.blend` and its dependency closure from `offline/Project.ml` and a shelf mapped to `complete/data`. Remove the packages and reopen the recovered edit in a fresh Blender process.

The JSON result compares SHA-256 for four restored files, Blender's exact relative paths and resolved destinations, strip timing, decoded pixels for all 24 rendered frames at 24 fps, and the full mono 48 kHz 16-bit PCM mixdown. The first 48,000 samples must equal the source tone. Blender 4.3.2 emitted 48,896 samples on the test host. Both mixes include the extra 896 samples beyond the timeline. Hashes are run-specific and may vary by Blender build.

## Negative controls and scope

- The alternate edit uses card A and a COLOR strip. The scanner must follow the changed movie path and flag the unsupported strip. The CLI preserves an indexed gap in a partial package, omitting the local issue text. Recovery must refuse the incomplete edit.
- Reusing that report for the card B edit must fail the project digest check.
- Substituting card A's movie at card B's shelf path must fail verification without publishing a recovery directory.

The scanner supports direct, external, project-relative MOVIE and SOUND strips. It flags other strip types, missing or linked files, packed audio, proxies, modifiers and several other cases requiring review. It cannot establish full dependency coverage for arbitrary Blender projects, plug-ins, 3D scenes or nested edits. The report comes from a trusted local process. Its digest ties it to the saved edit but cannot authenticate the report or prove that all references were found. Do not use this exercise to open untrusted projects.
