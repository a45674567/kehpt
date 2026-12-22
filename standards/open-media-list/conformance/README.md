# Open Media List 0.5 conformance corpus

Test the capability you implement. A valid list can describe an incomplete edit, a missing file or an unavailable object version. A successful recovery of the declared bytes does not demonstrate a working edit.

## Run from the release root

```sh
python3 -B conformance/run.py
node node/conformance.mjs
```

The Python runner uses only the standard library on POSIX. It calls the native library and the same main function as the command line. It emits JSON and exits nonzero if any assertion fails. It runs **85 manifest cases and 21 local fault scenarios**. The Node runner exercises the 85 portable cases. Neither command runs the separate adapter tests or manual checks below. The two readers belong to this project. They provide no evidence of external adoption.

### Implement a runner in another language

1. Read [cases.json](cases.json) as UTF-8. Require suite `oml-0.5`. Each case contains an ID, a path relative to this directory, the expected structural verdict `valid`, a recovery path `select` or null for every file, and a short reason. Treat each manifest as bytes. Some files in [invalid](invalid/) deliberately break encoding or framing. Do not reformat or normalize them.
2. Validate the entire input before selection. Reject each of the 69 invalid cases. A crash, missing test file or resource refusal is not a successful rejection. Specific diagnostic wording is implementation dependent.
3. Accept all 16 valid cases. Compare the eight fields in `plan`. Match project and revision UUIDs exactly. Compare `selected` UUIDs and `unresolved` strings as sets without duplicates, and `incompleteEdits` by path and coverage. Compare `totalBytes` and `externalBytes` as canonical decimal strings. Use integer arithmetic. `declaredCoverageComplete` must be false for the four cases with gaps or uncertain coverage. Structural validity is independent of that boolean.
4. A writer can re-encode each accepted graph, validate the result, and compare every record by identity, including opaque text and repeated values. The native runner does this in memory. The reordered example includes significant whitespace, a decomposed accent and Japanese text. A 0.3 or 0.4 input can be emitted as 0.5 with a new seal. For an exact framing conversion use the separate reframe tests below.

The manifests use tiny synthetic byte sequences in [shelf](shelf/). They are test doubles, not playable media. The embedded and maximum-size vectors exercise planning only. They do not have matching payloads. For fixed real media use [the still](../examples/still/Project.ml) and [the two-card project](../examples/complete/Project.ml). The [generator](build.py) has no reader dependency. It encodes hand-specified records and expected selections. Maintainers can regenerate the files in a disposable checkout with `python3 conformance/build.py`. Regeneration overwrites the fixture set and is unnecessary for testing.

### Verify and recover separately

[Fault expectations](faults.json) name a manifest by its case ID. Use a fresh private copy of the shelf and manifest for each scenario. Select `data/cut.txt` and map only `shelf` unless the case specifies an unmapped source. These local tests process B's original, B's XML and the cut in that order. The `outcomes` array follows `order`. Other implementations can compare by path when processing in this order. Exit 0 denotes success, 1 failure and 2 an incomplete check. Other interfaces can translate those states. No failure may publish a directory. Any pre-existing source or destination must survive unchanged. Compare source bytes before and after every run.

| Case IDs | Setup and decisive check |
|---|---|
| select-right, wrong-card | Restore only the three selected files. Substitute A's two bytes for B's in the negative case. Require mismatch even though names and lengths match. |
| same-length, missing-sidecar | Change `<x/>` to `<y/>` or remove the XML. Keep B's prior verified result and never treat a missing companion as optional. |
| history, bad-sha512 | Preserve the opposite historical observations and make a fresh check. Separately replace only the sidecar SHA-512 with 128 zeros and reseal. Its correct SHA-256 alone must not suffice. |
| interrupt, damaged-stage | On the second file, write one byte and raise ENOSPC, or replace the first staged byte with `!` during output. Require the indicated output failure phase, earlier successful checks and no published files. This injects synchronous errors. Power loss, process death and concurrent mutation remain untested. |
| version-skip, version-block, unmapped | Supply ordinary local bytes for an explicitly versioned copy or omit the mapping entirely. Distinguish unchecked copies from missing files. Block recovery. |
| partial-block, uncertain-block | Start with the supplied partial or unknown edit. Do not release a complete restoration. |
| existing-target, inside-source | Precreate a destination with a sentinel, or request a new directory under the shelf. Refuse publication and preserve all existing data. |
| symlink, hardlink, fifo | Replace XML by a link to an identical file outside the shelf, another hard link to it, or a named pipe. Refuse these inputs without reading through them. |
| traversal, traversal-key, conflicting-hashes | Reject the indicated malformed graph before any attempted recovery or copy verification. |

## Clause and capability map

The `shared-label` case tests section 4.2 by retaining the gap on both records while listing the label only once in the plan. The `folded-prefix` case tests section 6.1 by rejecting a file whose case-folded path is also a directory prefix.

The rows below cover the mandatory behavior of the [native specification](../SPECIFICATION.md) shared with 0.3 and 0.4, plus 0.5 framing and optional auditing. Bare names refer to case IDs. Paths beginning with `tests/` indicate **additional** suites. Items marked **Manual** require separate evidence. Record implementation and version, platform, capabilities, input and output hashes, authorized mappings, limits, skipped checks and any deviations. Leave unsupported or untested results unknown.

