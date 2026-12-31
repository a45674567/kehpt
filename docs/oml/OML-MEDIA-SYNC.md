# Resume a media file transfer

An editor who mutes two seconds of a long recording can send just the affected blocks. Studio keeps the original and the edited version as separately readable packages. The transfer protocol is private to the optional Studio service. Open Media List 0.5 readers still see a normal `Project.ml` and the complete files. Reading either revision needs no account, Git repository, transfer cache or server.

## Reproduce the trial

On Linux, install the [Studio dependencies](../../services/studio/README.md) and run the following from the repository root. The larger run needs several full-size working copies. Allow at least 10 GiB of free temporary storage for that exercise.

```sh
cargo build --locked --release -p kehpt-studio
export KEHPT_SYNC_SERVER="$PWD/target/release/kehpt-studio"
export KEHPT_SYNC_CLIENT="$KEHPT_SYNC_SERVER"
python3 services/studio/rehearse_media.py
python3 services/studio/rehearse_media.py --blocks 256
unset KEHPT_SYNC_SERVER KEHPT_SYNC_CLIENT
python3 -m unittest discover -s services/studio -p test_media_sync.py -v
```

The [harness](../../services/studio/rehearse_media.py) generates stereo PCM with a 44-byte WAV header, plus a separate edit cue file. It disconnects after two downloaded blocks, stops the coordinator and resumes with a new process and port. While offline it mutes one second at each of two cues, queues the file, removes the working copy and exports a replacement from the queue. It disconnects again after the first acknowledged upload, restarts the coordinator and retries twice. Finally it checks out both packages and invokes the standalone Python reader with an empty executable search path, including a parent check for the edited revision.

| Measured media payload | 24 MiB of PCM | 1 GiB of PCM |
|---|---:|---:|
| WAV bytes including header | 25,165,868 | 1,073,741,868 |
| Download before interruption | 8,388,608 | 8,388,608 |
| Additional download on resume | 16,777,260 | 1,065,353,260 |
| New bytes in offline queue | 8,388,608 | 8,388,608 |
| Upload before interruption | 4,194,304 | 4,194,304 |
| Additional upload on resume | 4,194,304 | 4,194,304 |
| Repeat push | 0 | 0 |
| Independently verified revisions | 2 | 2 |

The Rust coordinator and resuming Rust client reproduced every payload count and both file digests from the 1 GiB reference run. The Python harness created the input, injected the partial transfers and independently checked the two revisions. The coordinator retained zero staged blocks after commit.

In the larger trial, Studio reused **99.22% of the file** on upload. The two mutes covered 384,000 bytes of PCM. Fixed 4 MiB boundaries put them in two blocks, so 8 MiB crossed the connection. The initial download still transferred the full recording. A remux, insertion near the beginning or full re-encode can change every block. The [recorded counts and digests](OML-MEDIA-SYNC-CHECKS.json) exclude HTTP overhead, control messages, database pages and filesystem copies. These results measure file payloads on one Linux machine with separate workspaces and loopback processes. They do not establish throughput or multi-host reliability.

## Try an assignment

