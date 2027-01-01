# What Kehpt can learn from Greycard

A photographer should be able to **try two looks, judge the difference on one subject and bring the original and its edits back from storage**. Those three tasks drove this change. They use the existing Develop workspace and the existing Open Media List graph. The file format stays at 0.5 and remains independent of Git.

## Try it in Develop

Use this branch's Rust engine. Open a photo in Review and press **E**. To try the build from a checkout or the Linux engineering bundle, use a disposable working copy of a small JPEG shoot. Culling creates a Kehpt project and previews in that folder.

```sh
./kehpt cull /path/to/test-shoot --no-export
./kehpt review /path/to/test-shoot
```

For a source build, run `cargo build --release --locked -p kehpt` and use `target/release/kehpt`. RAW development requires a compatible LibRaw installation. See [native setup](../NATIVE.md).

1. **Save a starting point.** Open **Snapshots**, enter a name such as *Window light* and choose **Add snapshot**. A snapshot includes global settings, curves, repairs, background and local masks. It leaves the current saved edit alone.
2. **Correct a mixed-light scene.** In **Local masks**, add a radial mask, choose its centre and edge, then name it. Adjust warmth toward blue or amber, tint toward green or magenta, and opacity to soften the effect. These are relative linear RGB gains normalized on neutral pixels. They do not measure colour temperature. The mask preview shows the underlying selection even at zero opacity.
3. **Check the affected area.** Set **Measure** to **Selected mask**. Try **RGB parade** for channel differences across the frame or **Vectorscope** for chroma. The centre represents neutral colours. Six targets show the positions of full-intensity RGB primaries and secondaries. Test skin colour against your own reference in the same light.
4. **Check the limits.** Low and High count pixels with any channel at 0 or 255. A saturated pixel can count in both. Clipping paints those cases blue, red and pink respectively. Focus peaking marks strong local edges in green. Check focus at original resolution before rejecting a frame. Low texture, noise, downsampling and sharpening all affect the indicator.
5. **Compare without committing.** Add a second snapshot, reopen the shoot and use **Preview** to recall either version. Undo returns to the previous working edit. Choose **Save** to make the preview current for saved-edit delivery. Remove deletes only the selected snapshot after confirmation.

The tools read the current rendered sRGB preview before JPEG encoding, up to 1,600 pixels on the long edge. RGB, luma, waveform, parade and vector views all use the same sampled area. Mask measurements include pixels with at least 50% geometric coverage. Show mask displays the mask itself. Overlays stay out of saves and downloads.

Snapshots are private to the Kehpt project database and keyed by image ID and original SHA-256. Each image can have 12 distinct names, up to 48 characters each. Keep the database with your backup. A snapshot does not create a Greycard version or an XMP file. The older browser backend and previously released binaries lack these additions. Older readers may reject masks with new non-default fields. Back up the project before testing with an earlier engine.

## Bring back a photo with its edits

Run these commands on a trusted folder of originals. The flag designates files with supported photo extensions as originals. Check the proposed roles first, especially if a folder contains previews or rendered derivatives. Inventory copies **every regular file**, including hidden files, project databases and private metadata. Use a separate, curated delivery folder for clients.

```sh
work=$(mktemp -d)
./oml-convert pack inventory ./shoot "$work/package" --photo-sidecars --dry-run
./oml-convert pack inventory ./shoot "$work/package" --photo-sidecars
list="$work/package/Project.ml"
./oml-convert plan "$list" --select data/A/IMG_0001.CR3
./oml-convert recover "$list" --select data/A/IMG_0001.CR3 --photo-layout --out "$work/one"
```

Substitute the exact portable photo path from the preview. The same commands work with `kehpt oml convert`. A dry run reads names and sizes only. It creates no output and reserves no space. Compare the final inventory with the preview if files may have changed.

| What is on disk | Authoring and recovery behaviour |
| --- | --- |
| `A/IMG_0001.CR3.gcd` | Require the exact full-name companion with this photo. |
| `A/.greycard/IMG_0001.CR3.gcd` | Preserve the hidden edit. Restore it under a generated `.greycard` folder with `--photo-layout`. |
| Both locations, or a `.gcd.other` in either | Keep each copy, report the condition in `review` and leave the choice to the photographer. |
| `A/IMG_0001.xmp` and `A/IMG_0001.CR3.XMP` | Support stem and full-name XMP with lowercase or uppercase suffix. If RAW and JPEG share the stem, require the single XMP from both photos and report it in `shared`. |
| Orphan companion or different card | Unmatched edits remain documents, listed in `unmatched`. A different card's photo never acquires the edit through a basename search. |

