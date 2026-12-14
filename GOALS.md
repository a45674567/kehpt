# Goals and standing instructions

Read this file, then `HANDOVER.md`, at the start of every session on this project, before changing anything.

## Project goal

Kehpt (renamed from Fixxer at v0.3.0) is a local-first, open-source AI photo culling and hash-verified card-ingest tool. It runs on the user's machine with no subscriptions, cloud uploads or black-box decisions. Originals and foreign sidecars are never modified.

## Standing instructions for Claude

1. **ALWAYS deliver exactly these 3 files at the end of every round of changes. This is the user's rule, stated explicitly:**
   1. `GOALS.md` (this file), as a separate file
   2. `HANDOVER.md`, as a separate file
   3. a zip of the project so far, named `kehpt-progress-<major>-<NN>.zip` and counting up from the last one (for example `kehpt-progress-0-09.zip`)

   Send all three every time, even when a round only touches one of them. Never send the zip alone. Do not substitute `README.md` or `CHANGELOG.md` for any of them (they stay inside the zip).
2. Rewrite `HANDOVER.md` at the end of every round so it describes the project as it stands after that round. A new session must be able to carry on from the three files alone.
3. Update `README.md` and `CHANGELOG.md` in the same round as any user-visible change.
4. Run the full test suite before delivering (`KEHPT_FACE_BACKEND=opencv pytest -q`) and report the pass count in `HANDOVER.md`.
5. Keep the zip clean: no `__pycache__`, `.pytest_cache` or `*.egg-info`.
6. If this list is wrong or incomplete, the user will correct it here, and this file wins over anything remembered elsewhere.