| Section | Capability and rule | Automated evidence or manual procedure |
|---|---|---|
| 1, 1.1 | Read offline and recognize by exact header only | legacy, previous, unsupported-version, old-json, tests/test_native.py wrong-format cases. **Manual** open a harmless OCaml file with the same suffix offline. Confirm no compiler, execution, service calls, forced association or exclusive suffix claim. |
| 1.2 | Separate structural validity, selected completeness, observed bytes and editor status | partial, unknown, partial-block, wrong-card. **Manual** run validate, plan and verify on examples/still/Project.ml. Validate must leave byte checks unknown. The plan counts 169 bytes and zero external bytes. Verify checks one file. No editor result follows. |
| 2, 2.1 | Validate exact byte grammar, seal, end markers and unmodified text | bom, invalid-utf8, crlf, blank-line, extra-tab, unclosed-record, tail, truncated, bad-seal, reordered. **Manual** inspect implementation order for seal verification before graph use. Treat authenticity as unproven. |
| 2.2 | Validate values, UUIDs, uniqueness, links and resource limits | blank-value, control, uuid-variant, uuid-version, duplicate-id, revision-collision, parent-collision, duplicate-field, duplicate-list, dangling. **Manual** exceed each declared resource bound, including 16 MiB for the supplied readers. Require a limit diagnostic and no validity conclusion. |
| 3, 3.1 | Validate field dictionary, cardinality, project and ownership | unknown-kind, unknown-field, missing-project, missing-license, empty-asset, wrong-owner, reordered. **Manual** give two assets identical bytes. Preserve both identities and check honest usage and access instructions. |
| 3.2 | Validate file role, MIME, size and digests. Write stable identities | bad-role, bad-mime, leading-zero, overflow, huge, digest-case, short-digest. **Manual** move unchanged bytes then change bytes or role. Retain identity on the move and require a new file ID on the change. |
| 4 | Validate link targets, roles and acyclic lineage. Plan only active requirements | self-link, dangling, mixed-cycle, alternative-required, foreign-proxy, role-lineage, missing-lineage, preview, inactive-used, cut. **Manual** confirm no link or digest is guessed from a basename or proxy. |
| 4.1 | Validate edit declarations | false-complete, unlabelled-partial, unknown, scan-without-method, manual-with-method, mixed, nonedit-coverage. |
| 4.1 | Discover active choices and surface uncertainty | tests/test_otio.py, tests/test_mlt.py and tests/test_native.py ambiguous-choice and missing-alternative cases. **Manual** confirm scan evidence identifies exact edit bytes, method, scope and pairing. Unsupported constructs or ambiguity must block complete claims. Inspect gaps for secret disclosure. |
| 4.2 | Read and plan exact closure, byte counts, gaps and available copies | whole, cut, huge, embedded, nested-gap, partial, unknown. **Manual** enumerate every copy by ID in the complete example, including multiple copies for one file. Compare store, key and optional version. |
| 5, 5.1 | Validate copy membership, package binding, aliases, domains, locator consistency and versions | missing-copy, binding, package-version, bad-alias, bad-domain, bad-version, conflicting-hashes, version-skip, version-block. **Manual** duplicate a package locator under a fresh ID and reseal. Reject it. For an exact shared locator, omission of SHA-512 is allowed but two differing supplied SHA-512 values must fail. Treat domain labels as unverified. |
| 5.1 | Validate observation references, dates, outcomes and retention | wrong-event-target, bad-date, year-zero, late-event, bad-outcome, both-events, history. **Manual** confirm agent labels are non-secret and the original copy history remains intact after migration. |
| 5.2 steps 1–2 | Recover only from authorized roots. Stage exclusively and avoid source mutation | unmapped, symlink, hardlink, fifo, traversal-key, traversal, existing-target, inside-source. **Manual** inspect private staging permissions, trusted parent assumptions, absence of network side effects and credential handling. |
| 5.2 step 3 | Verify named copies with times and outcomes, preserving earlier evidence | same-length, bad-sha512, history, missing-sidecar, interrupt. Compare each checked ID and time to the actual attempt. |
| 5.2 step 4 | Recover only after destination read-back | damaged-stage, select-right, wrong-card, partial-block. **Manual** check no automatic sharing, deletion or editor claim occurs. |
| 6.1 | Validate portable paths and preserve original spelling safely | absolute, prefix, case-collision, reserved, dot, empty-segment, long-segment, long-path, encoding, tests/test_native.py mapping. **Manual** inspect that only portable paths reach file APIs. Confirm manual relinking is disclosed and edit bytes remain unchanged. |
| 6.2, 6.3 | Write revisions, preserve identities and extensions, retain conflicts | short-extension, reordered, tests/test_native.py new-copy and detach tests, tests/test_reframe.py. **Manual** branch twice then merge. Preserve both snapshots, immediate parents and opaque data. Refuse conflicting bytes under one ID. Require fresh copy IDs for new instances and changed locators. Never transfer old success events. |
| 7 | Scope each conformance claim | **Manual** report capabilities separately, including prerequisites, stores, limits and skipped cases. Record the actual reader and writer versions. |
| 7.1 | Convert earlier snapshots explicitly | old-json, legacy, tests/test_reframe.py, legacy/test_convert.py. Check source validation, preserved links and external records, fresh migration revision, unknown discovery, extension collisions and unchanged input. |
| 7.2 | Convert other standards without overstating recovery | rocrate/test_bridge.py, bagit/test_bridge.py, mhl/test_convert.py. **Manual** inspect loss notices, explicit consent and payload binding. Verify trusted provenance independently before relying on archived relationships. |
| Optional audit | Compare declared requirements with the supported OTIO subset before release | tests/test_audit.py checks omitted active references, changed choices, ambiguous constructs and explicit XML pairing. A pass applies only to that scope. |
| 5.3 | Optional audit before publication | tests/test_audit.py and annex/test_annex.py require a failed audit to withhold output. Compare an omitted WAV with an omitted XML under both policies. |
| 6.4 | Optional repository binding, separate copy evidence | tests/handover.py, tests/test_offline.py and annex/test_annex.py. **Manual** check that cached bytes do not produce a verified event for the remote copy and that all bindings are local configuration. |
