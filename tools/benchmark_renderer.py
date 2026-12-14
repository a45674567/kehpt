"""Measure one synthetic RGB render per process. Excludes RAW decoding and JPEG encoding."""

import argparse
import json
import sys
import time

from PIL import Image

from kehpt import native


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("width", type=int)
    parser.add_argument("height", type=int)
    args = parser.parse_args()
    size = args.width, args.height
    if min(size) < 1 or max(size) > 200000 or args.width * args.height > 250000000:
        parser.error(
            "Choose positive dimensions up to 200000 pixels and 250 megapixels total."
        )
    image = Image.new("RGB", size, (112, 162, 178))
    settings = {"grain": 32, "shadows": 65, "vignette": -50, "highlights": -40}
    start = time.monotonic()
    output = native.finish(image, settings)
    elapsed = time.monotonic() - start
    result = {
        "size": size,
        "seconds": round(elapsed, 3),
        "settings": settings,
        "center": output.getpixel((args.width // 2, args.height // 2)),
    }
    if sys.platform in ("linux", "darwin"):
        import resource

        peak = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
        result["host_peak_mib"] = round(
            peak / (1024 if sys.platform == "linux" else 1024**2), 1
        )
    print(json.dumps(result))


if __name__ == "__main__":
    main()
