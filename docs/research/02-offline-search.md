# 02 · Fast offline search without false duplicate or identity claims

**Phases 2–3 · SRCH-01, SRCH-02, SRCH-04, SRCH-06, CAT-05, CULL-05**

Carry out this research brief and return the report below. You are researching Kehpt, a local-first Rust photography app. A photographer searches a disconnected archive for “evening ceremony”, uses a reference image and downranks “empty room”. **When should Kehpt move beyond exact vector ranking, and what would prove the change preserves useful results?**

## Start with the shipped behaviour

[RC 8 Library](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/docs/studio.md#search-by-example-and-description) already supports mixed queries, saved searches, legacy FP32 and compact 512-dimensional FP16 embeddings, opt-in People confirmation and suggested keywords. Similar photos can be dismissed. Whole-file SHA-256 matches remain distinct from visual similarity.

Read [the scoring function](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt/src/models.rs#L424) and [SQL filters](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt/src/library.rs#L482) first. Check [the evaluator](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt/src/library/evaluation.rs#L66) or [visual duplicates](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt/src/people/duplicates.rs) as needed. Use [rclip](https://github.com/yurijmikhalevich/rclip) for an external comparison. [Diem](https://www.downloaddiem.com/) is a workflow reference only.

## Investigate

1. Trace a saved query from reference validation through filtering and ranking. Identify what runs once per query and once per candidate. Find one plausible bottleneck and state how you would falsify it before changing storage.
2. Compare a better filtered exact scan with one maintained, Rust-compatible approximate nearest-neighbour option. Calculate raw vector storage at 100,000 and one million assets. Separate raw bytes, index overhead, working memory and rebuild cost. Explain which query selectivity makes either approach worthwhile.
3. Propose a repeatable test with a small, licensed, human-labelled public set for relevance and deterministic synthetic vectors for scale. Include cold and warm p95 latency, recall@10 against exact ranking, relevance against labels, and a restrictive album filter. Explain why matching the old order alone cannot validate relevance.
4. Stress the recommendation with a missing drive, changed preview, model upgrade and interrupted reindex. Distinguish exact duplicates, a near-identical burst with two deliberate picks and a suggested face match. Specify what requires confirmation, which dismissals survive and how to revoke People data. Use synthetic identities for logic tests. Never infer real face accuracy from them.

**Hand back** a two-option cost table, one sample evaluation record and a decision rule for switching strategies. Propose a reversible first pull request, even if that is only instrumentation. Describe how a stale index is detected and bypassed. Leave file transfer and image rendering to the other tasks.

## Research rules and return format

Work independently in one chat. Spend at most 20 minutes if you can track time. Prioritise the two Rust files marked as starting points and one external primary source. If access or message limits intervene, return a partial report immediately with the missing evidence named. No background work, code changes, uploads, purchases or account setup.

Use the [seven-phase roadmap](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/ROADMAP.md#seven-phase-photography-roadmap) for scope and the [RC 8 release](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.8) for shipped features. Repository links pin commit `5dc88dc`. If GitHub’s viewer fails, try the same path after `https://raw.githubusercontent.com/a45674567/kehpt/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/`. Report unverified claims as hypotheses.

Respect [Kehpt’s licensing boundaries](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/LICENSES-THIRD-PARTY.md#photography-workflow-references). Use external workflows as references. Propose original Rust work, preserve local operation and originals, and use only synthetic or explicitly licensed public test media. Flag unknown licence terms. No copied code or assets.

Return **one Markdown reply of 500–850 words** titled `report-02-offline-search.md`. The project owner will paste it into the development chat. No other chat has access to your findings unless the owner shares them. Include these sections in order.

1. **Decision** — Recommend one next change, who benefits and why. Give confidence and one finding that would change your mind.
2. **Evidence** — Cite specific Kehpt paths and symbols plus direct external links. Distinguish observed behaviour, published claims, calculations and proposals.
3. **Trade-offs** — Include the requested task-specific material, the strongest alternative and one reason to defer it.
4. **First pull request** — Name affected files, a short implementation sequence, dependencies on other tasks, effort in engineer-days with assumptions, and a rollback or fallback.
5. **Acceptance checks** — Give at least three reproducible cases with inputs, expected outcomes and pass criteria. Label unrun tests and proposed thresholds. End with the most important unresolved question.
