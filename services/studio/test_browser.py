"""Isolated real-browser smoke test. Uses temporary media on a loopback socket."""

import os
import socket
import subprocess
import tempfile
import threading
import time
from pathlib import Path

import media
import review
import uvicorn
from store import Vault
from test_studio import BIN, sample


def test():
    from playwright.sync_api import sync_playwright

    with tempfile.TemporaryDirectory() as root:
        parent = Path(root)
        sample(parent)
        subprocess.run(
            [BIN, "oml", "export", "job.json", "pkg"],
            cwd=parent,
            capture_output=True,
            check=True,
        )
        v = Vault(parent / "vault")
        rev = v.publish(parent / "pkg/Project.ml")["revision"]
        media.index(v, rev)
        fid = media.search(v, rev, "private.mov")[0]["fid"]
        invitation = review.invite(v, rev, [fid], "approver")
        sock = socket.socket()
        sock.bind(("127.0.0.1", 0))
        address = f"http://127.0.0.1:{sock.getsockname()[1]}/"
        server = uvicorn.Server(
            uvicorn.Config(review.app(v), log_level="error", access_log=False)
        )
        thread = threading.Thread(
            target=server.run, kwargs={"sockets": [sock]}, daemon=True
        )
        thread.start()
        try:
            for _ in range(200):
                if server.started:
                    break
                time.sleep(0.05)
            assert server.started
            with sync_playwright() as p:
                browser = p.chromium.launch(
                    executable_path=os.getenv("CHROMIUM_BIN", "/usr/bin/chromium")
                )
                for width, mode in [(1280, "dark"), (390, "light")]:
                    page = browser.new_page(
                        viewport={"width": width, "height": 890},
                        color_scheme=mode,
                        contrast="more" if width < 500 else "no-preference",
                    )
                    page.set_default_timeout(5000)
                    errors = []
                    page.on(
                        "pageerror",
                        lambda error, bound=errors: bound.append(str(error)),
                    )
                    page.goto(address + invitation["fragment"])
                    page.click("#login button")
                    page.wait_for_selector("#layout")
                    for _ in range(60):
                        if page.locator("#movie").evaluate("v=>v.readyState") >= 1:
                            break
                        page.wait_for_timeout(80)
                    else:
                        raise AssertionError(
                            page.locator("#movie").evaluate("v=>v.error?.message")
                        )
                    assert page.url == address
                    assert (
                        page.evaluate("document.documentElement.scrollWidth") <= width
                    )
                    page.locator("#body").fill(f"Seen on {width}")
                    page.click("button[value=comment]")
                    page.get_by_text(f"Seen on {width}", exact=True).wait_for()
                    page.click("#approve")
                    page.wait_for_selector("article button:has-text('approve')")
                    page.click("#leave")
                    page.wait_for_selector("#login")
                    assert not errors, errors
                    page.close()
                browser.close()
        finally:
            server.should_exit = True
            thread.join(10)
            sock.close()
    print("Browser review, comment, approval and sign-out passed at 390px and 1280px.")


if __name__ == "__main__":
    test()
