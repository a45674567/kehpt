# Open Media List 0.5.1 · Repository integration

**For an editor or asset manager, start one `sh oml session` process and reuse it.** It accepts a request per line and returns one receipt per line. It verifies the list, checks the selected revision and retrieves missing content in a single git-annex batch. A plain recipient can still work with Python alone.

This is a Linux integration kit for the unchanged [0.5 format](SPECIFICATION.md). It includes the reference reader, examples, a DataLad dataset creator, git-annex delivery, a local application interface and [benchmarks](comparison/README.md). The earlier 0.5 developer kit retains the C++ and Rust implementations, conversions and governance material.

| Need | Command | How it works |
|---|---|---|
| All installed git-annex commands | `sh oml annex ...` | Executes `git annex` directly with the original arguments, environment and streams. |
| All installed DataLad commands and extensions | `sh oml datalad ...` | Executes `datalad` directly. Use the native CLI for subdatasets, siblings, publishing and trusted run history. |
| Import a complete list | `sh oml dataset ...` | Creates a new DataLad dataset, commits the exact list to Git, stores media with SHA256E and rechecks the saved objects. |
| Check availability | `sh oml plan ...` | Reads the selected graph, the commit and the index without fetching. |
| Recover and keep a local cache | `sh oml recover ...` | Uses git-annex for missing keys and publishes verified ordinary files. |
| Deliver without populating the cache | `sh oml recover ... --direct` | Reads missing objects from a trusted, explicitly authorised local source. |
| Integrate an editor | `sh oml session` | Reuses Python over local pipes. Only plan and recover are accepted. |
| Work without Git | `sh oml local ...` | Offline reader, planner, verifier and recovery. See the [one-page guide](Recovery.pdf). |

## Requirements

Run from the extracted kit. The shell launcher accepts `sh oml` even when the archive extractor strips executable permissions. Ordinary-file operations need Python 3.10+ on POSIX. Repository integration needs Linux with no-replace rename, a current Git supporting `git cat-file --batch-check` with `%(objectmode)`, and [git-annex](https://git-annex.branchable.com/install/) with `get --batch-keys`. Install [DataLad](https://handbook.datalad.org/en/latest/intro/installation.html) for dataset commands. The project uses these separately installed applications. Upstream code and executable distributions are excluded. [Licences and sources](datalad/README.md#sources-and-licensing) cover redistribution considerations.

The native commands have ordinary user permissions. Commands for deletion, remote operations and recorded command execution carry their native risks. Only pass operator-approved arguments. Never take a native command or a session request from a media file. The guarded delivery commands accept trusted local repositories with stable configurations and an absolute local remote. They implement a narrower contract than the native applications. Read [the adapter limits](annex/README.md#limits) before using them.

## Try a two-card handover

Use a private working directory with Git author identity configured. The demo creates new directories. Supply unused names on repeat runs. The original files remain in place.

```sh
sh oml local validate examples/Two-Cards.ml
sh oml dataset examples/Two-Cards.ml --alias media \
  --data examples/complete/data --out archive
sh oml datalad clone "$PWD/archive" receiver
# Use the configured identity locally in these two demo repositories.
for repo in archive receiver
do
  git -C "$repo" config --local user.name "$(git -C "$repo" config user.name)"
  git -C "$repo" config --local user.email "$(git -C "$repo" config user.email)"
done
PIN=$(git -C archive rev-parse HEAD)
sh oml plan receiver/Project.ml --repo receiver --alias media \
  --commit "$PIN" --select data/cut.otio
sh oml recover receiver/Project.ml --repo receiver --alias media \
  --commit "$PIN" --select data/cut.otio --from origin \
  --audit --paired-xml --out delivered
sh oml local verify receiver/Project.ml --select data/cut.otio \
  --store media=delivered/data
```

The result is four ordinary files totalling 114,265 bytes. A second recovery with another output name works from cache without `--from`. Use `--direct` with `--from origin` on a fresh clone to test delivery without caching. Git-annex may require repository-local author settings because the recovery adapter ignores global Git configuration. For an external handover, authenticate the expected commit and list separately. The list's seal alone cannot establish authorship.

The dataset creator accepts a complete external list with one unversioned copy per file at the chosen alias. Relative keys must map directly into data/. Use trusted directories and a trusted DataLad installation. The creator stages a fresh repository beside the requested destination. No existing dataset is replaced. Plan for space to hold the imported media. Use native DataLad commands for additional revisions and [trusted replay](datalad/README.md).

## Connect an application

The following Python example uses the receiver and PIN from above. Launch from the kit root. Keep the child open to issue further requests. The supported arguments are identical to the corresponding command, beginning with `plan` or `recover`. Paths are relative to the session's working directory.

```python
import json, subprocess

pin = subprocess.check_output(["git", "-C", "archive", "rev-parse", "HEAD"], text=True).strip()
common = ["receiver/Project.ml", "--repo", "receiver", "--alias", "media",
          "--commit", pin, "--select", "data/cut.otio"]
with subprocess.Popen(["sh", "oml", "session"], stdin=subprocess.PIPE,
                      stdout=subprocess.PIPE, text=True) as worker:
    def request(args):
        worker.stdin.write(json.dumps(args) + "\n")
        worker.stdin.flush()
        result = json.loads(worker.stdout.readline())
        if not result["ok"]:
            raise RuntimeError(result)
        return result

    plan = request(["plan", *common])
    receipt = request(["recover", *common, "--from", "origin", "--audit",
                       "--paired-xml", "--out", "session-delivery"])
    assert receipt["published"] and receipt["audit"]["ok"]
    worker.stdin.close()
```

The session opens no network listener. Requests run sequentially. The worker repeats manifest, pin and index checks for every request. It runs no DataLad process on that path. If a worker closes before receipt, inspect the destination before retrying. A failed delivery can leave objects in the annex cache. See [verification results](evidence/tests.log), the [session and dataset trial](evidence/integration.json), and [offline handover](evidence/handover.json).

## Verify and reproduce

```sh
sha256sum -c SHA256SUMS
python3 -B -S -m unittest discover -s annex -v
python3 -B -S tests/integration.py
python3 -B -S tests/handover.py
python3 -B -S datalad/check.py
python3 -B -S -m unittest discover -s tests -v
python3 -B -S conformance/run.py
node node/conformance.mjs
```

The general tests and Node conformance run require Node 18+. The live trials create disposable synthetic repositories. A skipped suite indicates missing prerequisites. Verify archive origin separately.
