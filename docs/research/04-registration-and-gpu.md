# 04 · Reliable alignment for HDR, focus stacks and panoramas

**Phases 6–7 · Studio sequence processing and GPU finishing**

Carry out this research brief and return the report below. You are researching Kehpt, a local-first Rust photography app. A landscape photographer combines three bracketed frames, then tries a handheld panorama with slight rotation. **Which registration improvement should ship first, and how should Kehpt detect when a merge is unsafe?**

## Start with the shipped behaviour

[RC 8 Studio](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/docs/studio.md#work-in-studio) handles translation-aligned fusion, HDR, and focus stacking with limited breathing compensation. It joins horizontal or vertical sweeps in either direction. The optional GPU pass handles finishing. Registration and blending currently run on the CPU. Existing limits include 32 frames and 240 megapixels of combined input.

Start with [stack alignment](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt/src/stack/align.rs) and [panorama registration](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt/src/panorama.rs#L159). Consult [breathing correction](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt/src/stack/align/breathing.rs) or [CPU and GPU finishing](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/crates/kehpt/src/studio/grade.rs) as needed. Compare one approach from [RustORamaGUI](https://github.com/Jarnold93/RustORamaGUI) and an independent paper or technical reference on robust registration.

## Investigate

1. Compare a constrained similarity transform with a more general projective or lens-aware approach. Distinguish camera rotation, focus breathing, parallax and moving subjects. Which pieces can stacks and panoramas share safely? Identify one scene where the more flexible model makes the result worse.
2. Work through a three-frame exposure bracket with moving leaves, a focus stack with a small scale change, and a rotated panorama with repeated windows. For each, specify when to accept, fall back or stop. Give the message a photographer should see for a low-confidence result.
3. Design a synthetic fixture with known transforms, an occlusion and a deliberately wrong match. Add one public real-world sequence with clear usage terms, or document the missing evidence. Define measurements for registration error, ghosting or seams, and accidental rejection of valid sequences.
4. Estimate peak memory for six 24 MP RGB float32 frames, including at least one intermediate buffer. Identify a candidate GPU operation only if the transfer and synchronization costs could pay off. Specify a CPU reference, numerical tolerance, device-loss fallback and separate tests on Metal, Vulkan and DirectX. Distinguish software adapters from physical hardware.

**Hand back** a transform decision table, one worked memory calculation and a staged Rust proposal. Select one algorithm or diagnostic for the first pull request. State when to defer acceleration and how to avoid publishing a partial output after cancellation. Leave single-image AI and RAW colour changes to task 03.

## Research rules and return format

Work independently in one chat. Spend at most 20 minutes if you can track time. Prioritise the two Rust files marked as starting points and one external primary source. If access or message limits intervene, return a partial report immediately with the missing evidence named. No background work, code changes, uploads, purchases or account setup.

Use the [seven-phase roadmap](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/ROADMAP.md#seven-phase-photography-roadmap) for scope and the [RC 8 release](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.8) for shipped features. Repository links pin commit `5dc88dc`. If GitHub’s viewer fails, try the same path after `https://raw.githubusercontent.com/a45674567/kehpt/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/`. Report unverified claims as hypotheses.

Respect [Kehpt’s licensing boundaries](https://github.com/a45674567/kehpt/blob/5dc88dc30623eaf29c8518e5c05f2c16fd79ed34/LICENSES-THIRD-PARTY.md#photography-workflow-references). Use external workflows as references. Propose original Rust work, preserve local operation and originals, and use only synthetic or explicitly licensed public test media. Flag unknown licence terms. No copied code or assets.

Return **one Markdown reply of 500–850 words** titled `report-04-registration-and-gpu.md`. The project owner will paste it into the development chat. No other chat has access to your findings unless the owner shares them. Include these sections in order.

1. **Decision** — Recommend one next change, who benefits and why. Give confidence and one finding that would change your mind.
2. **Evidence** — Cite specific Kehpt paths and symbols plus direct external links. Distinguish observed behaviour, published claims, calculations and proposals.
3. **Trade-offs** — Include the requested task-specific material, the strongest alternative and one reason to defer it.
4. **First pull request** — Name affected files, a short implementation sequence, dependencies on other tasks, effort in engineer-days with assumptions, and a rollback or fallback.
5. **Acceptance checks** — Give at least three reproducible cases with inputs, expected outcomes and pass criteria. Label unrun tests and proposed thresholds. End with the most important unresolved question.