Plain inventory retains its generic document behaviour. Photo mode uses standard file roles and `requires` links. An ordinary reader can recover the whole selection to portable paths. The optional layout restores one photo and its directly linked, recognised companions. It generates names from the **portable photo path**, using source labels only to classify the companion. Spaces or Unicode in a source name may therefore yield a renamed group under `data/_mapped`. Consult `photoLayout.paths`. Unrelated dependencies or case-colliding destinations stop layout recovery. Use regular recovery to retain separate portable files in those cases.

The operation verifies the declared bytes and reads the staged files back before publishing a new directory. A missing or damaged required edit stops publication. Matching is by filename convention only. Kehpt neither decodes nor merges Greycard edits. A compatible version of Greycard is still needed to open them. These options apply to package commands. Card import, Library album export and client delivery retain their own policies. See [package safety and storage](oml/OML-PACKAGES.md).

## Feature review

The 15 additions below count user-visible operations or controls once. The counts exclude pre-existing features, individual file extensions and tests.

| Workflow | Added in this branch |
| --- | --- |
| Package and restore (4) | Inventory preview, automatic photo companion links, hidden-folder reconstruction, competing-edit warnings with both copies retained |
| Measure an edit (6) | RGB parade, vectorscope, selected-mask measurements, mean RGB and endpoint counts, clipping overlay, focus peaking |
| Adjust a region (4) | Mask names, opacity, warmth, tint |
| Revisit an edit (1) | Persistent named snapshots with recall, undo and removal |

### Coverage across Greycard's 14 guide chapters

The links below describe Greycard's published workflows. The middle column identifies related Kehpt functionality and limits. Rows cover groups of related tools. They do not establish pixel-level equivalence or identical platform support.

