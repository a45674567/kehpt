# Third-party software and redistribution

Kehpt's original source uses the [MIT license](LICENSE) (SPDX identifier `MIT`). Retain the notices below when redistributing third-party code. The desktop installers include a dependency list, license texts and the LibRaw sources and build instructions. The Python reference package declares its dependencies separately and ships without model weights.

- [LightCraft and craft-libs](#lightcraft-rendering-code) supply rendering and interface code under MIT.
- [Rust application](#rust-application) lists native dependencies and optional tools.
- [Desktop packages](#desktop-packages) describes the user interface libraries and the replaceable LibRaw library under LGPL 2.1.

## Open Media List review materials

The [OML working draft and kits](standards/open-media-list/README.md) are separate review materials. Their [rights review](standards/open-media-list/governance/CHARTER.md#rights-review-before-distribution) remains open. No additional licence grant is made here. This development branch now links the OML Rust reader and includes the necessary Rust source in the source distribution. Resolve rights before publishing this branch or any app artifacts. The optional workspace uses separately installed FFmpeg, rclone, ExifTool, FastAPI, Uvicorn, HTTPX and optionally PyJWT with cryptography. None of those executables, environments, test credentials or external model weights ship in the source archive.

## Browser tests

The Linux checks use [Playwright Core](https://github.com/microsoft/playwright) under [Apache-2.0](https://github.com/microsoft/playwright/blob/main/LICENSE) with a separately installed Chrome or Chromium. Only the test runner needs Node.js and Playwright. Desktop packages exclude both.

## Python reference

| Component | Use | Project license |
| --- | --- | --- |
| [Waitress](https://github.com/Pylons/waitress) | Loopback WSGI server | ZPL 2.1 |
| [Flask](https://github.com/pallets/flask), [Jinja](https://github.com/pallets/jinja), [Click](https://github.com/pallets/click) | Web views, static proof rendering and CLI | BSD-3-Clause |
| [Pillow](https://github.com/python-pillow/Pillow) | Previews, colour management and JPEG output | MIT-CMU |
| [rawpy](https://github.com/letmaik/rawpy) | RAW decoding | MIT wrapper, LibRaw under LGPL-2.1 or CDDL-1.0 |
| [ImageHash](https://github.com/JohannesBuchner/imagehash) | Perceptual hashing | BSD-2-Clause |
| [NumPy](https://github.com/numpy/numpy), [SciPy](https://github.com/scipy/scipy) | Numerical operations | BSD-3-Clause |
| [OpenCV contrib](https://github.com/opencv/opencv-python) | Image analysis and Haar detector | MIT package scripts, Apache-2.0 OpenCV, separate third-party notices in the distribution |
| [piexif](https://github.com/hMatoba/Piexif) | EXIF parsing | MIT |
| [tqdm](https://github.com/tqdm/tqdm) | Progress display | MPL-2.0 and MIT |
| [MediaPipe](https://github.com/google-ai-edge/mediapipe) | Face landmarks | Apache-2.0 software |
| [ONNX Runtime](https://github.com/microsoft/onnxruntime) and [scikit-learn](https://github.com/scikit-learn/scikit-learn) | Optional inference and training | MIT and BSD-3-Clause respectively |
| [Tokenizers](https://github.com/huggingface/tokenizers) and [Hugging Face Hub](https://github.com/huggingface/huggingface_hub) | Optional model runtime dependencies | Apache-2.0 |
| [faster-whisper](https://github.com/SYSTRAN/faster-whisper), [CTranslate2](https://github.com/OpenNMT/CTranslate2) and [Silero VAD](https://github.com/snakers4/silero-vad) | Local transcription and voice detection | MIT |
| [PyAV](https://github.com/PyAV-Org/PyAV) | Optional audio decoding | BSD-3-Clause. Check the FFmpeg libraries in the specific wheel. |

Explicit optional setup retrieves [Xenova CLIP ViT-B/32](https://huggingface.co/Xenova/clip-vit-base-patch32/tree/6b7c523703ae26e39be4b03774966f8571c7f523) and [Systran faster-whisper-tiny](https://huggingface.co/Systran/faster-whisper-tiny/tree/d90ca5fe260221311c53c58e660288d3deb8d356) from Hugging Face. Both model repositories declare MIT. Revisions and individual SHA-256 digests are pinned in `kehpt/models.py`. The faster-whisper dependency includes its own VAD model. Check upstream notices before bundling any dependencies or weights.

The optional [Face Landmarker](https://ai.google.dev/edge/mediapipe/solutions/vision/face_landmarker) task is downloaded from Google's model storage by explicit setup. Its SHA-256 is pinned in `kehpt/models.py`. The software license alone does not establish redistribution rights to the model. Review the model terms and the notices for native libraries before distributing bundled installers. For optional culling embeddings users supply their own compatible ONNX models and are responsible for the terms of those models. ExifTool is an external executable and is not bundled.

Optional [FFprobe](https://ffmpeg.org/ffprobe.html) is invoked as a user-installed executable. FFmpeg builds vary by configuration and may use LGPL or GPL terms. No FFmpeg binaries are distributed here.

## LightCraft rendering code

The native workspace adapts vector drawing primitives and a subset of the hand-drawn icons from [LightCraft icons.rs](https://github.com/storytold/lightcraft/blob/main/crates/ui-egui/src/icons.rs) under the MIT option below. Kehpt supplies its own controls, layout and additional icons.

The Rust editor stage in `crates/lib/kehpt-render/src/lightcraft.rs` adapts the following upstream source under the MIT option. Changes isolate the SDR stages, use Kehpt's setting ranges and RGB8 row input, combine fixed shadow and highlight adjustments with four adjustable curve regions, apply Kehpt’s colour grading after the curve, convert sRGB to linear light for the vignette and implement a fixed-seed value grain pass. No upstream branding, photographs, camera tables or model weights are included.

- [LightCraft 1d18535, pipeline finish.rs](https://github.com/storytold/lightcraft/blob/1d185351734aef04deafa9804d3748249a745082/crates/pipeline/src/finish.rs) for smooth interpolation, vignette shape, highlight protection and the two-octave value grain path.
- [LightCraft b752b5f, pipeline colorops.rs](https://github.com/storytold/lightcraft/blob/b752b5f0501d4a4b956d245e9b40757821c8f2e8/crates/pipeline/src/colorops.rs) and [craft-libs b2d2a1e, colorops.rs](https://github.com/storytold/craft-libs/blob/b2d2a1e948c43d95aa769d4f0a06fe6b869edc39/crates/develop/src/colorops.rs) for vibrance, warm-hue protection and eight-band colour mixing. [Band centres](https://github.com/storytold/craft-libs/blob/b2d2a1e948c43d95aa769d4f0a06fe6b869edc39/crates/develop-model/src/settings.rs) use the same hue anchors. Kehpt’s `crates/lib/kehpt-render/src/colour.rs` converts sRGB directly to Oklab, interpolates between the two adjacent bands and clips the SDR output to sRGB. The optional [desktop shader](kehpt-native/src/darkroom/pictures/gpu/mixer.glsl) implements the same calculations in GLSL with band parameters from the Rust renderer. The black-and-white mixer uses the same hue weights with a separate brightness adjustment that fades towards neutral colours, black and white.
- LightCraft's pinned craft-libs revision b2d2a1e. [ParametricCurve](https://github.com/storytold/craft-libs/blob/b2d2a1e948c43d95aa769d4f0a06fe6b869edc39/crates/develop/src/curve.rs) and [grain_noise](https://github.com/storytold/craft-libs/blob/b2d2a1e948c43d95aa769d4f0a06fe6b869edc39/crates/develop/src/finish.rs).

```
MIT License

Copyright (c) 2026 ArtCraft Team and the LightCraft contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
```
MIT License

Copyright (c) 2026 ArtCraft Team and the craft-libs contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Rust application

The native build includes Rust dependencies pinned in Cargo.lock and bundled SQLite. Native workflow packages include a dependency inventory and license texts from Cargo sources. The face, eye and smile classifier data in crates/desktop/kehpt/assets are numerical conversions of OpenCV 4.14.0 Haar cascade files. The original classifier notices are in OPENCV-LICENSES.txt and embedded in the licenses command.

The optional sensor preview uses [FlashRaw 0.6.0](https://github.com/ybouane/flashraw) and its core, formats, codecs and camera database crates under the MIT option of their MIT OR Apache-2.0 license. Copyright (c) 2026 Yassine Bouanane and FlashRaw contributors. The CPU build uses SIMD and Rayon. The desktop packages include the crate license texts. FlashRaw also uses zune-core 0.4.12, zune-jpeg 0.4.21 and zune-inflate 0.2.54 under the MIT option, copyright (c) 2023 zune-image developers. Their MIT terms are included in the packaged zune-core license.

The native program optionally loads separately installed LibRaw, MediaPipe Tasks 1.4.0 and ONNX Runtime libraries and invokes FFmpeg, FFprobe, curl and whisper.cpp command-line tools. These programs and the CLIP and Whisper weights are separate downloads. Speech setup pins the ggml-tiny.bin conversion from ggerganov/whisper.cpp at revision 5359861c739e955e79d9a303bcbc70fb988958b1.

The optional cloud browser invokes a separately installed [rclone](https://rclone.org/) executable under the [MIT licence](https://github.com/rclone/rclone/blob/master/COPYING). Kehpt does not bundle rclone or its provider plug-ins.

## Import workflow and Docker image

[Importal’s feature list](https://github.com/f3torrents/Importal/blob/0575f06c5e7463d130fed1a15d1c6bdf76067888/README.md) (GPL-3.0-or-later) inspired the optional JPEG filter and import naming controls. Kehpt uses its own Rust pairing, file naming and sidecar routines. No Importal code or artwork is included.

The Docker archive includes an Ubuntu 24.04 base. System packages retain their own terms under `/usr/share/doc/*/copyright`. The [Dockerfile](packaging/docker/Dockerfile) pins the base image digest. The Kehpt engine, LibRaw source, build scripts and notices come from the same Linux package as the desktop release. See `/opt/kehpt/notices` in the container.

## Desktop packages

The Linux AppImage includes the [AppImage type 2 runtime](https://github.com/AppImage/type2-runtime/tree/fedfad51acc2860b2916a1eef32ba4a500ff31ef) (MIT, copyright 2004–23 probonopd) and its statically linked dependencies under their respective licences. Use `./Kehpt-Linux-x86_64.AppImage --appimage-extract` to read `AppImage-LICENSE` and `AppImage-source.txt` under `squashfs-root/usr/lib/kehpt/notices/`. You can also replace LibRaw in the extracted tree and launch `./squashfs-root/AppRun`.

The desktop uses the default fonts from [epaint_default_fonts 0.31.1](https://docs.rs/crate/epaint_default_fonts/0.31.1/source/fonts/). Redistributors must retain the accompanying notices for Hack Regular (MIT and Bitstream Vera), Noto Emoji (SIL Open Font License 1.1), Ubuntu Light (Ubuntu Font Licence 1.0) and the emoji icon font (MIT). The browser pages use system fonts.

The desktop embeds Inter Regular and SemiBold from the Inter project under the [SIL Open Font License 1.1](kehpt-native/assets/fonts/OFL-Inter.txt). The fonts are unmodified. Desktop packages include `licenses/OFL-Inter.txt`.

The desktop window uses eframe and egui (MIT or Apache-2.0) and rfd (MIT). See the included dependency list and license directory for library notices. Desktop installers distribute LibRaw 0.22.0 as a separate shared library under LGPL 2.1. Copyright 2008–2025 LibRaw LLC. Kehpt extended the LibRaw C interface to expose the camera white balance option on 2026-12-15 and to read image dimensions, orientation, margins and DNG crop bounds on 2027-01-01. The notices directory includes LibRaw's copyright file, license, unmodified upstream source archive, the complete LGPL 2.1 extension `camera-wb.inc` and build scripts. The script `packaging/common/raw.sh` appends that file to `src/libraw_c_api.cpp` before compilation on all platforms. Windows completes compilation with `packaging/windows/windows.ps1`. Users may replace this library with a compatible build and may reverse engineer the application to debug modifications to the library. Changing a macOS bundle invalidates its code signature.

## Offline Places map

Made with [Natural Earth](https://www.naturalearthdata.com/about/terms-of-use/). The land outlines are public domain. The bundled path uses [1:110m land polygons, v5.1.2](https://github.com/nvkelso/natural-earth-vector/blob/v5.1.2/geojson/ne_110m_land.geojson), projected to a 36000 × 18000 equirectangular grid and rounded to hundredths of a degree. No online tiles or geocoding service are used.

## Studio models

The optional Rust command `kehpt setup --enhance` fetches two ONNX conversions. The application and installers contain no weights. See the pinned files and SHA-256 checks in [models.rs](crates/desktop/kehpt/src/models.rs). Review the model and runtime terms for your use.

- [SwinIR colour denoising, noise level 25](https://huggingface.co/Heliosoph/swinir-onnx/tree/a4a77e2c33c32cfa4f39953b2aa87afec7f34aef) from [SwinIR](https://github.com/JingyunLiang/SwinIR), Apache-2.0 upstream.
- [Real-ESRGAN general x4v3](https://huggingface.co/CoderViking/realesr-general-x4v3-onnx/tree/c6a971706797c7502945a2b4c4274fce4900d4ab) from [Real-ESRGAN](https://github.com/xinntao/Real-ESRGAN), BSD-3-Clause upstream.

## Photography workflow references

Kehpt implements these workflows independently in Rust. The table links to the exact revisions reviewed for licensing. This roadmap work incorporates no source, translations of source, assets or model bundles from these projects.

| Project | Licence reviewed | How Kehpt uses the reference |
| --- | --- | --- |
| [RustORamaGUI](https://github.com/Jarnold93/RustORamaGUI/blob/99ebdd85151ad51f1f86bd396a75dc0402f6a1fc/LICENSE) | MIT | Sequence alignment and merging workflows |
| [rclip](https://github.com/yurijmikhalevich/rclip/blob/618a52661b8b9ca96f24f339cd134a14295cdd3b/LICENSE) | MIT | Ranking a catalogue with images and words |
| [LocalSR desktop](https://github.com/HerRei/local-upscale/blob/ade64f71b76ff488844f4f5c7939ea6e9a6952e6/LICENSE) | AGPL-3.0-only with [additional terms](https://github.com/HerRei/local-upscale/blob/ade64f71b76ff488844f4f5c7939ea6e9a6952e6/LICENSE-EXCEPTIONS) | Local enhancement and detail previews |
| [Photoboggan](https://github.com/alexh3o/photoboggan/blob/4cc8cd80ef952acb22a35afa6b197f40698ef311/LICENSE) | GPL v3 | Progressive browsing and offline catalogue workflows |

For future code reuse from either MIT project, record the exact source files and revision, retain the upstream copyright and permission notice, and review dependencies separately. Keep LocalSR desktop and Photoboggan as workflow references. Translating their code into Rust would not remove its licence obligations. LocalSR's additional terms distinguish its desktop code, GPU runtime permissions, mobile app, plugins, photographs and model licences. Check the terms for each model and conversion independently of the surrounding software.

## Documentation photographs

The workspace screenshot shows NASA Apollo 11 lunar surface photographs AS11-40-5875, 5878, 5902, 5903, 5927 and 5931. Credit NASA. See [NASA media usage guidelines](https://www.nasa.gov/nasa-brand-center/images-and-media/). The photographs are examples for documentation and are not bundled in the application.
