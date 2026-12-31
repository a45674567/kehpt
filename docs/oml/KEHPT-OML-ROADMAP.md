# Kehpt and Open Media List
## A roadmap for portable media, review and shared storage

**Architecture** · Use the existing Kehpt repository. Keep Open Media List (OML) independently releasable. Build the product around one promise.

> A photographer can send a verified selection to an editor. The editor can find a moment, get feedback and hand the project to an archive. Every recipient can check what they have, even if the original service disappears.

[Engineering backlog](KEHPT-OML-BACKLOG.csv) · [Implementation status](../IMPLEMENTATION-STATUS.md) · [Try the handover](OML-HANDOVER.md) · [Run the review demo](../../services/studio/README.md) · [Read the standard](../../standards/open-media-list/SPECIFICATION.md) · [Existing photography roadmap](../../ROADMAP.md)

**Start with the handover.** Kehpt already knows which bytes an album owner chose. Let a recipient check those bytes, then build search and review on the same identities. Defer the writable virtual drive until real editing sessions prove the need and the implementation survives disconnections. A damaged project is much more expensive than a slow download.

## 1. What fits in one repository

Base reviewed at [Kehpt e70e409](https://github.com/a45674567/kehpt/tree/e70e409f0613850861dc7ec21a3e596b7defa6f8), after the Desktop RC 8 release. This branch keeps the application paths and Git ancestry. Packaging now references the OML Rust library. The OML import combines the 0.5 format and 0.5.1 optional tooling. These numbers have separate release schedules.

| Location | Responsibility | Implementation state |
|---|---|---|
| `kehpt`, `kehpt-desktop`, `kehpt-render` under `crates/` | Native engine, desktop and rendering | OML command and Library controls added |
| `kehpt/` | Python reference application | Existing, unchanged |
| `standards/open-media-list/` | Rules, examples, conformance, reference readers, converters, governance and optional adapters | Imported. Can be extracted and tested in isolation |
| `integrations/oml/` | Translate a completed native gather receipt into a detached list | Working Python prototype, local tests |
| `standards/open-media-list/rust/src/lib.rs` | Extract parse, validate, plan and write operations from the standalone Rust CLI | Implemented with independent build and lockfile |
| `crates/kehpt-oml/` | Map album, sidecar and proof relationships, approved locations and application diagnostics | Implemented in `crates/desktop/kehpt/src/oml.rs`. A separate crate is optional |
| `crates/kehpt-index/`, `crates/kehpt-transfer/` | Share indexing and recovery logic when two consumers need it | Proposed extractions from existing code |
| `apps/review/`, `services/workspace/`, `services/worker/` | Optional browser review, authorization, synchronization and media jobs | Local browser, indexing and storage pilot in `services/studio/`. Hosted services outstanding |
| `integrations/editors/`, `apps/mount/` | Editor connectors and separately installed drive client | Read-only rclone mounting and marker CSV in the pilot. OS and editor tests outstanding |

**One-way dependency.** The desktop launches the CLI, which calls the Kehpt adapter. The adapter calls the OML library. The library imports no Kehpt, Git, cloud or account code. The product may cache any parsed list, and must retain the exact input snapshot. Validate and plan locally with no device scan or network requests. Resolve store aliases only from operator-approved mappings.

**Technology choice.** Reuse Rust for the native path and expose a small library before considering a C ABI. Retain C++ as an independent interoperability check. Use Python as a reference and for the current bridge. Stay with SQLite locally. Start a team pilot with one service, PostgreSQL, an object store and a worker. Split services when utilization or security boundaries justify it. Keep plain folders first-class. Offer git-annex for content availability and DataLad for trusted dataset operations when requested. Keep branch history, annex keys, object-store credentials and provider protocols outside the wire grammar.

### What survives an export

| Information | Authoritative home | Handover rule |
|---|---|---|
| Approved project revision, asset/file/copy IDs, dependency edges, roles, size, hashes and permitted storage hints | Immutable, versioned `.ml` snapshots | A change produces a child revision. Preserve unknown extensions and prior snapshots. An identical digest alone never merges two creative identities |
| Camera originals, edits, XMP, proxies, colour transforms, captions and renders | Ordinary media or application files | Reference the exact bytes and declare relationships where known. Keep the native project for editing |
| Ratings, masks, model indexes, People data, source paths, local aliases and transfer logs | Private application state | Export only deliberately selected artifacts. A proxy and an editable original have different purposes |
| Review threads, annotations, decisions and requested changes | Version-bound event records | Provide an offline review export keyed by revision, file ID and rational time. Include it as an explicit document when approved. Keep permissions separate |
| Team roles, invitations, link secrets, billing, tokens and audit access | Protected service or local credential store | Never treat a manifest as authority to read, publish, execute or delete anything |

A recipient must be able to leave with all authorized bytes, the list, original project files, metadata and permitted feedback. Expiring a link stops future access through that link. It cannot recall a file someone downloaded.

## 2. What is already working

Kehpt has [verified import and album pinning](../studio.md), local search of disconnected drives, optional visual search, speech and People tools, read-only remote browsing, non-destructive development and [offline proof galleries](../../NATIVE.md). Its [gather](../../crates/desktop/kehpt/src/library.rs) writes a [transfer report](../../crates/desktop/kehpt/src/transfer.rs). The prototype checks that report and re-reads only its destinations. It emits a fresh list referring to a movable folder called `gathered`. It never copies the transfer log into the list.

The [native workflow](OML-HANDOVER.md) builds a self-contained package from a saved album or local brief. The catalogue retains album identities across rescans. Senders and recipients can preview the exact selection and confirm a checked transfer. A recipient can resume using verified destination files if a source goes offline. The [local review service](../../services/studio/README.md) adds offline project pins, shot and caption search, browser approvals, read-only storage access and conflict handling. The [storage guide](OML-STORAGE.md) covers bounded range downloads, monthly USD limits, offline verification and recovery. The [drive guide](OML-DRIVE.md) compares local and remote reads, preloading, offline editing and editor readiness. The [collaborative editing guide](OML-EDITS.md) covers timed file locks, conflicts, save recovery and a measured restore. The [offline exchange guide](OML-SYNC.md) covers scoped submissions, reconnect order and permission checks. The [media transfer trial](OML-MEDIA-SYNC.md) measures block reuse and recovery after two interruptions with recordings up to 1 GiB plus a WAV header. The [two-guest drill](OML-RECOVERY.md) tests disk exhaustion and four abrupt restarts over [mutual TLS](OML-SECURE-SYNC.md), including one after acknowledgement. The [client delivery guide](OML-DELIVERY.md) covers branded collections and restrictions inherited across logical drives, projects and folders. The [feedback guide](OML-FEEDBACK.md) covers local mentions, attachments and offline verification. The [comparison guide](OML-COMPARISON.md) covers synchronized previews, thread decisions and per-revision approvals. The [media workflow](OML-MEDIA.md) now resolves conflicting metadata, exports approved fields, maps variable-rate frames and evaluates search against labelled moments. The [video tag guide](OML-VIDEO-TAGS.md) covers approval and withdrawal. The [offline Python SDK](../../standards/open-media-list/SDK.md) includes measured BagIt and RO-Crate round trips. See the [test results and remaining gates](../IMPLEMENTATION-STATUS.md). The schedule below is the original planning estimate. Delivery state is recorded per backlog item.

**Why this matters.** In [three earlier synthetic handovers](../../integrations/oml/field-guide-results.json), an unavailable declared dependency blocked each job. When a required edge was omitted, all three inventories could pass while losing an XMP, caption or archive note. The product must compare a plan with a separately agreed job brief and inspect the actual edit where supported. Display separate results for list validity, declared coverage, bytes verified, references checked and application playback. An unperformed check stays unknown.

## 3. Where Shade sets the benchmark

The following maps published functionality to independent implementation work. The linked pages document the vendor's claims. No hands-on Shade performance or security comparison was run.

| Workflow and source | What Kehpt can reuse | Target capability and release gate |
|---|---|---|
| [Metadata and views](https://shade.inc/pricing) | Catalogue, albums, tags, saved searches | M2. EXIF, IPTC, XMP, timecode, typed fields, saved columns and export with provenance |
| [Search](https://shade.inc/features/ai-search) | Optional CLIP, transcript segments, People, representative frame | M2. Find a shot or spoken phrase, jump to its time range and review suggested tags. Measure relevance and privacy |
| [Proxies and playback](https://academy.shade.inc/assets/markdown) | Local previews and media tools | M2. Background jobs, scrubbing, web playback, selectable proxy download and relink to verified originals |
| [Review, approval and versions](https://shade.inc/features/review-approval) | Proof images, private fingerprints and returned favourites | M3. Threaded time-range notes, annotations, attachments, mentions, private comments, version comparison and explicit sign-off |
| [Client delivery](https://shade.inc/features/client-delivery) | Local proof gallery and orders | M3. Branded collections, restricted metadata, password, expiry, disable/re-enable, separate proxy and original permissions |
| [Teams and drives](https://academy.shade.inc/workspaces-and-drives/setting-up-workspaces-and-drives) | Local drives and albums | M3–M4. Workspace, guest and drive roles, folder/file controls, administration, audit history, notifications and activity export |
| [Storage and access](https://shade.inc/features/access) | Read-only rclone pulls, retries and modeled costs | M4–M6. Live NAS and S3 qualification, managed storage, concurrent filesystem mounts and conflict-safe writeback |
| [Offline pins](https://academy.shade.inc/shadefs/pinning-files-offline) and [cache](https://academy.shade.inc/shadefs/managing-the-shadefs-cache) | Verified offline pins, bounded block cache, prefetch and reconnect over loopback | M4–M5. Filesystem mount trials, editor performance and platform qualification |
| [Premiere workflows](https://academy.shade.inc/guides) and [developer tools](https://academy.shade.inc/developers) | CLI, reference readers and adapters | M2–M5. Local SDK, edit interchange, Premiere markers, scoped REST and webhooks. Validate demand for S3 compatibility and MCP |
| [Enterprise controls](https://shade.inc/pricing) | Existing local trust boundary | M3 baseline security, M6 SAML/OIDC, SCIM, retention, recovery drills and independently assessed controls |

**Product choices.** Match the outcomes users care about. Keep Kehpt's own interaction design, terms, source and models. Follow the [clean-room and local-first rules](../feature-coverage.md). Add Resolve, Lightroom Classic and archive handovers as Kehpt priorities. Their inclusion is a proposed extension of the benchmark. No hosted signup, telemetry, face processing or upload is implicit in opening a file.

## 4. Release sequence

Indicative elapsed time from kickoff for four to six engineers with product design, QA and security support. These are planning estimates, independent of OML version numbers. A small team should finish M1 and M2 before committing to a hosted service. Every later date depends on the preceding acceptance evidence.

| Stage | Timing | What a user can do | Acceptance decision |
|---|---|---|---|
| M0 · Combine | Now to week 2 | Run the local bridge and extract the standard by itself | Review import provenance, rights and CI. Preserve existing desktop and Python release paths |
| M1 · Handover | Weeks 3–6 | Export a selection with its companions, open a received list and repair missing paths by content | Correct card and sidecars, safe cancellation, no silent substitutions or overwrite, unknown scope visible |
| M2 · Find and deliver | Weeks 7–13 | Find a moment, play a proxy, collect the originals and pass a verified project to another app | Three representative jobs assessed against a manual baseline. Hold the release if any required item is silently lost |
| M3 · Review together | Months 4–6 | Invite a client to a private browser review, compare revisions and deliver an approved cut | New revisions never inherit approval. Unauthorized assets, originals and internal notes cannot be retrieved |
| M4 · Shared storage | Months 7–9 | Connect existing storage or use managed storage, resume transfers and pin a project | Recover from interruption and quota exhaustion. Rebuild from exported lists and authorized files without the service |
| M5 · Edit in place | Months 10–14 | Mount read-only drives and edit selected media through familiar file paths | Real editor seek, reconnect and offline tests pass on each advertised OS. Verify delivered originals separately |
| M6 · Shared writes and enterprise | Months 15–24+ | Save remote edits safely, recover old versions and administer larger teams | No lost acknowledged save in fault drills. Complete restore, offboarding, audit and independent security review before broad availability |

**Keep the existing photography work moving.** Reserve one engineering lane for import interruption, search relevance, false matches, calibrated RAW output, enhancement quality, lens movement, GPU checks and the existing camera and mask trials. Do not tie those releases to cloud readiness.

### First 90 days

1. **Days 1–14, standards and release leads.** Review the imported subtree independently. Run the bridge on a fresh checkout. Add a release inventory check for accidental inclusion in application packages. Confirm the external implementer and pilot protocol. Record unresolved rights before any public push.
2. **Days 15–30, native lead.** Extract reusable Rust calls. Persist a mapping from private Kehpt IDs and revisions to public UUIDs. Keep the source receipt private. Test that a rescan retains identity, a replacement changes file identity and an earlier snapshot still opens. Support reversible filename mapping.
3. **Days 31–45, desktop and QA.** Add Export Open Media List and Open Media List. Choose a purpose such as review, retouch, conform or preservation. Show exact required files, missing companions, bytes still to fetch and unresolved scope before transfer. Allow an explicit inventory-only export. Never promote it to a verified job.
4. **Days 46–60, media lead.** Index shots and transcript spans with rational time bases. Generate immutable proxy versions with source digests and render settings. Start with one supported codec path. Test audio offsets, variable frame rate and a changed colour transform.
5. **Days 61–75, integration lead.** Demonstrate RAW plus XMP and an editorial timeline with sound, captions and LUT. Retain Lightroom catalogues and Resolve projects where needed. Test an archive return with checksums and notes. Produce an SDK example that validates, plans, maps stores, verifies and restores offline.
6. **Days 76–90, pilot lead.** Compare manual and assisted handovers on authorized jobs. Log preparation time, active operator minutes, bytes moved, wrong substitutions, reopen success and what was missing. Publish only consented, anonymized results. If pilot recruitment slips, report the missing evidence.

### How to decide what to fund next

- **Before hosted review**, have at least two pilot teams repeat a handover without engineering help and identify a recurring feedback or delivery bottleneck. Require zero silent omissions against agreed answer keys. A failed pilot redirects effort to M1.
- **Before managed storage**, measure stored GB-months, indexing minutes, cache misses, downloads, egress, support time and cost per delivered project. Give users a dry-run estimate, budget cap and explicit opt-in. A local file remains free to read offline.
- **Before the virtual drive**, compare a verified local gather with range streaming on the same network and edit. Measure time to first frame, p95 seek time, dropped frames, bytes fetched and cache hit rate. Proceed when an actual editor benefits. Keep local gather as the fallback.
- **Before shared writes**, journal changes durably, require a base object version, publish atomically and retain both candidates on conflict. Handle temp-file rename, stale leases, power loss, disk full and revocation. Block writes on unsupported filesystems. Never resolve a creative conflict solely by modification time.
- **Before enterprise rollout**, prove tenant isolation across thumbnails, search indexes, media and exports. Revoke users and links, rotate secrets, restore a backup into an isolated environment and document recovery targets. An audit or certification requires separate evidence.

## 5. Independent standards track

The earlier v1 plan predated native `.ml`. Keep its field tests and governance bar. Apply the current [specification](../../standards/open-media-list/SPECIFICATION.md) for the format. Maintain native 0.3–0.5 reads, explicit [legacy conversions](../../standards/open-media-list/legacy/README.md) for 0.1–0.2, and scoped BagIt, RO-Crate, MHL and timeline exchanges with loss reports. Never silently discard unknown extensions or claim that a file inventory recreates application edits.

- **0.6 proposal.** Capture field failures and publish tested companion profiles. First try adapters, guidance and fixtures. Change the wire rules only for a demonstrated interoperability gap.
- **0.9 freeze.** Require an outside reader and exporter exchanging both ways, three independent authorized handovers in photography, editorial and preservation, a real 50–100 GB mixed project and two operating systems including one outside Linux. Resolve identifiers, compatibility, governance and rights. Track these in the [pilot records](../../standards/open-media-list/governance/PILOT.md).
- **1.0 candidate and release.** Freeze examples, compatibility matrix and signed-off release inventory. Allow at least 30 days for public review. Restart on behavioral change. Require both maintainers to approve the same digest, then release a standalone kit with known limits and a maintenance policy. Hosted features never gate the format.

## 6. How to review and release the branch

1. Review the local branch against `e70e409f0613850861dc7ec21a3e596b7defa6f8`. The import is a snapshot of both supplied kits. Original archives remain intact. Preserve any independent upstream history if a canonical OML Git repository is later designated.
2. Keep OML's Rust directory excluded from the root Cargo workspace so that both lockfiles remain usable. Run the [separate CI checks](../../.github/workflows/oml.yml) alongside existing app tests. Verify a fresh extraction with Git and networking absent at runtime.
3. Resolve [publication rights](../../standards/open-media-list/governance/CHARTER.md#rights-review-before-distribution) before pushing to the public repository. Review the app package contents. Keep desktop tags under `desktop-v*`, existing Python releases under `v*` and future standard releases under `oml-v*`. A standard tag must never trigger an app publication.
4. Land the self-contained standard, bridge and product work as independently reviewable changes. The workspace uses a separate database. Revert the native adapter and its Cargo path dependency before removing the library. For later schema changes, back up before migration, rehearse rollback and retain the previous exporter until round trips pass.

**Success measure** · Count accepted handovers that a second operator can verify and reopen using an agreed checklist without needing the sender's database or service. Record failures and time spent alongside the success rate.
