# Reading dependencies and checking a restored edit

The combined Kehpt repository also offers Rust commands for scanning, package creation and OTIO audits in `docs/oml/OML-TIMELINES.md`.

The Python scanners in this folder identify a limited set of direct references. Both `adapters.otio.scan` and `adapters.mlt.scan` accept bytes and return a dictionary with `refs` and `issues`. An optional `alternatives` list carries distinct unselected OTIO candidates. The scanners do not open the referenced files. Treat reference strings as private, untrusted candidates until the caller verifies the paths. A malformed or oversized document can raise `ValueError`. A nonempty issue list means discovery needs review. An empty list concerns only the supported structures.

| Input | What this scanner reads | Important limits |
| --- | --- | --- |
| OTIO JSON | External references under timeline, stack, track and clip nodes. Supports Clip.1 and Clip.2. | Maximum 8 MiB and bounded nesting. Unsupported structures, effects, custom metadata and disabled items require review. A known Clip.2 key selects the active path. An unresolved key raises an issue and leaves its candidates in `alternatives`. Active use elsewhere always takes priority. |
| MLT XML | Flat, aligned avformat producers and literal media filenames under a single output tractor. | Maximum 1 MiB of UTF-8 XML. Richer playlists, effects, nested projects and unsupported properties need review. Declarations other than the optional XML header, XML comments and entity references are rejected. |
| Blender 4.3 VSE | Movie and sound strips in one active scene through a fresh Blender process. | Only controlled synthetic projects in this exercise. See [Blender checks](blender/README.md) for gaps and negative controls. |

The optional paired XML policy links same-stem uppercase `.XML` companions to video. This preservation choice does not establish that an editor reads the XML.

## Reproduction

From the kit root, run these checks on POSIX.

```sh
python tests/check_media.py
python adapters/blender/check.py
```

The first check requires the OpenTimelineIO Python package, `melt`, `ffmpeg` and `ffprobe`. The MLT renderer looks for programs under `/usr/bin` and `/bin`. The Blender check has separate prerequisites. The fixtures target a single second of synthetic media at 24 fps.

- The OTIO and MLT checks independently check each offline `Project.ml` header and seal, select only the edit for recovery, and compare restored bytes against the bundled fixture. The recovery receipt must identify the embedded edit and three shelf files. Card A has a same-named movie and must be excluded.
- OpenTimelineIO reads the restored edit with automatic linking disabled. The check verifies explicit track targets, duration and local availability. It also changes the active key on an in-memory copy and compares both scanner selections against OpenTimelineIO. It does not render the OTIO cut or exercise a commercial editor.
- MLT renders the exact hash-checked synthetic project before and after recovery. FFmpeg compares all 24 decoded video frames and 48,000 mono audio samples. Independent controls distinguish card B from card A and the 220 Hz WAV from camera audio. The renderer accepts only the pinned fixture.
- The Blender check generates new manifests and removes the source and package trees before reopening the recovered project. It compares decoded image pixels and PCM samples.

These checks measure local recovery within a narrow fixture set. A matching seal does not authenticate an edit, and matching results do not guarantee compatibility with arbitrary projects, third-party plug-ins, storage providers or other editor builds.
