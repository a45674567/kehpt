# Auditing a recovered OTIO edit

A handover can pass every stored hash check while silently omitting a file. For example, an exporter can leave the WAV out of an edit's dependency list. The receiver can verify every selected file and still open a silent cut. The optional audit reads the delivered OTIO edit itself and checks its active media against the restored directory.

## Run it

For an ordinary local folder with a `data/` tree, run this from the kit root. The standalone command ignores any manifest. It writes a JSON report to stdout and returns 0 on success or 1 on audit failure.

```sh
python tools/audit.py examples/complete --select data/cut.otio --paired-xml
```

For a native recovery, use a new output directory beneath a trusted, existing parent.

```sh
python tools/oml.py recover examples/otio-offline/Project.ml \
  --select data/cut.otio --store shelf=examples/complete/data \
  --audit --paired-xml --out checked-cut
```

Native recovery checks the selected bytes against the manifest, audits the private stage against the edit and selected paths, then publishes only a successful result. If the audit fails, inspect the error receipt on stderr. It includes the audit results when the audit was reached. The example requires the edit, card B's MP4, its uppercase XML companion and the external WAV. Card A's same-named movie cannot satisfy card B's path.

## What the result means

| Field | Interpretation |
| --- | --- |
| `ok` | All checks in this scope passed. Always check this field, including when there are no reported missing paths. |
| `required` | Selected OTIO edit and discovered active paths under `data/`, including any requested XML companions. |
| `alternatives` | Portable candidate paths outside the active set. They are never opened or substituted. `unlistedAlternatives`, when present, counts unsupported inactive path strings. |
| `missing` | Expected path absent in the delivered folder. |
| `invalid` | Unreadable, linked, nonregular or empty media, or an unsafe edit file. |
| `undeclared` | A required path absent from the supplied path selection. Only evaluated when `declaredChecked` is true. Extra paths are allowed. |
| `issues` | Parsing failures, ambiguous keys, unsupported active targets, path collisions or structures needing review. The overall result fails even if all listed files exist. |
| `pairedXml` | If true, each active MP4 or MOV must have a same-stem `.XML` in its own directory. This is an explicit preservation policy. OTIO does not imply that sidecar. |

The Python API is `audit(root, edit, *, paired_xml=False, declared=None)` in `tools/audit.py`. Supply a trusted, stable root directory, an exact portable `data/…otio` string and optionally an iterable of selected paths including the edit. Require `result["ok"]` before releasing a staged tree.

## Evidence and limits

The audit is independent of the manifest's dependency claims. It shares the kit's bounded OTIO JSON scanner and safe file-opening helpers. When scanning reports no issues, a second traversal of the JSON checks the chosen Clip.1 and Clip.2 references and the inactive set. Active use anywhere takes priority. An unknown active key fails the check even when every candidate exists.

This implementation handles a single OTIO edit up to 8 MiB and 4,000 distinct target strings on POSIX. Paths are relative to the edit. It accepts MP4, MOV, WAV, MP3, FLAC, JPG, JPEG and PNG extensions. It uses literal portable paths, never resolves URLs, and rejects unsupported active paths. It does not infer arbitrary sidecars, parse XML contents, trace nested projects, load editor plug-ins, verify timing or decode audio or video. A nonempty file at the expected path may contain wrong bytes. Use native hash verification and an editor reopen test for stronger evidence. The native seal does not authenticate the sender.

Run `python -B -m unittest discover -s tests -p test_audit.py` for the regression checks. They deliberately remove WAV, XML or both dependency edges and reseal the altered manifests. The declared closure still verifies, while the audit exposes the omissions. A separate CLI test confirms failure prevents publication of a native recovery.
