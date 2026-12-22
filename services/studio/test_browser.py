"""Isolated real-browser smoke test. Uses temporary media on a loopback socket."""

import os
import socket
import tempfile
import threading
import time
from pathlib import Path

import demo
import review
import uvicorn
from store import Vault


def until(page, predicate):
    # Poll through the browser driver. Keep the page's restrictive CSP active.
    for _ in range(100):
        if page.evaluate(predicate):
            return
        page.wait_for_timeout(50)
    raise AssertionError((predicate, page.locator("#help").text_content()))


def test():
    from playwright.sync_api import expect, sync_playwright

    with tempfile.TemporaryDirectory() as root:
        parent = Path(root)
        v = Vault(parent / "vault")
        rev, fid, old, ref = demo.comparison(v, parent)
        invitation = review.invite(
            v,
            rev,
            [fid],
            "approver",
            brand="Kehpt · Colour review",
            comparisons=[(fid, old, ref)],
        )
        single = review.invite(v, rev, [fid], "viewer")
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
                cases = [
                    (1280, "dark", "Keep this shot in colour."),
                    (390, "light", "Check the transition."),
                    (800, "light", "Lift the shadows slightly."),
                ]
                for n, (width, mode, message) in enumerate(cases, 1):
                    context = browser.new_context(
                        viewport={"width": width, "height": 890},
                        color_scheme=mode,
                        contrast="more" if width < 500 else "no-preference",
                    )
                    page = context.new_page()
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
                    if width == 800:
                        page.add_style_tag(content="html{font-size:200%}")
                    page.focus("#reference")
                    page.keyboard.press("ArrowDown")
                    until(page, "referenceMovie.readyState>=2 && referenceMovie.muted")
                    page.locator("#movie").evaluate("m=>{m.currentTime=1.2}")
                    until(
                        page,
                        "!referenceMovie.seeking && Math.abs(referenceMovie.currentTime-1.2)<0.02",
                    )
                    page.locator("#movie").evaluate(
                        "m=>{m.playbackRate=1.25;return m.play()}"
                    )
                    until(
                        page,
                        """!referenceMovie.paused && referenceMovie.currentTime>1.65 &&
                        referenceMovie.playbackRate===1.25 && Math.abs(referenceMovie.currentTime-movie.currentTime)<0.1""",
                    )
                    page.locator("#movie").evaluate("m=>m.pause()")
                    until(
                        page,
                        "referenceMovie.paused && Math.abs(referenceMovie.currentTime-movie.currentTime)<0.02",
                    )
                    assert (
                        page.evaluate("document.documentElement.scrollWidth") <= width
                    )
                    current = page.locator("#preview").bounding_box()
                    reference = page.locator("#side .screen").bounding_box()
                    if width == 390:
                        assert reference["y"] >= current["y"] + current["height"]
                    else:
                        assert reference["x"] >= current["x"] + current["width"]
                    page.click("#now")
                    page.locator("#body").fill(message)
                    page.click("button[value=comment]")
                    note = page.locator("article").filter(has_text=message)
                    note.wait_for()
                    note.get_by_role("button", name="Agree", exact=False).click()
                    expect(
                        page.locator("article.activity button:has-text('Agree on')")
                    ).to_have_count(n)
                    note.get_by_role("button", name="Resolve on comment").click()
                    note.get_by_role("button", name="Reopen on comment").wait_for()
                    page.reload()
                    note.get_by_role("button", name="Reopen on comment").click()
                    note.get_by_role("button", name="Resolve on comment").wait_for()
                    page.select_option("#reference", "0")
                    until(page, "referenceMovie.readyState>=2")
                    note.locator("button").first.click()
                    until(
                        page,
                        "referenceMovie.paused && referenceMovie.currentTime>1 && Math.abs(referenceMovie.currentTime-movie.currentTime)<0.02",
                    )
                    if output := os.getenv("KEHPT_TEST_SCREENSHOTS"):
                        until(
                            page,
                            "!movie.seeking && !referenceMovie.seeking && movie.readyState>=3 && referenceMovie.readyState>=3",
                        )
                        page.mouse.move(1, 1)
                        page.wait_for_timeout(1650)
                        page.screenshot(
                            path=Path(output) / f"comparison-{width}.png",
                            full_page=True,
                        )
                    page.select_option("#reference", "")
                    assert page.locator("#side").is_hidden()
                    assert not page.locator("#referenceMovie").get_attribute("src")
                    page.click("#approve")
                    expect(
                        page.locator("article button:has-text('· approve')")
                    ).to_have_count(n)
                    until(
                        page,
                        "document.querySelector('#decision').textContent.startsWith('Approved')",
                    )
                    if width == 1280:
                        other = page.context.new_page()
                        other.goto(address + single["fragment"])
                        other.click("#login button")
                        other.wait_for_selector("#layout")
                        assert other.locator("#compare").is_hidden()
                        assert other.locator("#compose").is_hidden()
                        page.click("#refresh")
                        page.wait_for_selector("#login")
                        assert page.locator("#layout").is_hidden()
                        other.close()
                        page.goto(address + invitation["fragment"])
                        expect(page.locator("#token")).to_have_value(
                            invitation["fragment"][1:]
                        )
                        page.click("#login button")
                        page.wait_for_selector("#layout")
                    page.click("#leave")
                    page.wait_for_selector("#login")
                    assert not errors, errors
                    context.close()
                browser.close()
        finally:
            server.should_exit = True
            thread.join(10)
            sock.close()
    print("Comparison, threads, approval and sign-out passed at 390, 800 and 1280px.")


if __name__ == "__main__":
    test()
