# Pull a project, check its cost and keep it offline

Studio can make a verified local copy of a complete Open Media List package on an operator-configured rclone remote. It can retry after a disconnect and report whether the project is safe to use offline. The rates, reservations, credentials and temporary files stay outside `.ml`. A recipient can verify the exported folder without Studio, Git or an account.

The [read-only drive](OML-DRIVE.md) shares this monthly limit. Drive misses and automatic prefetch each reserve a media read. The full-pull forecast excludes editor and drive traffic.

## Try it with the two-file sample

Use Linux, Python 3.11+, the [Studio dependencies](../../services/studio/README.md) and rclone. Run from the repository root in a shell with the Studio environment activated. This creates a private temporary workspace and a local alias for the included synthetic media. No cloud account is needed.

```sh
WORK=$(mktemp -d)
export RCLONE_CONFIG="$WORK/rclone.conf"
printf '[sample]\ntype = alias\nremote = %s/examples\n' "$PWD" > "$RCLONE_CONFIG"
studio() {
  python3 services/studio/studio.py --vault "$WORK/vault" "$@"
}
LIST=examples/oml-review/Project.ml
CARD=services/studio/example-rates.json
REV=urn:uuid:011f079f-36a8-438f-a5e0-e56b057600c3
EXPECTED=$(sha256sum "$LIST" | cut -d' ' -f1)
studio costs forecast "$LIST" --rates "$CARD" --part-bytes 65536
studio costs set "$CARD"
studio pull sample oml-review --budget 224136 --part-bytes 65536 --dry-run
studio pull sample oml-review --budget 224136 --part-bytes 65536 --expect "$EXPECTED"
studio costs status
```

The first command estimates a cold pull and one month of storage using only the local list. Add `--months 12 --copies 2 --downloads 6` to forecast two stored copies for a year and six independent transfers over that period. A dry run reads the remote list, reports the declared objects and checks the job size. With a rate card installed, `coldPull` quotes a subsequent full pull against the balance left after that dry run. A retry can cost less if parts are already staged.

Use the sender's trusted SHA-256 of the **entire Project.ml file** for `--expect`. The seal printed on the last line covers different bytes. A hash obtained only from the same remote can detect later changes but cannot authenticate the sender.

## Exit and restore

Disable the demo remote, check the local revision and restore into a second private workspace. No network reads are needed for this step.

```sh
export RCLONE_CONFIG="$WORK/offline.conf"
studio pin-status "$REV"
studio backup "$WORK/restore"
test -f "$WORK/restore/backup.complete"
python3 services/studio/studio.py --vault "$WORK/restore" checkout "$REV" "$WORK/out"
python3 -B -S standards/open-media-list/tools/oml.py verify "$WORK/out/Project.ml"
```

A healthy pin reports `verified` and the number of rechecked files. An absent or damaged revision returns exit code 2. Keep the original workspace until the separate backup and checkout pass verification. Backups include private notes, rate settings and reservation history at snapshot time. Reissue grants after restore. Treat the backup as sensitive, unencrypted material. Running both workspaces creates two independent spending ledgers. Checkout exports the media package alone. Use [handover](OML-FEEDBACK.md) for review history.

## What the limits cover

| Control | Behavior |
|---|---|
| `--budget` | Required maximum declared media bytes for the whole job, including any reused parts. The initial list probe precedes this check. |
| `--part-bytes` | 65,536 to 67,108,864 inclusive. Default 64 MiB. Smaller ranges reduce work lost on interruption and increase the number of rclone processes. |
| `costs forecast` | Estimates storage, requested data and rclone commands. Does not contact the remote or alter the rate card. Each cold pull includes two list probes and reads, one size probe per file and one read per range. |
| `costs set` | Installs the [illustrative USD card](../../services/studio/example-rates.json) or your replacement for one workspace. No card means no USD limit or metering. A zero limit blocks every pull, including a dry run. Changing the card retains prior reservations. |
| `costs status` | Shows this UTC month's reservations for probes, list reads and media, with remaining modeled spend. Reads are charged before execution even when they fail. A new month starts a fresh balance. |

Use decimal strings with up to six fractional digits. One GB is 1,000,000,000 bytes. Multiply all stored bytes, including the list, by months, copies and the storage rate per GB-month. Multiply each requested range by the egress rate per GB and round up to one billionth of a dollar. Apply `readUsdPer1000` per thousand **rclone commands**, including size probes. Storage is forecast separately from the monthly pull limit.

A local SQLite transaction checks the balance and reserves each command before launching it. Concurrent jobs can consume the balance between a quote and the next read. If a command no longer fits, Studio stops and keeps completed parts. Repeating a failed request incurs a new reservation. An operator with write access to the workspace controls the policy.

**Provider costs can differ.** One command may issue multiple HTTP requests. On a clean sample pull, rclone 1.60.1-DEV made 22 HEAD and 7 GET requests for 11 commands against the loopback S3 test server. Configure an effective rate using provider measurements. Provider retries, tiering, taxes, storage minimums, direct rclone mounts outside the Studio drive, other applications and other workspaces are outside this limit. Enforce account-wide budgets with the provider.

## Retry and integrity checks

1. Choose a trusted named remote, least-privilege credentials and a dedicated prefix such as `bucket/project`. Credentials belong in rclone configuration. The list supplies only validated package paths. Studio asks for exact keys without a recursive transfer. Backend permission checks may also probe the prefix or list metadata.
2. Run the same pull again after a failure. An exclusive lock protects a cache keyed by the full list digest. Each successful range is flushed to disk. A short response fails the attempt. Reused bytes remain untrusted until the complete file passes its size and digest checks. A mismatch removes the staged file so the next attempt can start that file over.
3. Studio compares the remote list again before publishing new media. If it changed, review the new revision before trying again. These checks cannot freeze a remote object store or detect a transient change that was reversed. A previously published revision is verified locally after the initial list read.
4. Allow space for cached parts, a temporary package and the final copy. Failed jobs can retain staging data. A verified package stays separate from the mount cache. The read-only pilot provides no automatic repair for damaged published bytes. Restore from a verified backup.

## Local evidence and remaining work

```sh
python3 -m unittest discover -s services/studio -p test_storage.py -v
```

| Experiment | Observation |
|---|---|
| Synthetic movie and captions, 64 KiB parts | 224,136 media bytes, 1,404 list bytes, five media ranges. A cold pull requested 226,944 bytes including both list reads. |
| Example rate card, one copy, one month, one pull | Storage $0.000005188, data $0.000020429, commands $0.000004400. The cold pull reserved $0.000024829. The forecast total was $0.000030017 before any dry run. |
| Real rclone S3 client with a loopback test server | A denied key and a dropped response both left the project unpinned. The next attempt resumed the movie at byte 65,536 and fetched its remaining three ranges. |
| Changed list, wrong size, same-size corruption and directory substitution | Each stopped publication. A later offline integrity check also detected a damaged published file. |
| 24 concurrent attempts with room for three | Exactly three succeeded. Lowering the limit preserved charges. A simulated UTC month change started a fresh ledger. |
| Remote unavailable | Restored the backup, rechecked both files and exported byte-identical media and list with external commands unavailable. |

The S3 test server implements only the read paths used by this exercise. No hosted storage service, production credentials, NAS, provider invoice, multipart upload, writable drive or editor integration was tested. Before production use, repeat on an authorized NAS and S3 bucket with realistic media sizes. Check access denial, disconnected transfers, request logs, actual invoices and offline editor reopening.
