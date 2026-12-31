# Recover a media save after a full disk or a lost receipt

Studio's optional coordinator can run out of space while turning uploaded blocks into a complete package. Keep the working file, ticket and editor vault until you have checked the saved revision. A network error alone cannot tell you whether the save committed.

## Operator checklist

Use the `hub` and `editor` commands from the [offline exchange guide](OML-SYNC.md#try-a-manual-exchange). Keep tickets private. A queued draft can be exported without a connection or a valid ticket.

| What you see | What to do |
|---|---|
| Local storage full while queueing | Keep the input file. Check `editor list`. Free space on the editor computer and rerun the same queue command. |
| HTTP 507 | The coordinator reported a full filesystem or quota. Have its operator free space. Keep the local draft. |
| Interrupted upload or lost reply | Run `editor status "$TICKET"` when the coordinator is reachable. Check the table below before resubmitting. |
| HTTP 403 | The ticket is unavailable. Run `editor export TICKET_ID NEW_FILE` to recover the queued bytes. Ask the operator to check permissions and inspect the original job. |

| Status | Meaning and recovery |
|---|---|
| `open` | No prepared revision committed. Repeat `editor push "$TICKET"`. The coordinator will recheck staged blocks and request any missing data. |
| `ready` | The save journal identifies a complete candidate. Repeat the same push to verify it and finish publication. |
| `current` | The edit became current at commit time. Repeat the same push to store the receipt locally. The project may since have advanced. |
| `conflict` | A separate revision was preserved. Compare the versions before choosing a head. Exit 3 reports this outcome. |

Use `hub history`, `hub edit status TICKET_ID` and `hub verify REVISION` to confirm what the coordinator holds. Reserve room for an entire revision and database writes. After making working space, `hub sync prune` removes spent upload blocks. `editor trim-cache` only discards unqueued downloads on the client. These commands can leave space available for SQLite to reuse inside its database file. Keep the database, its journal files, packages and staging directories together. Manually deleting those files can lose pending or committed work.

## What changed in Studio

- A new save builds in a private directory named for its edit ID. The coordinator holds the publication lock. A retry of an open job can reclaim its own uncommitted candidate. A ready job uses the exact journaled package. Older prepared packages staged under their manifest hash remain recoverable.
- A complete package moves to its final path before the transaction that records the receipt and updates the head. On recovery Studio rechecks both the list and the file bytes. It rechecks authorization before publication. Running out of space during cleanup leaves the committed receipt readable.
- SQLite capacity errors, filesystem exhaustion and quota errors have a distinct storage-full response. Single-file downloads, exports and ticket writes flush to a temporary file before exposing the completed destination. Existing destinations remain protected.
- Tickets, receipts and block maps stay in the optional service. Each published revision remains a normal Open Media List 0.5 package. No format or Git dependency changed.

## Two-guest fault drill

[Measured event log](OML-RECOVERY-CHECKS.json) · [Host runner](../../services/studio/drills/recovery.py) · [Guest checks](../../services/studio/drills/guest.py)

Two independent Linux kernels ran on one physical host under QEMU software emulation. Each used a separate 64 MiB ext4 disk. The test connected two virtual network cards directly through a private socket pair. The guests exchanged media over [mutual TLS](OML-SECURE-SYNC.md) using separate temporary client and server certificates. The issuer key stayed on the host. Studio still defaults to loopback. No host port or external network was involved.

The editor fetched an 8,388,652-byte stereo WAV, muted one second, queued the edit, deleted its working file and uploaded one 4,194,304-byte block. The coordinator allocated all but roughly 1 MiB of its disk before attempting assembly. The guest filesystem returned ENOSPC. The editor received HTTP 507 and confirmed that the ticket remained open. The test released the temporary allocation and retried the same draft.

| Failure point | State on the next boot | Registered revisions | What survived |
|---|---|---:|---|
| Before the prepared-save transaction committed | Open | 1 | Original and the acknowledged upload block |
| After package rename and directory flushes, before registration | Ready | 1 | The exact candidate and a journal entry |
| After registration, before the response | Current | 2 | One child revision and the coordinator receipt |
| After the editor recorded the receipt | Current | 2 | The same receipt on both sides and an exportable draft |

The runner stopped both virtual machines abruptly at each boundary. The final checks compared the edited digest against an independently calculated expected value, verified both packages, checked both SQLite databases and foreign keys, and confirmed exactly two package directories. Retrying sent zero additional file bytes. The editor recovered the queued WAV locally and replayed the receipt. Control traffic and the initial download are separate from the upload counts.

## Reproduce

For a quick regression run with [Studio's dependencies](../../services/studio/README.md), use the following commands. The database-limit tests use SQLite's real page-count ceiling in disposable vaults.

```sh
python3 -m unittest discover -s services/studio -p test_edits.py -v
python3 -m unittest discover -s services/studio -p test_media_sync.py -v
```

The optional VM drill needs an x86-64 Linux host, a trusted Python environment with Studio installed, QEMU system x86, SeaBIOS, OpenSSL 3, static BusyBox, cpio, e2fsprogs, ldd and a matching readable kernel and module directory. Allow at least 2 GiB of memory and 1 GiB of temporary disk space. The tested setup used Python 3.12.14, Debian's 6.12.117 cloud kernel and QEMU 10.0.13. The kernel needs built-in ext4, devtmpfs, serial console and VirtIO PCI support. The builder includes VirtIO block and network drivers and their failover modules. Use zstd for modules compressed with Zstandard.

With those tools on PATH, point the runner at a trusted local kernel. For example, from the repository root with the matching Debian kernel extracted under `$KERNEL_ROOT` run

```sh
VERSION=6.12.117+deb13-cloud-amd64
python3 services/studio/drills/recovery.py \
  "$KERNEL_ROOT/boot/vmlinuz-$VERSION" \
  "$KERNEL_ROOT/usr/lib/modules/$VERSION" > recovery.json
```

Run the host runner as an ordinary user. It builds a temporary boot image from the local runtime, generates a new test package and private assignment, and formats only new image files under a temporary directory. No mount privileges or KVM device are needed. The runner prints progress to standard error and writes JSON on success. The JSON contains no ticket or credentials. The boot image and disks are disposable.

## Limits

The virtual machines have independent kernels, filesystems and SQLite databases. QEMU termination leaves the physical host and its write caches running. This trial cannot establish physical power-loss durability, protection against a faulty storage controller, production certificate management, or resilience on independently operated hosts. It tested one synthetic edit across four selected interruptions. The next qualification run should repeat the checks on separate hardware over an authenticated connection with real project sizes and independently managed storage.
