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

The optional [Face Landmarker](https://ai.google.dev/edge/mediapipe/solutions/vision/face_landmarker) task is downloaded from Google's model storage by explicit setup. Its SHA-256 is pinned in `kehpt/models.py`. The software license alone does not establish redistribution rights to the model. Review the model terms and the notices for native libraries before distributing bundled installers. Users supply their own compatible ONNX models and are responsible for the terms of those models. ExifTool is an external executable and is not bundled.

Optional [FFprobe](https://ffmpeg.org/ffprobe.html) is invoked as a user-installed executable. FFmpeg builds vary by configuration and may use LGPL or GPL terms. No FFmpeg binaries are distributed here.
