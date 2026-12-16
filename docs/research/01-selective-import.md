# 01 · Selective import that survives a failed card or backup

**Phase 1 · ING-01, ALB-03, PLAT-01**

Carry out this research brief and return the report below. You are researching Kehpt, a local-first Rust photography app. A photographer wants to pick 40 frames from a 4,000-photo card, copy them to two drives and resume after an interruption. **What should Kehpt remember so a retry copies exactly the intended photos and never reports an incomplete backup as safe?**

## Start with the shipped behaviour

[Desktop RC 8](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.8) has progressive thumbnails, a read-only contact sheet, a CLI import plan, SHA-256 verification, stop and retry, filename presets and optional RAW-paired JPEG skipping. A user can page through the card without restricting the import to those pages. Selecting individual files across pages is the gap to investigate.

Read [the contact sheet](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt-desktop/src/strip.rs#L214) and [the import planner](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt/src/transfer/ingest.rs#L67) first. Look up [companion files](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt/src/transfer.rs#L431) or [the pairing rules](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt/src/photo.rs#L273) as needed. Compare one documented workflow from [Importal](https://github.com/f3torrents/Importal) or [Photoboggan](https://github.com/alexh3o/photoboggan).

## Investigate

1. Compare saving relative paths with freezing a verified selection manifest. Trace selection, preflight, copy, verification and retry. Decide how to detect a different card mounted at the same path, renamed photos, changed bytes and unsafe links. Explain the cost of hashing on a slow card.
2. Sketch the simplest keyboard-accessible GNOME-style selection flow. Define “all” when only one page has loaded. Show the counts and exact warning a user sees before excluding any JPEGs from both destinations.
3. Work through `A.NEF`, `A.JPG`, `A.xmp`, `A.NEF.xmp`, `A.JPG.xmp` and `sub/A.JPG`. The user explicitly selects the JPEG and enables paired-JPEG skipping. Give a decision table for that conflict, the RAW alone and the whole pair. Include the two output trees and report entries for one case.
4. Design a disposable test that stops after the primary copy and before backup verification. Include changed media on retry and an existing edited XMP. Specify what must remain untouched and how to verify completion. Separate a simulated I/O failure from physical exFAT testing.

**Hand back** one proposed manifest record, a state diagram or transition table, and a first pull request that can ship before a full job queue. Name the contract the catalogue may consume after a successful import. Leave catalogue ranking to task 02.

## Research rules and return format

Work independently in one chat. Spend at most 20 minutes if you can track time. Prioritise the two Rust files marked as starting points and one external primary source. If access or message limits intervene, return a partial report immediately with the missing evidence named. No background work, code changes, uploads, purchases or account setup.

Use the [seven-phase roadmap](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/ROADMAP.md#seven-phase-photography-roadmap) for scope and the [RC 8 release](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.8) for shipped features. Repository links pin commit `5dc88dc`. If GitHub’s viewer fails, try the same path after `https://raw.githubusercontent.com/a45674567/kehpt/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/`. Report unverified claims as hypotheses.

Respect [Kehpt’s licensing boundaries](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/LICENSES-THIRD-PARTY.md#photography-workflow-references). Use external workflows as references. Propose original Rust work, preserve local operation and originals, and use only synthetic or explicitly licensed public test media. Flag unknown licence terms. No copied code or assets.

Return **one Markdown reply of 500–850 words** titled `report-01-selective-import.md`. The project owner will paste it into the development chat. No other chat has access to your findings unless the owner shares them. Include these sections in order.

1. **Decision** — Recommend one next change, who benefits and why. Give confidence and one finding that would change your mind.
2. **Evidence** — Cite specific Kehpt paths and symbols plus direct external links. Distinguish observed behaviour, published claims, calculations and proposals.
3. **Trade-offs** — Include the requested task-specific material, the strongest alternative and one reason to defer it.
4. **First pull request** — Name affected files, a short implementation sequence, dependencies on other tasks, effort in engineer-days with assumptions, and a rollback or fallback.
5. **Acceptance checks** — Give at least three reproducible cases with inputs, expected outcomes and pass criteria. Label unrun tests and proposed thresholds. End with the most important unresolved question.