| Greycard chapter | Kehpt coverage after this change | What to try next |
| --- | --- | --- |
| [Library](https://github.com/jessolmstead/greycard/blob/master/docs/guide/library.md) | Offline previews, searchable drives, saved searches, albums, [Lightroom stack review](LIGHTROOM.md#browse-lightroom-stacks), RAW/JPEG pairs, [import checks with badges and backup locations](LIGHTROOM.md#check-imported-files-in-library) and [verified edit restore](LIGHTROOM.md#restore-a-missing-imported-edit) | Check older projects without import reports against an independent inventory. |
| [Import](https://github.com/jessolmstead/greycard/blob/master/docs/guide/import.md) | Date folders, [paired renaming](../NATIVE.md#keep-raw-and-jpeg-together-during-import), backup verification and restart. The source build [preserves Greycard edits](../NATIVE.md#preserve-greycard-edits-during-import) in both locations, including alternate copies. | Check renamed files in Greycard on a disposable working copy. Confirm any internal references still resolve. |
| [Culling](https://github.com/jessolmstead/greycard/blob/master/docs/guide/culling.md) | Stars, decisions, [pinned comparisons across bursts](LIGHTROOM.md#compare-across-bursts), [variation review](LIGHTROOM.md#compare-variations), survey, rating brush, synchronized detail crops and [reversible reject review](LIGHTROOM.md#review-rejected-photos) without moving or deleting files | Check review time and keyboard navigation on real shoots with many versions. |
| [Archives](https://github.com/jessolmstead/greycard/blob/master/docs/guide/archives.md) | [Incremental snapshots and verified restore](LIGHTROOM.md#archive-and-restore-a-project), changed edits, earlier-only files, verified originals and transfer estimates. Interrupted copies can resume after a new check. | Test physical drive disconnects and cross-filesystem restores with real projects. |
| [Develop](https://github.com/jessolmstead/greycard/blob/master/docs/guide/develop.md) | RAW development, tone curves, colour mixer, LUTs, finishing, enhancement, camera ICC input and [manual lens correction](LIGHTROOM.md#correct-lens-distortion) | Check [negative conversion with a measured film base](LIGHTROOM.md#convert-a-film-negative) on real colour and monochrome rolls. Test real lenses against calibrated targets. Automatic profiles remain open. |
| [Masks](https://github.com/jessolmstead/greycard/blob/master/docs/guide/masks.md) | Linear, radial, brush, subject and matte masks with invert, feather, refinement, local colour and opacity. Native Develop adds [luminance masks](LIGHTROOM.md#select-a-luminance-range) and [sampled colour ranges](LIGHTROOM.md#select-a-colour-range). | Check sample accuracy on calibrated colour targets. Evaluate skin and hair edges on varied lighting. |
| [Crop and retouch](https://github.com/jessolmstead/greycard/blob/master/docs/guide/crop-and-retouch.md) | [Reversible crop, rotate, flip and straighten](LIGHTROOM.md#crop-a-photo), spot repair, clone, heal and backdrop controls | Check repairs and masks near tilted crop edges against reference renders. |
| [Scopes and colour](https://github.com/jessolmstead/greycard/blob/master/docs/guide/scopes-and-color.md) | [Native histogram, waveform, RGB parade and vectorscope](LIGHTROOM.md#read-the-waveform-parade-and-vectorscope), [mask coverage and mean RGB](LIGHTROOM.md#measure-a-mask), endpoint warnings, [native focus peaking in Loupe and Compare](LIGHTROOM.md#inspect-focus-at-11) and [full-resolution RGB pins](LIGHTROOM.md#compare-rgb-readings) | Validate monitor and printer profiles before claiming soft proofing. |
| [Presets and history](https://github.com/jessolmstead/greycard/blob/master/docs/guide/presets-and-history.md) | Undo, redo, copy and paste, partial XMP translation, persistent variations and [per-version choices on proof returns](LIGHTROOM.md#compare-changed-favourites), [private delivery records](LIGHTROOM.md#find-an-exported-jpeg) and [verified copies of delivered edits](LIGHTROOM.md#reopen-a-delivered-edit) including [moved originals](LIGHTROOM.md#after-moving-an-original) | Measure search time on large reorganised projects on external drives. |
| [Camera match](https://github.com/jessolmstead/greycard/blob/master/docs/guide/camera-match.md) | Paired style learning, adaptive curves, colour difference checks and camera ICC input | Reserve unseen camera RAW/JPEG pairs by light source. Report colour errors by scene before recommending a match. |
| [Merge](https://github.com/jessolmstead/greycard/blob/master/docs/guide/merge.md) | HDR, fusion, panorama and focus stacks with [reopenable TIFFs](studio.md#reopen-a-saved-merge), saved transforms and source matching | Compare results across RAW decoder versions and GPU adapters. Linear DNG output needs separate reader validation. |
| [Export](https://github.com/jessolmstead/greycard/blob/master/docs/guide/export.md) | [16-bit and float working TIFFs](LIGHTROOM.md#save-a-working-tiff), headless saved-edit delivery, [resumable JPEG batches](LIGHTROOM.md#resume-a-jpeg-batch), long-edge sizing, [resumable private proofs](LIGHTROOM.md#resume-a-proof-gallery), [saved client selections and edit choices](LIGHTROOM.md#resume-a-client-delivery) and [external editor copies with verified returns](LIGHTROOM.md#edit-a-copy-in-another-application) | Test interrupted galleries on external drives and verify returns against large real projects. |
| [Preset format](https://github.com/jessolmstead/greycard/blob/master/docs/guide/preset-format.md) | Existing Kehpt recipes, [versioned XMP and legacy examples](LIGHTROOM.md#version-1-examples) and a [preset compatibility report](LIGHTROOM.md#review-preset-compatibility) | Compare mapped controls with installed Lightroom collections and independent reference renders. |
| [Settings](https://github.com/jessolmstead/greycard/blob/master/docs/guide/settings.md) | System theme, workspace sizes, shortcuts, optional local models and [preview memory budgets and histogram preferences](LIGHTROOM.md#choose-preview-settings) | Check memory use and keyboard access across platforms and display sizes. |

### Adoption order

1. **First, make missing edits visible in Library and Import.** Reuse the manifest pairing rules. Require a successful restore with a real edited Greycard shoot, two cards with repeated names and an unplugged drive before enabling any automatic behaviour.
2. **Then make versions deliverable.** Bind a proof and its exported JPEG to the same snapshot. Verify the exported pixels and recipe fingerprint after a restart. Keep private snapshots out of the client gallery.
3. **Next, measure colour and geometry.** Compare pinned RGB values, range masks and nondestructive crops with reference images. Defer camera-specific models, learned denoising, film simulation and lens data until there are independent quality checks and clear redistribution terms.

## Sources and checks

This review used Jess Olmstead's [Greycard overview](https://github.com/jessolmstead/greycard), [user guide](https://github.com/jessolmstead/greycard/blob/master/docs/user-guide.md), the chapters linked above and the [roadmap](https://github.com/jessolmstead/greycard/blob/master/docs/roadmap.md). Planned work was kept separate from documented behaviour. Greycard publishes under the [GPL](https://github.com/jessolmstead/greycard/blob/master/LICENSE). Kehpt's implementation uses its own code and existing dependencies. No Greycard source, models, presets, film data or artwork are bundled.

For Kehpt's existing capabilities see [feature coverage](feature-coverage.md), [native workflows](../NATIVE.md) and [Studio](RUST-PORT.md). The [scope tests](../crates/desktop/kehpt/src/edit/scopes.rs), [mask tests](../crates/desktop/kehpt/src/retouch/gradient.rs), [snapshot tests](../crates/desktop/kehpt/src/edit/snapshots.rs), [browser checks](../frontend/browser/smoke.cjs) and [package tests](../crates/lib/oml-convert/tests/pack.rs) exercise generated images and synthetic companion bytes. This is a workflow comparison. No Greycard session, physical camera calibration, real NAS outage or cross-platform colour comparison was performed.
