"""Blender 4.3 worker for check.py. Only the generated temporary project is used."""
from array import array
import hashlib
import json
from pathlib import Path
import sys

import bpy


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


def discover(scene, project):
    """Read saved strip links from the active scene, independent of fixture names."""
    check(Path(bpy.data.filepath) == project, "Wrong file open for discovery")
    refs, issues = set(), set()
    if len(bpy.data.scenes) != 1:
        issues.add("Only one active scene is inspected")
    if bpy.data.libraries:
        issues.add("Linked libraries are unsupported")
    if scene.use_nodes or scene.animation_data:
        issues.add("Scene animation or compositing needs review")
    editor = scene.sequence_editor
    if not editor or not scene.render.use_sequencer:
        issues.add("No active video sequence editor")
    else:
        if any(channel.mute for channel in editor.channels):
            issues.add("Muted channels need review")
        for strip in editor.sequences:
            label = f"{strip.type} on channel {strip.channel}"
            if strip.type == "MOVIE":
                raw = strip.filepath
                if strip.use_proxy:
                    issues.add(f"External proxy use needs review for {label}")
            elif strip.type == "SOUND":
                if not strip.sound or strip.sound.packed_file or strip.sound.library:
                    issues.add(f"Missing, packed or linked sound for {label}")
                    continue
                raw = strip.sound.filepath
            else:
                issues.add(f"Unsupported strip {label}")
                continue
            # Keep uncertain direct references in the report and flag the gap.
            if strip.modifiers:
                issues.add(f"Strip modifiers need review for {label}")
            if (strip.mute or strip.frame_final_end <= scene.frame_start
                    or strip.frame_final_start > scene.frame_end):
                issues.add(f"Muted or out-of-range strip needs review for {label}")
            path = raw[2:]
            if (not raw.startswith("//") or "\\" in path or ":" in path
                    or any(part in ("", ".", "..") for part in path.split("/"))):
                issues.add(f"Expected a project-relative path for {label}")
                continue
            local = project.parent / path
            if not local.is_file() or local.resolve() != local:
                issues.add(f"Missing or linked media for {label}")
                continue
            refs.add(path)
    if not refs:
        issues.add("No direct external movie or sound found")
    return {"refs": sorted(refs), "issues": sorted(issues),
            "sha256": hashlib.sha256(project.read_bytes()).hexdigest()}


mode, project_path, output_path = sys.argv[sys.argv.index("--") + 1:]
project, output = Path(project_path), Path(output_path)
scene = bpy.context.scene
video_path = "//A/C0001.MP4" if mode == "author-gap" else "//B/C0001.MP4"
audio_path = "//sound/tone.wav"

if mode in ("author", "author-gap"):
    # Loading the strips before the first save requires absolute source paths.
    scene.frame_start, scene.frame_end = 1, 24
    render = scene.render
    render.resolution_x, render.resolution_y = 320, 180
    render.resolution_percentage = 100
    render.fps, render.fps_base = 24, 1
    render.use_sequencer = True
    render.image_settings.file_format = "PNG"
    render.image_settings.color_mode = "RGB"
    strips = scene.sequence_editor_create().sequences
    movie = strips.new_movie("Movie", str(project.parent / video_path[2:]), 1, 1)
    tone = strips.new_sound("Tone", str(project.parent / audio_path[2:]), 2, 1)
    movie.filepath = video_path
    tone.sound.filepath = audio_path
    if mode == "author-gap":
        strips.new_effect("Overlay", "COLOR", 3, 1, frame_end=7)
    check(bpy.ops.wm.save_as_mainfile(filepath=str(project), relative_remap=False) == {"FINISHED"},
          "Save failed")
elif mode == "discover":
    (output / "report.json").write_text(json.dumps(discover(scene, project), indent=2))
elif mode == "inspect":
    check(Path(bpy.data.filepath) == project, "Wrong project loaded")
    check((scene.frame_start, scene.frame_end, scene.render.fps, scene.render.fps_base) == (1, 24, 24, 1),
          "Wrong frame range or frame rate")
    video, audio = sorted(scene.sequence_editor.sequences, key=lambda s: s.channel)
    check((video.type, audio.type) == ("MOVIE", "SOUND"), "Unexpected strips")
    for strip, stored, expected in [(video, video.filepath, video_path),
                                    (audio, audio.sound.filepath, audio_path)]:
        check(stored == expected, f"Unexpected path {stored!r}")
        resolved = Path(bpy.path.abspath(stored)).resolve(strict=True)
        check(resolved == project.parent / expected[2:] and resolved.is_file(), "Incorrect relink")
        check((strip.frame_final_start, strip.frame_final_duration) == (1, 24) and not strip.mute,
              "Unexpected strip timing or mute")
    check(not audio.sound.packed_file, "Expected external audio")
    # Hash decoded pixels, excluding container metadata such as timestamps.
    frames = []
    for index in range(1, 25):
        scene.frame_set(index)
        scene.render.filepath = str(output / "frame.png")
        check(bpy.ops.render.render(write_still=True) == {"FINISHED"}, "Frame render failed")
        image = bpy.data.images.load(scene.render.filepath, check_existing=False)
        check(tuple(image.size) == (320, 180), "Unexpected render size")
        pixels = array("f", [0]) * len(image.pixels)
        image.pixels.foreach_get(pixels)
        check(max(pixels[0::4]) > 0.05, f"Blank render at frame {index}")
        frames.append(hashlib.sha256(pixels).hexdigest())
        bpy.data.images.remove(image)
    check(bpy.ops.sound.mixdown(filepath=str(output / "audio.wav"), container="WAV",
                                codec="PCM", channels="MONO", format="S16", mixrate=48000)
          == {"FINISHED"}, "Audio mixdown failed")
    (output / "check.json").write_text(json.dumps({
        "blender": bpy.app.version_string, "video": video.filepath,
        "audio": audio.sound.filepath, "frames": frames,
    }))
else:
    raise ValueError("Unknown worker mode")