Use [the offline exchange setup](OML-SYNC.md#try-a-manual-exchange) for the private workspace and coordinator. For a fresh trial with the supplied review sample, issue a media ticket before starting the listener. This example allows a replacement up to 64 MiB. Keep the ticket private and deliver it only to the assigned editor.

```sh
hub sync issue "$REV" data/Sequence.mp4 "$WORK/movie.json" --editor editor-a --media-limit 67108864 --ttl 3600
hub sync serve --port 8766
```

In the other terminal, use the guide's `editor` function and the same private trial directory. The example below remuxes the sample with a changed title. In the local run, the remux changed the only block. Studio uploaded all 224,027 bytes of the new MP4. FFprobe confirmed the new title on the working file.

```sh
TICKET="$WORK/movie.json"
editor fetch "$TICKET" "$WORK/Sequence.mp4"
ffmpeg -v error -n -i "$WORK/Sequence.mp4" -map 0 -c copy -metadata title="Review cut" "$WORK/revised.mp4"
editor queue "$TICKET" "$WORK/revised.mp4"
editor push "$TICKET"
editor status "$TICKET"
```

- Omit `--media-limit` for the original sidecar and document workflow with a 16 MiB cap. Both endpoints need the new software for media tickets. Do not run older coordinators against a workspace with active media tickets.
- A media ticket covers one declared original, document or sidecar. Its base must be current at issuance. The source can be up to 64 GiB, and the operator caps the replacement at 1 byte through 64 GiB. This is an implementation ceiling. The largest measured file was 1 GiB plus its header.
- Keep the same path, media type, asset and dependencies. Check application playback yourself. The service verifies byte identity and list consistency. It does not parse the new content for altered dependencies or validate its codec. Publish a complete updated package for a timeline, a new path or a source with dependent proxies or derivatives.
- Rerun the same fetch after interruption. Studio checks cached blocks and only creates a new destination after full verification. Choose a new filename if one already exists. Rerun the same push for an interrupted upload. The receipt identifies the committed revision. A conflict returns exit 3 and preserves the competing revision. See [handling outcomes](OML-SYNC.md#decide-what-to-do-after-a-push).
- Use `editor export TICKET_ID NEW_FILE` to recover a queued version offline. A ticket binds one proposed version. Request a new assignment for different bytes.

## What is stored

The editor's private SQLite vault keeps one verified copy of each distinct downloaded or queued block across its assignments. Treat the vault as one trust boundary. Use separate vaults for different people. After transfers stop, `editor trim-cache` discards downloads outside queued drafts. This can force another download. Queued versions remain available for recovery. Backups exclude this cache and the offline queue. Keep separate copies of important working files.

The coordinator reuses only bytes from the authorized source and blocks uploaded for that ticket. Repeated blocks need one upload. It streams the assembled file into the save journal, checks the whole SHA-256, assigns fresh file and copy IDs and writes a complete child revision. Each published revision still requires space for the entire project. Budget for the base, the proposed package, temporary upload blocks and database journals. The byte limit applies to a single proposed file and does not reserve disk space.

Successful completion and explicit revocation remove that ticket's staged block rows. Run `hub sync prune` to clear leftover blocks for expired, disabled or finished tickets. Database pages can remain allocated for reuse. Neither cleanup command erases queued drafts, journaled packages or published history. Secure erasure and automatic retention are outside this pilot.

## Protocol for implementers

Use the [same ticket precautions](OML-SYNC.md#access-and-integrity-boundaries) as for small files. Direct private-network transfers require [mutual TLS](OML-SECURE-SYNC.md). The ticket adds `media.limit` and `media.source`. Each file map contains integer `size`, lowercase SHA-256 `digest` and ordered `blocks` of lowercase SHA-256 values. Blocks are 4,194,304 bytes except for the final remainder. Indices start at zero. Maps are bounded at 2 MiB. The ticket and maps stay outside the package.

Send `Authorization: Bearer <secret>` and `X-Edit-ID` on every request. Each PUT uses `application/octet-stream`, an explicit length and `X-Content-SHA256` over the exact body. The source and proposed maps use independent offsets.

| Request | Meaning |
|---|---|
| GET `/v1/submission` | Get the scoped state or committed receipt. Compare ticket ID, base, path and final digest before recording a receipt. |
| GET `/v1/blocks/{index}` | Read one block of the assigned base. Verify its length and digest against the ticket. |
| PUT `/v1/plan` | Bind the first accepted JSON proposal. Resend it to obtain `missing`, one index per unique block still needed. |
| PUT `/v1/blocks/{index}` | Submit the raw bytes for one requested index. The server compares them with the bound proposal. |
| PUT `/v1/complete` | Send the 64 ASCII characters of the proposed file digest. Recover an existing prepared save or assemble and commit a new one. |

The two transfer modes share receipt reads. Whole-file submission and source reads are disabled on media tickets. Access checks include account status, base restrictions, expiry and revocation. The existing journal checks authorization again at publication. Older local locks and intervening head changes preserve competing edits as conflicts. A failed whole-file digest leaves the head unchanged. See [the protocol tests](../../services/studio/test_media_sync.py).

## Remaining release checks

A [separate Python fault drill](OML-RECOVERY.md) exercised an actual full ext4 guest disk, four abrupt VM stops and receipt recovery. Test independently administered physical machines over an authenticated private connection, realistic camera originals, sustained network loss and hardware power interruption. Verify queued recovery after offboarding and record disk growth for full revisions. The loopback pilot has no public listener, hosted identity boundary or distributed filesystem lock.
