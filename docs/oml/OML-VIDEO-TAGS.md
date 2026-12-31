# Review video tags and manage appearance permissions

This local Studio feature uses the existing verified video timeline. It runs without a model or external service. **People search is off until an operator records permission for a specific clip and marks an appearance.** The implementation uses reviewed time ranges and pseudonyms. It creates no biometric templates, face crops or automatic identity matches.

## Try a production tag

Follow the setup in the [media guide](OML-MEDIA.md) through the `index` and `annotate` commands. Use the same terminal so `studio_local`, `REV` and `FILE` refer to the sample workspace and clip.

```sh
studio_local tags suggest "$REV" "$FILE"
studio_local tags list "$REV"
studio_local search "$REV" --query timing-check --save TimingReview
```

The synthetic clip has four suggestions. The second caption prompts an audio check and a timing check. The list shows each suggestion’s ID, source excerpt and time range. Inspect the clip and replace `TAG_ID` below with the ID for `timing-check`.

```sh
studio_local locate "$REV" "$FILE" 3200 --png Review.png
studio_local tags decide TAG_ID approve
studio_local search "$REV" --view TimingReview
studio_local tags list "$REV" --state approved
```

The saved search now returns the approved tag from 3,200 to 5,800 ms. Use `reject` to dismiss a pending suggestion. The same evidence stays dismissed on the next suggestion run. Use `remove` to delete a decision and permit a fresh proposal. A changed source sentence or time range clears its old decision. Editing unrelated text preserves unaffected decisions. Repeated identical evidence does not add duplicate suggestions.

The [rule table](../../services/studio/tagging.py) looks for English words and phrases about sound, colour, motion, timing and captions. It only proposes production checks. A cue is not a finding that the clip is defective. Pending and rejected suggestions stay out of search. The source transcript remains searchable in its own right. Existing `annotate` inputs are still treated as approved operator input. Use a `speech` or `caption` segment for evidence, never an unreviewed `tag` segment.

Reviewed tags stay in the local index and private workspace backup. Normal search results and local CSV files can include them. They do not enter shared metadata views, guest review, the original list or the package handover.

## Find a manually marked appearance

Use the synthetic example only to rehearse the controls. Its colour pattern contains no people. For real footage obtain documented permission covering the clip, search purpose, operators and retention period before recording it. Keep the consent document and the identity-to-pseudonym mapping outside this workspace. The confirmation flag records the operator’s attestation. It cannot establish consent or legal authority.

Use an opaque alias like `subject-07`. Aliases are case insensitive and accept up to 48 ASCII letters, digits, hyphens or underscores, starting with a letter or digit. CLI arguments can appear in shell history and process logs. Avoid names, contact details or evidence documents.

```sh
studio_local people find "$REV" subject-07
studio_local people grant "$REV" "$FILE" subject-07 --hours 2 --confirmed
studio_local people list "$REV"
```

The initial lookup returns no matches. Replace `CONSENT_ID` with the returned identifier. Manually inspect the interval before marking it. Times are whole milliseconds from the proxy timeline. The end is exclusive.

```sh
studio_local people mark CONSENT_ID 3200 4200 --reviewed
studio_local people find "$REV" subject-07
studio_local people withdraw CONSENT_ID
studio_local people find "$REV" subject-07
```

The final lookup should be empty. A new permission never restores old appearances. Use a distinct alias for each person across the workspace.

| Control | Effect |
|---|---|
| `people unmark APPEARANCE_ID` | Remove one incorrect interval while keeping the permission. |
| `people withdraw CONSENT_ID` | Delete that clip permission and its appearance rows in one database transaction. |
| `people forget subject-07` | Delete all permissions and appearances for this alias across every revision in the current workspace. |
| Expiration | The next People operation deletes expired permissions and their appearances. Search checks expiry again before returning matches. A correct system clock is required. |
| Change of revision or frame map | New revisions need new permission. Reindexing a changed frame map removes the previous permission and its appearances. |
| Studio backup and recovery | The backup omits video permissions and appearances. Restoring a backup cannot recreate those rows. |

People commands use a separate local index. They do not create ordinary search views or CSV exports. They do not populate staff or guest review, sign-in accounts, shared metadata, event notifications or `.ml` files. Audit records retain operation types, counts and times without the alias or interval. A trusted operator can still read the workspace itself. Use a private, protected disk. The optional photo People tools are separate.

**Deletion scope.** These commands remove active application records. They cannot erase people visible in original footage or proxies, manually typed names elsewhere, independent database snapshots, system backups, terminal logs or previously distributed material. SQLite secure deletion does not guarantee forensic erasure of filesystem or journal remnants. The pilot has no automatic background retention service.

## Verification

[Six tests](../../services/studio/test_tagging.py) exercise pending and rejected tags, changed evidence, permission checks, expired records, removal across revisions, changed maps and backup isolation. The tests use synthetic media and artificial aliases. They do not evaluate face recognition or validate a real consent process.
