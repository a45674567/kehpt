# DataLad and a portable media list

**Decision.** Offer DataLad as an optional tool for teams already using Git. Use its dataset history to record changes and replay trusted work. Keep the media list readable offline, with the creative relationships and recovery rules in the list itself. A recipient can inspect an exported list with the native reader alone. Obtaining the actual files still requires an accessible copy.

## What the experiment showed

Two local runs on Linux on 17 December 2026 UTC produced identical [result summaries](results.json). The [script](check.py) uses the supplied synthetic media, one disposable source dataset and two fresh clones. Counts below are logical file sizes. They exclude Git metadata and say nothing about network traffic or charges.

| Operation | Observed result |
|---|---|
| `datalad save` | Saved nine annexed files totalling 168,780 bytes, plus two ordinary Git lists. We explicitly selected SHA256E for the payloads. |
| `datalad clone` | No annex payload was present. Both lists matched the original bytes in Git and on disk. |
| Point the clone at a missing origin | Fetching the cut returned an error. Both lists still yielded the same four representation IDs using the native reader in a separate folder. |
| Restore origin and request only `data/cut.otio` | `datalad get` retrieved just the 5,374-byte edit. |
| Pass the four declared paths to `get` | The additional paths were B/C0001.MP4, B/C0001.XML and sound/tone.wav. All four files passed size and digest checks after copying to ordinary files. Total 114,265 bytes. The same-name clip on A stayed absent. |
| Record a checksum command and replay in a second clone | `datalad rerun --report HEAD` exposed the command, four explicit inputs, output, working directory and exit code. Replay fetched the four inputs and reproduced the exact receipt. Git HEAD stayed unchanged and the save status was `notneeded`. |

The explicit four-path request is the key result. DataLad can retrieve files named by an operator, a script or a previous run. The list supplied the edit-to-media dependency set, including the sidecar rule. The test used a declared selection with a known answer. It did not evaluate discovery in an unfamiliar edit. A repeated command with unchanged output left no new commit here. Record each custody check separately if the time and outcome matter.

## What else DataLad could replace

The following capabilities are documented in the installed 1.8.0 command manuals or extension descriptions. We did not exercise them in the recovery tests.

| Candidate | Existing capability | Remaining media-specific decision |
|---|---|---|
| `subdatasets` and `get` | A parent records the commit of a child dataset and can report its presence. | Choose project boundaries. Determine which saved edit needs which files across them. |
| `siblings`, `push` and `create-sibling-ria` | Distribute saved states and content, including a RIA store with separate repository and storage siblings. | Check who may publish and what storage or retrieval costs apply. RIA is outside this adapter. |
| `drop` | Default checks assist in preserving known availability. | Review physical independence and retention rights. Recovery grants no deletion authority. |
| [MetaLad](https://pypi.org/project/datalad-metalad/0.4.22/) and [Catalog](https://pypi.org/project/datalad-catalog/1.1.1/) | Extract, aggregate and report metadata and generate browser catalogues. | Supply the media relationships, redact confidential locations and check what can be shared. |
| [DataLad Container](https://pypi.org/project/datalad-container/1.2.8/) | Integrate computational containers into workflows. | Test whether specific codecs, applications and render settings reproduce the intended output. |

See also the [end-to-end script](../tests/handover.py). It uses the external list with the actual git-annex adapter, moves both repository paths out of reach, and repeats the selected recovery on a receiving path without repository commands. [Run result](../evidence/handover.json).

## Practical handover

1. Use an external-only list such as [Two-Cards.ml](../examples/Two-Cards.ml) for the annex handover. Keep its store mappings outside the list. Bind the intended repository, revision and relative media paths explicitly. Check pinned keys and actual bytes. See the [local adapter](../annex/recover.py).
2. A preliminary creation with this DataLad build generated `* annex.backend=MD5E`. We appended these rules in the disposable dataset’s root `.gitattributes` before saving to choose SHA256E and keep the two lists directly readable. Check the saved blob and checkout against the trusted list, since local settings can override repository defaults.

   ```text
   * annex.backend=SHA256E
   /Project.ml annex.largefiles=nothing -text -filter
   /Two-Cards.ml annex.largefiles=nothing -text -filter
   ```

3. The bundled [Project.ml](../examples/complete/Project.ml) describes package copies at the source. In the clone this file serves only as a comparison fixture. The annex worktree contains symlinks and cannot be handed off as a portable package. The script checks ordinary scratch copies without issuing a replacement package. When publishing materialised copies, assign new copy IDs and a new revision, preserve unchanged representation IDs and keep previous observations with their original copies. See [§6.2](../SPECIFICATION.md#62--changes).

Treat `run` and `rerun` as code execution. Never replay commands from an untrusted dataset. The exercise accepts no user repository or command. It checks the recorded command and fixed filenames before replay. Avoid sensitive paths or credentials in commands, receipts and Git history.

## Reproduce

Use a trusted Linux installation with Git, git-annex, Python 3.10+ and GNU `sha256sum`. Run from the kit root. Install DataLad in a separate environment. Only installation needs package downloads. The test restricts Git to local file transport, uses private temporary repositories and configuration, and removes the trial directories on exit.

```sh
python3 -m venv .venv-datalad
. .venv-datalad/bin/activate
python -m pip install datalad==1.8.0
python -B datalad/check.py
```

The output records the tested versions, hashes, requested paths and statuses. Different Git layouts or DataLad versions may change these results. We exercised a small local dataset in the default locked symlink layout. No hosted service, remote archive, provider failover, production-scale edit, editor relink or rendered result was tested. The checksum receipt establishes deterministic bytes in this environment. It makes no claim about authorship or future availability.

## Sources and licensing

- Halchenko et al. (2021), [DataLad](https://doi.org/10.21105/joss.03262), *Journal of Open Source Software* 6(63), 3262. [Paper pp. 2–3](https://joss.theoj.org/papers/10.21105/joss.03262.pdf) describe file-level transport through git-annex and structured command provenance.
- We read the installed [DataLad 1.8.0](https://pypi.org/project/datalad/1.8.0/) command manuals via `datalad COMMAND --help-np`. The corresponding release documentation is embedded in [save](https://github.com/datalad/datalad/blob/1.8.0/datalad/core/local/save.py), [clone](https://github.com/datalad/datalad/blob/1.8.0/datalad/core/distributed/clone.py), [get](https://github.com/datalad/datalad/blob/1.8.0/datalad/distribution/get.py), [run](https://github.com/datalad/datalad/blob/1.8.0/datalad/core/local/run.py) and [rerun](https://github.com/datalad/datalad/blob/1.8.0/datalad/local/rerun.py).
- The [git-annex manual](https://git-annex.branchable.com/git-annex/) covers `annex.largefiles`. [Git attributes](https://github.com/git/git/blob/v2.56.1/Documentation/gitattributes.adoc) define line-ending and filter behaviour.
- [DataLad’s licence](https://github.com/datalad/datalad/blob/1.8.0/COPYING) is MIT with separate notices for third-party components. [git-annex](https://git-annex.branchable.com/license/) identifies its overall licence as AGPL v3 or later. The script invokes separately installed commands. Review the relevant notices and obligations before modifying, hosting or redistributing those tools.
