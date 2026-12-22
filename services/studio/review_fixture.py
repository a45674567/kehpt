"""Run the same review scenarios against the reference or a Rust process."""

import json
import os
import selectors
import signal
import subprocess
from contextlib import contextmanager

import httpx
from fastapi.testclient import TestClient

import review


@contextmanager
def native(vault):
    # These are the only optional settings the identity tests need. Serve with
    # an empty PATH so accidental calls to a Python service cannot pass.
    env = {
        key: value
        for key, value in os.environ.items()
        if key.startswith("KEHPT_OIDC_") or key == "KEHPT_SCIM_SECRET"
    }
    with subprocess.Popen(
        [os.environ["KEHPT_REVIEW_BIN"], "--vault", vault.root, "serve", "--port", "0"],
        env=dict(env, PATH=""),
        stdout=subprocess.PIPE,
    ) as process:
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(process.stdout, selectors.EVENT_READ)
                if not selector.select(timeout=15):
                    raise TimeoutError("Review server did not start")
            address = json.loads(process.stdout.readline())["url"]
            assert address.startswith("http://127.0.0.1:")
            yield address
        finally:
            process.send_signal(signal.SIGINT)
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
                raise
            if process.returncode:
                raise RuntimeError("Review server exited unexpectedly")


def application(case, vault):
    if os.getenv("KEHPT_REVIEW_BIN"):
        return case.enterContext(native(vault))
    return review.app(vault)


def client(api, **kwargs):
    if isinstance(api, str):
        return httpx.Client(base_url=api, trust_env=False, timeout=30, **kwargs)
    return TestClient(api, **kwargs)
