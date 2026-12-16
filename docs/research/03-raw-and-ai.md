# 03 · Trustworthy RAW previews and AI output

**Phases 4–5 · EDIT-02, EDIT-04, EDIT-05, RET-01, RET-02**

Carry out this research brief and return the report below. You are researching Kehpt, a local-first Rust photography app. A photographer checks fine hair and fabric at high magnification, reduces noise and exports a print TIFF. **Which single change would most improve confidence that the preview predicts the export?**

## Start with the shipped behaviour

[RC 8 Studio](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/docs/studio.md#work-in-studio) has linear RAW development, neutral sampling, 192- and 384-pixel detail previews, local tiled SwinIR and Real-ESRGAN, strength blending and integer or float TIFF output. Studio and the browser editor have different edit and camera-profile capabilities. Optional BiRefNet Lite and ViTMatte belong to the masking workflow. Verify which paths actually share processing before making a recommendation.

Read [Studio orchestration](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt/src/studio.rs#L183) and [enhancement](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt/src/enhance.rs#L237) first. Consult [RAW decoding](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt/src/photo.rs#L121), [the generated DNG](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt/tests/common/dng.rs) or [mask checks](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/RELEASE.md#automatic-mask-checks-on-main) as needed. Compare one relevant technique from [SwinIR](https://github.com/JingyunLiang/SwinIR), [Real-ESRGAN](https://github.com/xinntao/Real-ESRGAN) or [ViTMatte](https://github.com/hustvl/ViTMatte).

## Investigate

1. Trace the same oriented source pixel through a detail preview and full render. Mark white balance, colour space, numerical range, crop coordinates, model context, blending and output encoding. Flag anything you cannot verify. Identify the most consequential mismatch a photographer could see.
2. Compare two remedies for that mismatch. Examples include expanding tile context and cropping back, sharing a transform between paths, or showing an accurate full-render proof on demand. Explain what each costs in memory and wait time on an 8 GB laptop.
3. Design an apples-to-apples comparison using an exposure ramp, odd crop origin, a repeated fabric pattern crossing a tile boundary and one legally usable hair or translucent-edge example. State the comparison colour space and crop. Include a zero-strength control, a seam or colour metric and a human inspection step for invented detail. Explain which tests require a real camera or print.
4. Decide whether a change to the model, decoder or processing order is warranted. Check the terms for any proposed weights, conversion and runtime separately. Preserve existing saved edits and keep an offline CPU path when models are missing.

**Hand back** a compact processing diagram and a test matrix with a reference, measurement and proposed failure threshold for each case. Pick one regression test and the smallest Rust change it would justify. Leave multi-frame registration and GPU kernels to task 04.

## Research rules and return format

Work independently in one chat. Spend at most 20 minutes if you can track time. Prioritise the two Rust files marked as starting points and one external primary source. If access or message limits intervene, return a partial report immediately with the missing evidence named. No background work, code changes, uploads, purchases or account setup.

Use the [seven-phase roadmap](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/ROADMAP.md#seven-phase-photography-roadmap) for scope and the [RC 8 release](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.8) for shipped features. Repository links pin commit `5dc88dc`. If GitHub’s viewer fails, try the same path after `https://raw.githubusercontent.com/a45674567/kehpt/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/`. Report unverified claims as hypotheses.

Respect [Kehpt’s licensing boundaries](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/LICENSES-THIRD-PARTY.md#photography-workflow-references). Use external workflows as references. Propose original Rust work, preserve local operation and originals, and use only synthetic or explicitly licensed public test media. Flag unknown licence terms. No copied code or assets.

Return **one Markdown reply of 500–850 words** titled `report-03-raw-and-ai.md`. The project owner will paste it into the development chat. No other chat has access to your findings unless the owner shares them. Include these sections in order.

1. **Decision** — Recommend one next change, who benefits and why. Give confidence and one finding that would change your mind.
2. **Evidence** — Cite specific Kehpt paths and symbols plus direct external links. Distinguish observed behaviour, published claims, calculations and proposals.
3. **Trade-offs** — Include the requested task-specific material, the strongest alternative and one reason to defer it.
4. **First pull request** — Name affected files, a short implementation sequence, dependencies on other tasks, effort in engineer-days with assumptions, and a rollback or fallback.
5. **Acceptance checks** — Give at least three reproducible cases with inputs, expected outcomes and pass criteria. Label unrun tests and proposed thresholds. End with the most important unresolved question.
