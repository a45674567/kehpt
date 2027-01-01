# Make a film from a shoot

In [Desktop RC 11](../README.md#downloads), choose **☰ → More tools → Proofs, Film and Batch Delivery**. Photo films first shipped in RC 10.

## Deliver a photo film

1. Open a culled shoot and choose **Deliver → Film**. Set a minimum rating or leave **Any** selected to include all keepers.
2. Pick a canvas, frame rate and seconds per shot. Use **Dissolve frames** for the overlap and **Push in** for a slow zoom. By default, the whole photo fits inside the frame. **Crop to fill the canvas** can cut off the edges.
3. Choose **Create Film Folder…** and give the film a new name outside the shoot. Kehpt renders the photos in capture order with saved Develop edits. Your originals remain unchanged.
4. Choose **Contact Sheet** for up to 12 evenly spaced samples. Select a tile or set the frame number, then click **Preview Frame**. To return later, choose **Open Film…**, select `film.json` and click **Check Project**. The first frame is zero.
5. Optionally choose **Add Recording…** and select a WAV, FLAC, AIFF or MP3 file. The recording starts at frame zero. Kehpt trims long recordings and pads short ones with silence. The recording stays outside the project. On main you can also [preview the sound](#preview-a-recording) before rendering.
6. Select **H.264** for a broadly playable MP4, **HEVC** for an HEVC MP4 or **ProRes** for a MOV. Choose **Render Movie…** and save to a new file. Kehpt leaves existing outputs alone.

Project creation, validation and photo previews work offline in Rust. Movie export requires a local FFmpeg build with the chosen encoder (`libx264`, `libx265` or `prores_ks`). Choose the executable under **Film tools**, put it on PATH or set `KEHPT_FFMPEG` to its absolute path.

## Keep an editable copy

Move the whole film folder together. It contains a [Bloodshot](https://github.com/anomalyco/bloodshot) v1 timeline, numbered RGB PNGs under `media/` and a `media.sha256.json` checksum list. The PNGs are snapshots of your edits. Create a new project to include later changes to the shoot. Run **Check Project** before sharing to verify every image against the list. Anyone with the folder can see the pictures.

The same workflow is available from the terminal.

```sh
kehpt film create ./shoot ./cut --min-stars 4 --size 1920x1080 --fps 24 --seconds 3 --zoom 8 --dissolve 12
kehpt film check ./cut/film.json
kehpt film sheet ./cut/film.json ./storyboard.png --count 12
kehpt film still ./cut/film.json ./opening.png --at 0
kehpt film render ./cut/film.json ./review.mp4 --codec h264
kehpt film render ./cut/film.json ./first-second.mov --codec prores --from 0 --to 24 --audio ./voice.wav
```

Use `--order 8,2,19` on creation to include specific eligible keeper IDs in that order. Use `--originals` to skip Develop edits or `--cover` to fill the canvas. The CLI defaults to hard cuts. A dissolve can last up to half a shot. Two 72-frame shots with a 12-frame overlap produce 132 frames. Render ranges include the first frame and exclude the end frame. The result reports the frame count and SHA-256 of the saved movie.

Kehpt reads a subset of the Bloodshot format. Copy the JSON beside the original before editing it. Clip `at` and `duration` use frames, `in` is zero, and higher tracks appear on top. Set `fit` to `contain` or `cover`. The `transform` object accepts linear keyframes for `scale_x`, `scale_y`, `tx`, `ty` and `opacity`. Keyframe times are relative to the start of the clip. For example, the following fades a clip in over 12 frames.

```json
{"opacity":[{"at":0,"value":0},{"at":12,"value":1}]}
```

Photo projects support relative 8-bit RGB PNGs, markers, up to 1,000 clips, four simultaneous layers and one hour at an integer 1–60 fps. Use even canvas dimensions from 16 to 4096 pixels per side and at most 4096 × 2160 pixels total. Kehpt rejects unsupported project features so you can choose a suitable renderer.

## Camera frame rates on main

In a source build, choose **Frame rate** under **Deliver → Film**. For a photo film going into a video edit, match the delivery timeline. For mixed footage, choose the rate you want in the finished movie. **Cut existing media with Bloodshot** uses the same choice when creating a linked project. Check the elapsed time and frame rate below the playhead after opening a film.

| Desktop and CLI label | Exact rate in the project |
| --- | --- |
| 23.976 | `24000/1001` |
| 29.97 | `30000/1001` |
| 47.952 | `48000/1001` |
| 59.94 | `60000/1001` |

The CLI accepts either column for `--fps`. Whole rates from 1 to 60 still work. In the JSON file, use the exact fraction or a whole number. For example, 30 frames at 29.97 fps last 1.001 seconds. The clock shows elapsed minutes, seconds and milliseconds.

```sh
kehpt film create ./shoot ./photos --fps 29.97 --seconds 3
kehpt film assemble mixed.json arrival.mp4 ceremony.mp4 --fps 30000/1001
```

In native photo films, Kehpt rounds each cut to the nearest frame on the timeline. Individual shots can vary by one frame to keep the total duration close to the requested time. A dissolve still shortens each join by its exact frame count. Audio uses the same cut boundaries for adjacent ranges. Linked video projects use Bloodshot’s own timing and audio.

## Cut linked footage with Bloodshot

For trusted files only. The external CLI can read linked media outside the project and use external renderers. Install [Bloodshot](https://github.com/anomalyco/bloodshot) separately and choose it under **Film tools**, put it on PATH or set `KEHPT_BLOODSHOT` to its absolute path. Its own dependencies, including FFmpeg on PATH, must be available to that process.

Expand **Cut existing media with Bloodshot** and choose files, or open a trusted timeline and enable **Use Bloodshot for advanced timelines**. An assembled project links the source files. Keep those files in place. To control cut order precisely, supply them in sequence on the command line.

```sh
kehpt film assemble sequence.json arrival.mp4 ceremony.mp4 --size 1920x1080 --fps 24
kehpt film check sequence.json --bloodshot
kehpt film inspect sequence.json --at 3
printf '%s\n' '[{"op":"marker","name":"intro","at":3}]' > edits.json
kehpt film apply sequence.json edits.json revision.json
kehpt film still revision.json preview.png --at 3 --bloodshot
kehpt film render revision.json cut.mp4 --bloodshot
```

**Apply** writes a new JSON file beside the original to preserve relative paths. Advanced projects use their own audio. Kehpt delegates these commands to the installed CLI and includes no Bloodshot runtime, compiler or scene editor.

On Linux, Bloodshot 0.1.1 validated a Kehpt photo project, inspected layers and applied edits. Video-only preview and export worked with FFmpeg 9.1. FFmpeg 7.1 lacked the required `reset_sar` option. The standalone Bloodshot 0.1.1 build reported an unavailable `_project-render` command on image timelines. Leave **Use Bloodshot for advanced timelines** off for Kehpt photo films.

## Shot timeline on main

The following controls need a source build. Create or check a native film to load its shots. Drag the playhead or use **Previous Shot** and **Next Shot** to move between cuts. Overlapping shots appear on separate rows. The text below the timeline identifies the active shots and their track numbers. Choose **Preview Frame** to render the current frame.

Choose **Set Start** at the first wanted frame and **Set End** at the last. Rendering includes both frames. **Full Film** clears the range. Opening or rechecking a project resets it too. The command line uses an exclusive end, so frames 8 through 19 correspond to `--from 8 --to 20`.

### Play a selected range

Choose **Play** or press **Space** to watch the photo film from the current frame. **Pause** holds the picture. Press **Play** again to resume. If the playhead is outside your range or on its last frame, playback starts at the range’s first frame. Move the playhead or change either endpoint to pause.

The preview shows framing, push-ins and dissolves at up to 640 pixels on the long edge. Loading a new photo can slow playback. Choose **Preview Frame** to check the full canvas. Silent playback uses the built-in photo renderer and requires no external tools. Advanced Bloodshot timelines still use single-frame previews.

### Preview a recording

Choose **Add Recording…**, select your recording and turn on **Preview sound** next to **Play**. Use **Space** to play or pause a selected range or an unsaved draft. If you start ten seconds into the film, the recording starts ten seconds in too. A short recording ends in silence. Turning off **Preview sound** keeps the recording in your movie. Choose **Remove** to export without it.

Sound preview needs local FFmpeg and FFplay executables. Select each one under **Film tools**, put both on PATH or set `KEHPT_FFMPEG` and `KEHPT_FFPLAY` to their absolute paths. FFmpeg reads your recording and sends stereo audio to FFplay in the background. The pictures follow the audio clock. If a picture falls more than a quarter second behind, the preview stops. Turn off sound to continue at a slower pace, or render a short range to judge final timing.

### Edit shot timing and tracks

In **Deliver → Film**, create or check a photo film and choose **Edit Shots…**. When several shots overlap, the editor starts with the one on the highest track. Click a block, use **Previous** and **Next**, or enter a shot number to select another.

- **Start** sets the first frame. **Length** sets how many frames the shot lasts. A shot starting at frame 12 with a length of 8 ends on frame 19.
- **Track** sets the layer order. A higher track covers lower ones. You can swap several shots before saving. Two shots cannot overlap on one track, and at most four can overlap across tracks.
- Moving a shot carries its effects with it. Shortening a shot can cut off its zoom or fade. Other shots, markers and the recording stay on the original clock. Uncovered gaps appear black.
- **Play Draft** or **Space** previews the cut from the selected shot. **Reset Shot** restores just that shot. **Cancel** discards the draft.

Choose **Save Revision…** and give the new JSON file a unique name beside the original. Both timelines share the same pictures. Kehpt checks the pictures before saving, opens the new cut and clears the export range. Shot numbers stay fixed while editing and follow chronological order again after saving. If the source timeline or checksum list changed, cancel the draft and check the project again.

For the CLI, copy the `revision` value from `kehpt film check ./cut/film.json` into a file named `changes.json`. Each entry uses a one-based shot number from the checked timeline, a zero-based starting frame, a positive duration and a track number.

```json
{
  "revision": "REPLACE_WITH_CHECKED_REVISION",
  "shots": [
    {"shot": 1, "at": 0, "duration": 48, "track": 0},
    {"shot": 2, "at": 40, "duration": 48, "track": 1}
  ]
}
```

Run `kehpt film revise ./cut/film.json changes.json ./cut/Revision.json`. The command writes only the new timeline. Keep both versions beside the same media folder.

## Send an editable film on main

In **Library → Open Media List**, choose **Export Photo Film…** and open the generated `film.json` or a saved revision. Choose a new output folder and select **Preview Export**. Check the list and click **Confirm Export**. Send the entire output folder. The recipient can open `Project.ml` and restore `data/film.json` with all its dependencies. For a revision, use its filename instead. The package includes only the chosen timeline.

```sh
kehpt film package Cut/film.json Delivery --dry-run
# Replace TOKEN with planToken from the preview.
kehpt film package Cut/film.json Delivery --expect TOKEN
kehpt oml restore Delivery/Project.ml Recovered --select data/film.json
kehpt film check Recovered/data/film.json
```

A native package contains the timeline, the checksum list and every numbered PNG used by its shots. Anyone receiving it can see the developed pictures. The exporter rejects altered pictures, unsupported layouts and unused media entries. It skips other files in the folder. A separate recording, camera originals, private project database and linked Bloodshot footage are outside this format. Send a rendered movie if sound is part of the review.
