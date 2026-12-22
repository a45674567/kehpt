# Offline Python SDK · Open Media List 0.5

The smallest useful integration opens a sealed list, plans the requested selection, verifies the exact bytes and restores the selection to a new folder. The supplied POSIX example uses Python 3.10+ and its standard library. It needs no Git repository, web service, editor, credentials or package installer. Work from the extracted kit root. Import only trusted SDK code. Treat incoming lists as data.

## Five-minute receiver trial

```sh
python3 -B -S try_sdk.py ../Recovered
python3 -B -S tests/test_sdk.py -v
```

The [receiver](try_sdk.py) selects `data/cut.otio`. Expect four files totalling 114,265 bytes. The cut needs the video from card B, its XML companion and a WAV. Card A has a movie with the same name and must stay out. The reference result is [recorded here](report/sdk-receiver.json). Try a second run with the same destination to confirm that overwrite is refused.

### Integrate in an application

Put the kit root on your trusted Python import path. Keep `oml_sdk.py` and `tools/oml.py` together. Include `tools/audit.py` and `adapters/otio.py` for OTIO auditing. The round-trip checker also uses the two bridge scripts.

```python
from oml_sdk import MediaList

cut = "data/cut.otio"
project = MediaList("examples/Two-Cards.ml", stores={"media": "examples/complete/data"})
plan = project.plan(cut)
print(plan["totalBytes"], plan["files"])
check = project.verify(cut)
if check["ready"]:
    receipt = project.restore("../Edit", select=cut, audit_edit=True, paired_xml=True)
    print(receipt["staged"], receipt["audit"])
else:
    print(check["notChecked"], check["unresolved"])
```

- Opening a list checks its framing, seal and graph. A `MediaList` holds the snapshot it read. Reopen the file to read a newer revision. The reader also accepts supported 0.3 and 0.4 frames.
- `plan` needs no media. A selection follows required dependencies. Omit the selection for the full inventory. A declaration cannot reveal an omitted requirement.
- `verify` reads mapped local copies and checks size and declared hashes. Missing mappings or incomplete coverage return `ready=false`. Invalid input, missing mapped files and mismatches can raise `ValueError` or `OSError`. Stop on either exception. The `package` store is fixed to the list’s parent. Choose every other root explicitly.
- `restore` rechecks bytes while staging and reads them back before publishing. Choose an unused path outside media trees under a stable, exclusively controlled parent. Without the audit, the result covers the selected bytes only. The audit checks supported active OTIO targets and optionally same-stem uppercase XML. Test real editor playback separately.
- A seal cannot prove sender identity. Verify authority, sharing rights, origin and completeness separately. Keep receipts with paths private.

## Measure a conversion

These commands exercise the included **tagged BagIt 1.0 subset** and **flat RO-Crate 1.3 inventory profile**. They do not characterize every implementation of those standards. Use a complete embedded list. The first command inspects declarations without opening media.

```sh
python3 -B -S oml_sdk.py examples/complete/Project.ml bagit
python3 -B -S oml_sdk.py examples/complete/Project.ml bagit --budget 500000
python3 -B -S oml_sdk.py examples/complete/Project.ml rocrate --budget 500000 --allow-loss
```

The Python equivalents are `project.conversion_plan("bagit")` and `project.round_trip("rocrate", budget=500000, allow_loss=True)`. A budget enables real conversion. The nine-file fixture has 168,780 payload bytes. Two temporary copies need 337,560 payload bytes plus metadata and filesystem overhead. This is a preflight estimate. Use `--work` to choose a trusted, private scratch parent outside the project. The checker exports, imports, re-verifies the result, compares graphs and discards temporary directories. It does not produce a deliverable archive. Use the [BagIt bridge](bagit/README.md) or [RO-Crate bridge](rocrate/README.md) to keep one.

| Measured property after return to OML | [Tagged BagIt](report/sdk-bagit.json) | [Flat RO-Crate](report/sdk-rocrate.json) |
|---|---:|---:|
| Payload files with matching path, size and SHA-256 | 9 of 9 | 9 of 9 |
| Original file IDs retained | 9 | 9 |
| Retained file IDs with changed roles | 0 | 9 |
| Original asset IDs retained | 5 | 0 |
| Required dependency links retained | 6 | 0 |
| Derivation links retained | 2 | 0 |
| Original SHA-512 declarations retained | 9 | 0 |
| External copy claims retained | 5 | 0 |
| Extension values retained | 3 | 0 |
| Immediate parent revision validated | Yes | No |

**For an editable handover, keep the native list.** The tagged bag carries the exact sealed list in `Source.ml`. Its new package copies receive new IDs and verification events. Five historical external claims remain declarations. No external store was contacted. A plain bag lacking that tag cannot reconstruct these relationships.

The flat crate preserves all nine file identifiers but returns every role as `document` and splits five assets into nine. Treat it as an independent inventory. Merging by file ID alone would hide the change in meaning. `samePayload` only describes the bytes and paths. A changed value appears once under `removed` and once under `added`. Counts describe overlapping categories and should not be summed as lost files.

## Independent reviewer checklist

Record the operating system, Python version and kit revision. Run the receiver with networking disabled. Try a missing mapping, a changed byte in a disposable copy and an existing output folder. Check the selected card and all companions. Run both conversions and explain what would prevent treating the flat inventory as the next revision. Record any unclear instructions, observed errors and local changes needed. Keep private file paths out of feedback. An independent review is still pending. This exercise uses the same reference reader as the CLI and does not establish implementation independence.
