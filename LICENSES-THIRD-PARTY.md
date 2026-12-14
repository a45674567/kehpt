# Third-party software

Kehpt's source uses the MIT license. Dependencies retain their own licenses.
The wheel declares dependencies and contains no model weights or commercial assets.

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
