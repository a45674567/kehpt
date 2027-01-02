# Continue a shoot in Kehpt

[Desktop RC 12](../README.md#downloads) opens a photo folder or a Lightroom Classic catalog in one native window. Migration has been tested with synthetic catalogs. Keep the original library and backups while you compare your edits. If you’re still using RC 10, see the [earlier workflow](desktop-rc10.md#your-first-shoot).

## Choose how to start

**Already have a photo folder?** Choose **Open Folder** or drop the folder onto Kehpt. Kehpt lists JPEG, TIFF and supported camera RAW files in the folder and its subfolders. You can start rating immediately. The first change writes a small `filename.ext.kehpt.json` next to that original. You need write access to save. Opening a folder this way edits in place and does not make a second copy of the photos.

**Moving from Lightroom Classic?**

1. Close Lightroom. Choose **From Lightroom** or drop the original `.lrcat` file onto the app. Choose a new folder outside the source folders. Only use catalogs you trust. They decide which local files Kehpt reads. The default is a verified copy. The development build also lets you [keep originals on existing drives](#keep-originals-on-existing-drives).
2. Keep installed presets selected to take them with you. Choose **Add preset folder…** once for each extra folder. Untick any folder you want to skip. **Check migration** reads a private catalog snapshot and checks the contents of each available original. The preview lists file counts, size, missing originals, unsupported files and edits to check. Choose [Review presets](#review-preset-compatibility) to look for missing controls before copying. On a large external drive this can take time. Choose **Stop** during the check to leave the destination unchanged. Allow extra disk space for metadata, future changes and previews.
3. Choose [Review missing originals…](#review-missing-originals) to find an offline folder. Use **Locate** next to its root and check again. Kehpt skips files that are still offline.
4. **Copy and verify** copies the available originals into folders named by their Lightroom root ID. Each copy is checked against the source. Kehpt leaves Lightroom's catalog, photos, presets and companion files alone. If you need to stop, [resume the copy](#resume-a-lightroom-copy) later.
5. In Library, open **Check imported edits**. Compare a few representative pictures with your Lightroom exports before committing to a switch. Check virtual copies in **Develop → Versions**.

Use **Open Folder** on the new project from now on. A verified copy can reopen after a move with the old drive disconnected. Back up the whole folder including hidden files. Keep private projects separate from client deliveries. The hidden `.kehpt` folder can include a complete copy of the catalog and its write-ahead log, original paths, personal metadata, migration reports, profiles, presets and recovery copies.

### Keep originals on existing drives

**Available on main after RC 12.** Use this option if your original photographs already live on a drive you plan to keep using. The project holds your adjustments, ratings, versions, recovery copies, a catalog snapshot and selected presets. **Back up the source drives separately.** A project archive cannot restore linked originals.

1. Close Lightroom. Choose **From Lightroom** and a trusted catalog. Under **Original photos**, select **Keep originals on their current drives**. Choose a new project folder outside every source folder.
2. Choose **Check migration**. Check each folder under **Photo locations**. Use **Locate…** to correct a drive location and repeat the check. The report separates the bytes staying on the original drives from the catalog, presets and index. Leave extra room for edits, recovery and previews.
3. Choose **Link originals and create project**. The project stores its own edit files under each Lightroom root number. The photos, XMP and Greycard files stay on their drives. Check linked originals in Library and compare your imported settings with Lightroom. Photos missing at migration remain in the missing report until a later refresh.
4. If you stop, reopen the project and choose **Resume migration…**. Keep the storage choice and preset selection unchanged. Check the locations again and choose **Resume linking originals**. A resume cannot switch to copying.

**When a drive is offline**, open Library and choose **My photos → Offline photos**. The sidebar counts disconnected originals. The grid keeps their versions, including virtual copies, and you can still search, filter and change ratings. Offline photos are listed separately from unreadable edit files.

Reconnect the drive at its previous location and choose **Reload project** to view the photos and export. If the drive path changed, follow the refresh steps below. A changed original blocks rendering and delivery. Choose an export folder outside the project and every linked source folder.

**If Kehpt reports a missing reference index**, keep your edit files in place. Restore the matching `.kehpt/references` directory from a backup of this project. Reopen the project and check the drive locations. Placing photos in the project's `Root-` folders cannot repair a lost index.

**After moving a project or drive**, choose **Refresh from Lightroom…**. Use **Locate…** beside each moved root, check again and choose **Approve locations and refresh**. A project moved to another folder or computer needs fresh approval before it can read the originals. Keep the closed catalog available for that check. Refresh can add photos and keeps conflicting edits as separate versions. It stops if any previously linked original is missing or has changed. Moving individual files between roots requires further work.

Linked projects currently exclude retouch returns, classic decision import, orphan relinking and individual edit-file restore. Keep backups. For those workflows, use a verified copy. Older builds cannot resolve linked originals.

For the CLI, run `kehpt project migrate CATALOG.lrcat PROJECT --reference`. Review the reported roots and missing files. Repeat with `--write --expect PLAN` using the returned plan. Include `--reference` on both the check and write for `--resume` or `--refresh`. Add `--root ID=FOLDER` on both calls when remapping a drive.

### Open a folder with Lightroom XMP files

If you already saved metadata to files in Lightroom, keep each XMP beside its original and choose **Open Folder**. For `DSC_1001.NEF`, Kehpt checks `DSC_1001.NEF.xmp` first, then `DSC_1001.xmp`. It also recognises the uppercase `.XMP` extension.

In **Library**, select the photo and open its details. Kehpt reads the title, caption, capture time, colour label, stars, pick or reject flag and keywords. It uses the original capture time when available and falls back to the XMP creation date. For translated titles and captions it prefers the default text. Search for a place, caption or keyword to find the photo.

- A keyword like `Places|Norway|Flåm` appears as **Places / Norway / Flåm**. A separate **Flåm** entry from the flat list is redundant. Distinct paths ending in **Flåm** and other flat keywords stay available.
- A rating of −1 means rejected. Positive fractional ratings round to the nearest whole star. If two ratings disagree, Kehpt leaves the rating unset and lists **Rating** under [Check imported edits](#check-imported-edits). Review the photo before filtering by stars.
- Until the first save, Kehpt checks the XMP again when opening the folder. If it changes while you edit, [review both versions](#keep-both-versions-after-a-save-conflict). Once saved, Kehpt uses its own sidecar. Later XMP changes do not overwrite your work. Existing classic Kehpt records also take precedence over the XMP.

For Lightroom collections, virtual copies and a manual refresh, use **From Lightroom** with the catalog instead.

### Check imported edits

Expand **Edits to review** in the migration preview to see the photo, version and conversion status. After copying, choose **Library → Check imported edits** and turn on **Only incomplete edits**. Select a photo to see its status in the sidebar. Hover over a shortened list or open photo details and expand the status to see every skipped field.

| Status | What to check |
| --- | --- |
| **Approximated** | All mapped settings passed validation. Compare the result with a Lightroom export because the renderers differ. |
| **Partially converted** | Check the skipped fields. Other usable changes remain editable, including verified crops. |
| **Untranslated** | Kehpt could not translate the adjustments. Check the original version in Lightroom. |

Use **Ctrl/Cmd F** in this view to find a skipped control such as `SharpenRadius`, a version name or a status. Search terms can include a filename and a setting together. [Photo filters](#filter-by-rating-flag-and-colour-label) still apply. Leaving this view returns search to photo metadata.

Kehpt imports independent adjustments from a readable catalog, XMP file or legacy preset. If a sharpening radius is invalid, for example, Kehpt skips sharpening as a group and keeps valid exposure and colour edits. It checks point curves by channel. Files with conflicting assignments or malformed structure may remain untranslated. A preset needs at least one usable setting. In Develop, hover over a **Partial** preset to see what was skipped before applying it. Standalone XMP preset inspection and batch application still reject invalid supported values.

### Resume a Lightroom copy

These steps apply to both a first copy and a refresh. If you stop during copying, Kehpt switches to **Resume Lightroom copy** once it has saved a checkpoint. The selected drives and presets stay in the form. Stopping during the initial check leaves the original form in place.

1. Reconnect your source drives and close Lightroom. Open the partially copied folder and choose **Resume migration…** in Library. If the catalog moved, [locate it](#locate-a-moved-lightroom-catalog) first. You can also choose **From Lightroom**, select the same catalog, tick **Resume an interrupted migration** and choose the existing destination.
2. Use the same preset choices. In projects created with this build, **Resume migration…** lists previously selected custom folders on this computer. Tick each folder to include it again. Use **Add preset folder…** for a new location or a folder missing from the list. Choose **Check migration**. If a photo drive moved, use **Locate** beside the old root and check again. Kehpt lists how many originals it has verified in the destination.
3. Review [What will change](#changes-after-the-move). You can see which originals still need copying, which versions need updating and where Kehpt will keep both edits. If you changed a rating or adjustment after checking, repeat **Check migration**.
4. Choose **Resume verified copy**. Kehpt rechecks the source files and reuses matching copies. It never replaces a different original at the destination.

**If a destination drive disconnects**, reconnect the original drive before resuming. Kehpt checks the identity of the project checkpoint between writes. A different folder at the same path can’t take over the running copy. Keep the Lightroom library and originals until you have verified the completed project.

If the catalog, originals, XMP or Greycard files, presets or profiles changed, Kehpt pauses the resume. Restore the original file set and check again. A photo that was offline at the first check can be brought in later with **Refresh from Lightroom**. If you intend to change the file set, or started the copy in an older build without saved checks, open the partial project and [review a fresh import plan](#changes-after-the-move) with **Refresh from Lightroom**. Check missing files carefully before proceeding.

### Locate a moved Lightroom catalog

Use this when you have moved or renamed an unchanged Lightroom Classic catalog. You can reconnect the catalog while your photo drives are offline. To move the Kehpt project itself, just open its new folder.

1. Close Lightroom. Open the Kehpt project and choose **☰ → Refresh from Lightroom…**. For a paused copy, choose **Resume migration…** instead.
2. Choose **Locate catalog…** and select the moved `.lrcat` file outside the project. If it has a companion `.lrcat-wal` file, keep the pair together. Kehpt checks both against the last migration without opening the database or searching for photos.
3. Review the previous and verified locations. **Cancel** or **Esc** keeps the old one. **Save location** verifies the match again and updates the project link. The catalog, migration report, photos and edits stay untouched.
4. When the drives are available, choose **Check migration**. Review any new preset locations before resuming or refreshing. Saving the location never starts a copy.

A matching filename alone is insufficient. If Lightroom changed the catalog after the last copy, Kehpt cannot verify a new location. Use the original location for a normal refresh, or migrate the changed catalog into a separate project. Keep your backups intact. For an older project with more than 16 MiB of migration details, saving a location compacts the list of missing originals only if the complete list survives in the saved report.

From the command line, run `kehpt project locate-catalog PROJECT MOVED.lrcat` and review the returned paths. Repeat the command with `--write --expect PLAN` using the returned `plan` value. A change to the selected path, catalog contents or project record invalidates the check.

### Review missing originals

In **Library**, choose **Review missing originals…** above **My photos** to see what was unavailable at the last completed Lightroom copy or refresh. The list travels with the project and works without the catalog or source drives. In the migration preview, the same button shows the latest check instead. Neither list watches the drives for changes.

1. Press **Ctrl/Cmd F** and search by filename or folder. Combine words or quote a phrase like `"Day 1" .CR3`. **Copy paths** puts the matching full paths on your clipboard. They can contain private folder names.
2. Choose a Lightroom root to narrow the list. Two roots can share a path and still represent different drives. Select **Locate folder…** and choose the equivalent top-level folder on this computer. Only the chosen root changes in the form. **Back** or **Esc** leaves the review without changes.
3. Reconnect the catalog and drives and choose **Check migration**. Review the result before copying or [refreshing](#changes-after-the-move). Choosing a folder alone never starts a copy.

Earlier projects can show saved paths without root details. Run a new check to locate those folders. If the saved report is missing, damaged or larger than 256 MiB, check again with the catalog connected. The command `kehpt project missing PROJECT` reads the same local list. A true `verified` flag means the report matches the checksum in the project. The status of the source files may have changed since then.

### Changes after the move

Reconnect the catalog and source drives, choose **Refresh from Lightroom…** above **My photos** or in the main menu, then **Check migration**. If the catalog moved, [locate it](#locate-a-moved-lightroom-catalog) first. Use [Review missing originals…](#review-missing-originals) if any files are still offline. Choose **Refresh project** only after reviewing the updated list.

Under **What will change**, review the groups before confirming.

| Group | What happens on refresh |
| --- | --- |
| **Keep both versions** | Kehpt preserves your local version and adds a separate Lightroom copy. Expand the group to compare ratings and see which adjustments or metadata differ. |
| **New originals** | Photos that are available to copy now, including originals from a reconnected drive. The size here covers those originals alone. Each row shows how many versions come with the photo. |
| **Updates to existing versions** | Lightroom changed a version that still matches its imported state. Kehpt can update it in place. |
| **New versions on existing photos** | Lightroom added a version, such as a virtual copy, for a photo already in the project. |

The overall size includes already verified originals, the catalog and related files. The preview covers available photos. Choose **Review missing originals…** to see the files left out. If you edit a photo after checking, choose **Check migration** again before applying. Kehpt checks the reviewed edits on disk and stops if they have changed. A refresh that stops during copying can leave completed files in place.

For a completed copy, the private report in `.kehpt/migration/<catalog signature>/report.json` includes all paths missing at that migration. Large lists stay out of the project file so the folder can reopen quickly. Kehpt can open older version 1 project files up to 256 MiB with large offline lists. Opening leaves them untouched. A successful refresh writes the smaller format.

When refreshing, tick the custom preset folders you want Kehpt to check again. Only the folders selected for this copy are remembered for next time. Presets already copied to the project stay available even if you skip their source.

You can also choose **☰ → Refresh from Lightroom** to read the same closed catalog again. There is no background sync or write-back. New items can be added. When Lightroom changes a version that you have edited, Kehpt keeps your version and creates a separate Lightroom version. Kehpt also keeps both versions if an incomplete conversion would drop an existing adjustment or point curve channel, even if you have made no local edits. Repeating the same refresh does not create another copy. A differing XMP or Greycard companion goes into the migration archive. Replacing a photo with different bytes at the same path stops the copy. Refresh does not propagate deletions. For a photo moved inside the Kehpt project, refresh follows its imported version IDs when the file contents still match. A missing original with an edit file must be reconnected first. If Lightroom and Kehpt disagree about the new location, check both copies before trying again.

### Archive and restore a project

Use **Archive Project…** to keep dated copies of an entire project on another drive. Search results, star filters and selections do not limit the backup. Save pending edits first and pause other applications that write to the folder.

1. In **Library → Project**, choose **Archive Project…** and select an existing location outside your project. For a project named `My Shoot`, Kehpt uses `My Shoot.kehpt-archive` inside that location. Choose a separate location for an unrelated project with the same name.
2. Review **All files**, **To copy**, **Changed edits** and **Earlier only**. Checking reads file contents and can take time on a large drive. An earlier-only file stays in the previous snapshot. Renaming a photo can produce both a new path and an earlier-only path without copying its bytes again.
3. Choose **Save snapshot**. Kehpt copies and verifies missing content before publishing the numbered snapshot. Unchanged files share storage across snapshots. The transfer size excludes the snapshot list and filesystem overhead. If a stored copy is missing but its contents still exist in the project, **Copy missing files** can fill the gap. Different bytes at an existing archive location stop the transfer.
4. Keep the **entire archive folder** together. The JSON files inside `snapshots` are lists of paths, sizes and checksums. Their contents depend on the files inside `objects`. Copying the list alone cannot recover a project.

**Scope and privacy.** The archive includes ordinary files throughout the project, including unrelated visible files, delivery records, project presets, masks, edit backups, XMP and Greycard files. Treat it as private. Kehpt includes `.kehpt` and `.greycard` folders but skips other dot-prefixed entries and the project write lock. Back up classic databases separately. Symbolic links and unsupported names stop the check. The archive preserves file contents and relative names. Empty folders, permissions, creation dates and extended attributes are outside its scope.

**To recover a project**, choose **Restore Archive…** on the welcome screen or in **☰**. Select a trusted JSON file inside `snapshots`. The highest numbered file is the latest snapshot. Choose an empty destination outside the archive, review the files and choose **Restore files**. Open the restored folder once verification finishes. Test this on a separate drive before relying on the backup. Checksums detect accidental changes and cannot establish who created an archive.

**If a transfer stops**, reconnect the same drives and choose **Check again**. A new check reuses verified copies. When restoring, a partially filled destination must contain only matching files from the selected snapshot. Choose another empty folder if there are different or unrelated files. Never remove the only working copy to resolve a conflict.

For scripts, preview with `kehpt project archive "My Shoot" "Backup Drive"` or `kehpt project archive "path/to/snapshots/FILE.json" "Restored Shoot" --restore`. Both destination folders must already exist. Repeat the same command with `--write --expect PLAN`, substituting the returned `plan`. Check again if the inputs changed.

### Reconnect edits after a rename

Move or rename the photo and its `filename.ext.kehpt.json` together whenever possible. If you moved only the photo, keep the old edit file in the project.

1. Open the whole project. In **Library → Project**, choose **Reconnect Edits…** next to the missing originals notice. You can also use **☰ → Reconnect Edits…** to check for photos replaced in place.
2. Wait for the check to finish. Kehpt reads the contents of the photos, which can take time on a large drive. Review the previous path, new path and number of versions for each match. **Back** leaves the files unchanged.
3. Choose **Reconnect** to apply the reviewed matches. Kehpt verifies the new copy of each edit file before archiving the old one under `.kehpt/recovery`. It leaves the photos, XMP files and Greycard files in place. If you stop partway through, reload the folder to see completed matches and check again for the rest.

![Reconnect Edits showing one verified match and one missing original](native-reconnect.png)

*The review shows a renamed [NASA Apollo 11 photograph](https://images.nasa.gov/search?q=Apollo%2011) and a second edit file whose original is missing.*

**If archiving stops halfway**, reopen the project and choose **Reconnect Edits…** again. When the review says **Already copied and verified**, you can finish archiving without replacing the new edit file. This requires a pending move recorded by Kehpt, one matching original and two byte-identical edit files at the recorded paths. If either copy changed, back up both versions and compare them before moving anything.

For a new move, Kehpt requires a single matching photo with the same extension and a single edit file. Kehpt skips duplicate copies, photos with existing edits, XMP or Greycard files, classic catalog records, changed originals and missing files. If you replaced a photo, restore the exact original from backup. Keep any new work separately. If you moved a photo outside the project, bring it back into the project folder before checking again.

On the command line, run `kehpt project reconnect "My Shoot"`. Review `matches` and `skipped`. A match with `finish_archive` set to `true` has already been copied. Run `kehpt project reconnect "My Shoot" --write --expect PLAN`, replacing `PLAN` with the returned `plan` value. If matches change, preview again.

### Restore missing or damaged edits

If the photo still opens but your adjustments have disappeared, check for a backup **before making another edit**. If you renamed the photo without its edits, [reconnect it first](#reconnect-edits-after-a-rename).

1. Open the whole project. Select the photo and choose **☰ → Restore Edits for Selected Photo…**. If the photo is missing from Library, choose **☰ → Restore Edits in Project…** instead. For an unreadable edit file you can also start from **Library → Project**.
2. Choose a backup by date, rating and preview. If several backups show the same time after a folder copy, compare the preview and adjustment details. The up and down arrows move through backups. The preview shows the first version. Restoring brings back every version in that backup, including saved adjustments, snapshots and history.
3. Choose **Restore this backup…** and check the photo, backup number and edit details. **Esc** cancels confirmation. Choose **Restore edits** to recheck the files, restore that photo and reopen it in Library.

A selected-photo check lists the whole project to catch duplicates and disconnected edits. It reads the contents of the selected original and other photos of exactly the same size when backups are available. This can still take time on drives with many same-size photos. Choose **Check whole project** to look for other missing edits.

![Restore Edits showing three saved adjustments for a single Apollo 11 photo](native-restore.png)

Kehpt preserves damaged bytes in `.kehpt/recovery/damaged-<digest>.bin`. The original photo, XMP and Greycard files stay in place. Kehpt skips readable edit files, unsupported formats, ambiguous duplicates and photos with classic project records. If a required mask is missing or damaged, restore the project's `.kehpt/masks` folder from an independent backup and check again.

**Keep an independent backup of the whole folder.** New saves stage a verified recovery copy alongside earlier edits under `.kehpt/recovery`. Each distinct edit file takes space, including copies prepared just before an interrupted save. The date shows when the backup file was written. Older projects may only have earlier saves available. These copies cannot recover a lost original or a failed drive.

For scripts, run `kehpt project restore "My Shoot" --photo "Day 1/frame.jpg"` with the exact project-relative path shown by `project open`. Omit `--photo` for a project-wide check. Review `choices` and `skipped`. The `scan` object reports the photo count, how many originals were read by content, their combined size and the number and size of backup files examined. To restore one choice, repeat the command with `--write --expect TOKEN` using its `plan` value. A stale choice requires a new scan. The result includes the relative path of any preserved damaged file.

### Keep both versions after a save conflict

If another session saves changes to the same version while you edit, Kehpt pauses autosave and shows your changes beside the saved version. Compare the previews, flags, ratings and adjustments.

- **Keep both** saves your work as a separate version called **Local copy** alongside the saved edit. Your undo history follows the copy. Both versions use the same original photo. Later Lightroom refreshes follow the imported version.
- **Use version on disk…** asks you to confirm before discarding your pending changes to this version. Press **Esc** to cancel that confirmation.

Other photos stay in the save queue. If either edit changes during review, compare again before confirming. For a missing or damaged edit file, [check for a verified backup](#restore-missing-or-damaged-edits). Replaced originals require the original photo from an independent backup.

![Comparing two edits to the same Apollo 11 photograph](native-conflict.png)

For scripts, `kehpt project save "My Shoot"` still rejects a stale revision by default. Add `--review-conflicts` to save normally or receive a `conflict` token and the `disk` version on a mismatch. After review, resubmit the same photo JSON on standard input with **either** `--keep-both TOKEN` or `--use-disk TOKEN` in place of `--review-conflicts`. Check for `resolved` or a new `conflict` before continuing.

## Work through a shoot

![Kehpt Library showing a migrated test catalog with collections, picks and ratings](native-library.jpg)

*Public Apollo 11 photographs from [NASA](https://images.nasa.gov/search?q=Apollo%2011). The example catalog, presets and ratings are synthetic.*

| Action | Keys |
| --- | --- |
| Grid, loupe, compare, survey | G, E, C, N |
| Actual pixels, return to Fit | Z, Esc |
| [Preview settings](#choose-preview-settings) | Ctrl/Cmd + comma |
| Show the [histogram](#check-colour-and-clipping) and cycle channels | H |
| Cycle the first [scope in Fit](#read-the-waveform-parade-and-vectorscope) | Shift+H |
| Float or dock scopes in Develop | F7 |
| Move the floating scopes | Alt / Option + arrow keys |
| Resize the floating scopes | Alt / Option + Shift + arrow keys |
| Reset the floating panel’s position and size | Alt / Option + Home |
| Move between photos | Left and right arrows |
| [Browse Lightroom stacks](#browse-lightroom-stacks) in Library or Cull | Shift+S |
| Open the selected photo’s stack or return to the queue | S |
| Pin or replace a reference, clear it in Library or Cull | Shift+C, Shift+U |
| Previous or next [burst in Cull](#compare-across-bursts) | `[`, `]` |
| Move one row in the grid | Up and down arrows |
| First or last result in the grid | Home or End |
| Search, then return to the photos with the search applied | Ctrl/Cmd F, then Enter |
| Clear the search while typing | Esc |
| Show or hide [photo filters](#filter-by-rating-flag-and-colour-label) | Ctrl/Cmd L |
| Reset photo filters and keep the search | Ctrl/Cmd Shift L |
| Pick, reject, clear flag | P, X, U |
| Set or clear stars | 1–5, 0 |
| Red, yellow, green, blue label | 6–9 |
| Develop, see original | D, backslash |
| Crop this version, apply, cancel | R, Enter, Esc |
| Copy settings, review pasted settings in Develop | Shift+C, Shift+V |
| Undo or redo ratings, flags and colour labels in Library or Cull | Ctrl/Cmd Z, Ctrl/Cmd Shift Z |
| Undo or redo adjustments in Develop | Ctrl/Cmd Z, Ctrl/Cmd Shift Z |
| Hide side panels, lights out, fullscreen | Tab outside Deliver, L, F |
| Move between controls with Deliver open | Tab, Shift+Tab |

Search checks filenames, folder paths, version names, titles, captions, keywords, collections and colour labels. Each word must match somewhere in the same version. For example, `green "first dance"` can find a green-labelled photo with “first dance” in its caption. Quotes keep the words together in one field. Clearing the search keeps your source and photo filters.

When a rating, flag or label removes a photo from the results, Kehpt selects the next photo in place, or the previous one at the end of the set. Auto advance won’t skip a second photo. Hold an arrow key to move quickly. Press a rating or flag key once per photo. Holding it down won’t mark the next shot.

If you reject a photo by mistake, press **Ctrl/Cmd Z** even if the next photo is already on screen or the last result has disappeared. Kehpt restores the decision on the exact version you marked and selects it if it matches your current filters and is not the pinned reference in Compare. Hover over the toolbar arrows to see which photo and version will change. In a narrow window, open the menu for **Undo decision** and **Redo decision**.

Library and Cull share up to 200 undo steps until the project reloads. A [reject review](#review-rejected-photos) counts as one step. Large reviews can shorten the history once it covers more than 20,000 changes. The latest step stays intact. A new decision clears redo. Kehpt saves corrections to the sidecar as usual. If you resolve a save conflict with **Keep both**, the history follows your local copy. Develop keeps a separate adjustment history for each version.

Use the sidebar button beside the menu to show or hide sources. The funnel beside search opens [photo filters](#filter-by-rating-flag-and-colour-label). The bottom bar switches views, rates and flags frames, and changes zoom. The filmstrip button hides thumbnails when you need more room.

**Arrange the workspace on main.** In the app menu, choose **Window** to show sources or the inspector. Drag a panel’s inner edge to resize it. Double-click that edge to return to the default width. Press **F6** to focus a divider, use **←** and **→** to move it, then press **Escape** to return to the photo. Press **F6** again to move to the other visible divider.

Kehpt remembers widths and open panels separately for Library, Cull, Develop and Deliver on this computer. In a narrow window, use the sidebar button and right-hand tools to switch between panels. Widening the window restores the panels you left open. **Window → Reset Workspace** restores the default panel layout for all four modules. These settings stay outside your photo edits.

The right-hand tools open **Presets** (overlapping circles), **Develop** (sliders), **Repair**, **Masking**, **Show original**, **Versions and snapshots**, and **Edit history**. The information button at the bottom opens photo details. Use the share icon at the top right to **Deliver**.

In **Cull**, pin a reference or advance automatically after each decision. In **Develop**, click a preset to apply its supported adjustments, then refine the sliders. Double-click a slider to reset it. **New version** gives you a separate edit without duplicating the original. Name a snapshot to keep an exact set of Kehpt adjustments. History keeps up to 40 prior saved adjustment states per version. **Deliver** exports the current version as a finished JPEG or a [working TIFF](#save-a-working-tiff).

### Sort photos

In Library or Cull, click **Project order** above the grid or open **☰ → Sort photos**. The grid, filmstrip and arrow keys follow the same order. Your selection stays on the same version when you sort. Stacks and bursts keep their own sequence. Return to the queue to resume your chosen order.

- **Capture time** puts the earliest frame first. Kehpt uses the date saved with each version, including Lightroom and XMP dates. For missing or invalid dates it reads camera metadata on demand. You can stop the scan and keep the previous order. Undated frames stay last in either direction.
- **Filename** compares names across folders, ignoring case and reading numbers in sequence. For example, frame2 comes before frame10.
- **Rating** starts with the highest rating. Changing a rating moves that version immediately. Auto-advance follows the next candidate from before your change.
- Choose **Reverse order** to switch direction or **Project order** to return to the initial sequence.

Dates with an offset are compared in UTC. Other dates use the camera clock as recorded. When cameras use different clock settings or only some record a time zone, the order may differ from the actual sequence. Kehpt never substitutes the date a file was copied.

Sorting leaves originals and sidecars unchanged. Kehpt remembers the order and camera dates until you reopen the project. Choose **Read times again** under **Capture time** after reconnecting a drive or adding a retouch.

### Align camera clocks

Use this when two cameras recorded the same event at different times. For example, if the second camera ran 3.375 seconds fast, enter **-3.375** to move its frames earlier. You can also measure the difference from two photos.

1. In Library or Cull, choose **Capture time** in the sort menu. Pick a frame from the correctly set camera and press **Shift+C** to pin it. Select the same moment from the other camera. A flash firing or a clap gives a clear reference.
2. Press **G** for the grid and open **Capture time → Align camera clocks…**. Kehpt reads camera models from available originals on the first request. You can stop the scan. If you know the offset, skip pinning and open this tool with a dated photo selected.
3. Check the two previews and choose which photos to adjust. **Folder** includes the files directly in that folder and excludes subfolders. **Camera model** includes every body reporting the same model across the project. Use separate folders for two identical cameras. **One original** includes the versions of just that file.
4. Click **Match reference** or enter signed seconds, up to 48 hours in either direction. A positive offset moves photos later. The preview shows the new time. If the group includes the pinned reference, choose a narrower group or cancel and use **Shift+U** to unpin it.
5. Check the number of versions affected, including any hidden by filters. **Apply offset** replaces the previous correction for each dated version in that group. Undated files stay at the end. **Cancel** or **Esc** leaves the current order intact.

To remove a correction, use **Zero** and **Apply offset** for its group. **Capture time → Reset all offsets** clears the open session. [Save the alignment](#save-and-restore-clock-alignment) to use it again after reopening. The photo inspector shows both the recorded date and the aligned time. Only the viewing order changes. Camera files, Lightroom catalogs, sidecars, export metadata, and existing burst groups keep their original data.

### Correct clock drift

If the same camera runs 3 seconds fast at the start and 4 seconds fast at the end, a photo halfway through needs a correction of −3.5 seconds. **Clock drift** calculates that changing offset using two pairs of photos you identify.

1. Choose two distinct events seen by both cameras, ideally near opposite ends of the shoot. Use a moment you can identify precisely, such as a flash. Keep the same camera as the reference throughout.
2. In **Capture time** order, select the reference photo, press **Shift+C**, and select the matching photo from the other camera. Press **G** and choose **Capture time → Align camera clocks… → Clock drift**.
3. Choose **Folder** or **Camera model**, check which photos will be affected, then click **Remember first pair**. The photo order stays unchanged.
4. Select the second reference photo and press **Shift+C** to replace the pin. Select its match, then click **Review pair…** in the bar above the photos. The two moments can be entered in either order.
5. Review the earlier and later offsets. Choose **Apply drift correction** to replace any existing correction on the dated versions in the group. **Esc** returns to the grid with the first pair available. **Discard first pair** ends the measurement. **Reset all offsets** restores the recorded times.

Kehpt shifts frames gradually between the matched moments. Earlier and later frames use the closest measured offset. Undated versions remain last. Like a fixed offset, this affects viewing order and lasts until you close the project unless you save it.

Use different originals at least one minute apart. A virtual copy of the first photo cannot supply the second measurement. To catch likely mismatches, Kehpt rejects an offset change larger than 1% of the elapsed camera time. If both offsets are identical, use **Fixed offset**. For a sudden clock reset, separate the sessions before aligning. Two matches alone cannot establish whether the drift was steady.

### Save and restore clock alignment

Save once to reuse fixed offsets and drift corrections after a move or archive restore. Opening a project always starts with the recorded times.

1. After applying corrections, choose **Capture time → Save alignment… → Save to project**. This saves all corrected versions, including ones hidden by filters. Kehpt reads each affected original once to check its contents. Large RAW shoots can take a while. You can stop the check.
2. After reopening, choose **Capture time** in the sort menu. Open the menu again and choose **Saved alignment… → Check saved alignment**.
3. Review the verified and skipped counts. **Restore verified** replaces session offsets only on matching versions. **Cancel** leaves the order alone.

Kehpt checks the relative path, version ID, recorded capture time and file contents. Restoring skips missing, renamed or changed originals and versions created since the save. A virtual copy made during editing can still inherit its source’s current session offset. To move a project, keep its folder structure and include the hidden `.kehpt` folder. Project archives include `.kehpt/clock-alignment.json`. This file holds the offsets for individual versions, so new frames need a fresh measurement.

**Save to project** replaces the whole saved set after confirmation, including corrections for versions currently unavailable. **Remove saved…** deletes that set after confirmation and keeps your current session intact. If another session changed the saved set, choose **Read times again** and review it before saving.

### Filter by rating, flag and colour label

Click the funnel beside search or press **Ctrl/Cmd L**. To find the photos you still need to rate, choose **Unrated** and **Unflagged**. Select a folder or collection to narrow the results further.

- **Rating** — Choose **At least**, **Exactly** or **At most**, then click a star. **At most** includes unrated versions. Click the selected star again to clear the rating limit.
- **Flag** — Choose any combination of **Picked**, **Unflagged** and **Rejected**. Choose **Picked** and **Unflagged** together to hide rejects.
- **Label** — Choose one or more colour swatches. **None** matches photos without a label. **Other** matches custom names, including localised labels. Use text search to narrow those names further. In Library or Cull, choose **☰ → Set colour label** to apply a colour to the selected version or remove its label.

Within a group, any selected option qualifies. One version must match every active group, your search and the current source. A green original and a five-star purple copy will both disappear if you ask for five stars and green. Changing filters never changes your edits.

Hide the bar to make room for photos. The dot on the funnel shows that filters are still active. Hover over it to review your choices. **Reset** or **Ctrl/Cmd Shift L** clears the filters and keeps the current source and search. Opening a stack or burst temporarily clears the filters. **Back to queue** brings them back.

### Browse Lightroom stacks

After copying a Lightroom Classic catalog, look for **Stacks** under **My photos** in Library or Cull. The number beside it counts stacks with at least one available version. Stacks come from the catalog and stay available in the project folder after you disconnect the original drive. You can use them before running **Suggest picks**.

1. Select **Stacks** or press **Shift+S**. Each row shows a cover and the number of available versions. Press **Ctrl/Cmd F** to search by stack number or a member’s filename, version name, keyword or other photo metadata.
2. Click a row, or use the up and down arrows and **Enter**. If your search found a different member from the cover, Kehpt selects the match. **Escape** closes the browser without changing your selection.
3. To go straight from a photograph to its stack, press **S** or choose **Open stack**. The grid opens with the search and photo filters cleared. The badge on each tile shows its place among available versions. Choose the cover in the sidebar to return to the first member.
4. Use **E** for Loupe, **N** for Survey or **C** for Compare. Rate versions independently. **S** or **Back to queue** restores the selection, view and filters you had before entering a stack or burst. Choosing another source discards that return point.

Kehpt uses the lowest available numeric position as the cover. Ties follow project order, with missing positions last. An offline original can leave a stack with only one member. A [manual refresh](#changes-after-the-move) shows changes to stack membership and position, including when a conflicting edit would create a separate version. Browsing a stack leaves the Lightroom catalog and saved positions untouched.

### Review rejected photos

A reject flag applies to one version. It leaves the original in its folder. To clear a single flag in **Library** or **Cull**, select the version and press **U**.

1. Open **Rejected** under **My photos**. Narrow the results by search, rating or colour label if needed. Once any pending edits finish saving, choose **Review rejects…**.
2. Choose **Preview** to inspect a version without selecting it. Check the path and version name when different photos share a filename. The large preview shows that version’s edits.
3. Check the versions to return to unflagged. **Select rated** selects editable versions with at least one star. **Select all** stays within the filtered results. Pinned references and classic database edits are protected. **Esc** or **Cancel** exits without changes.
4. Choose **Clear … reject flags**. Those versions leave **Rejected** and keep their stars, colour labels and adjustments. They can now appear in unflagged delivery selections. Review the batch before export.

**Ctrl/Cmd Z** restores the flags in one step, even when the results are empty. **Ctrl/Cmd Shift Z** clears them again. Undo is available during the current session. Kehpt saves each version separately, so wait for pending saves to finish before disconnecting a drive. If another app changed an edit, [resolve the conflict](#keep-both-versions-after-a-save-conflict) before the remaining saves continue.

## Find a Lightroom preset

Open **Develop → Presets**. A migrated project uses the presets copied with it. A plain folder also shows installed Adobe user presets on this computer. Choose **Import presets…** to add XMP or legacy `.lrtemplate` files to the current project.

Search by title, group or filename. For example, `weddings "first dance"` finds **First Dance** in the **Weddings** group. For two presets with the same title in a group, look for the number and filename. Narrowing the search keeps those numbers in place. Hover over a preset to check its filename and any skipped settings.

Kehpt reads Adobe’s default-language XMP name and group when available. For legacy presets it uses the saved title, then the internal name, then the filename without its extension. It reads the data without executing scripts. Comments, names and nested mask settings cannot change the global sliders.

For a **Partial** preset, try it on one version before [syncing](#sync-develop-settings). If one colour curve has an incomplete pair of points, Kehpt skips that channel and keeps the other usable adjustments. Existing photos keep their saved edits. Reapply the preset to a new version to compare the result.

### Review preset compatibility

Choose **Review presets…** after **Check migration**, or in **Develop → Presets** after opening a project. The migration report describes the selected source folders. Develop shows the current library, which can include earlier copies retained during a refresh. A plain photo folder also includes installed presets.

1. Choose **Only issues** to focus on partial and unavailable presets. Search by name, filename, group or setting. For example, `CameraProfile` finds presets that reference a camera profile. Quotes keep a phrase together.
2. Select a result to see the Lightroom fields Kehpt skipped and the corresponding list of usable Kehpt controls. **Back** or Escape returns to the migration or the photo without applying a preset.
3. For a partial conversion, try the preset on a separate version and compare it with a Lightroom export. Even a **Usable** preset can render differently in Kehpt.

| Result | What happens |
| --- | --- |
| Usable | Kehpt can apply the mapped controls. No skipped field was reported. |
| Partial | Develop offers the usable controls and leaves out the listed Lightroom fields. |
| Unsupported | The file contains no usable global adjustments. This includes presets with only local masks. |
| Invalid, unreadable or too large | Check the original in Lightroom and export a fresh UTF-8 Develop preset if possible. Kehpt reads presets up to 512 KiB. |
| Duplicate | The contents match another usable preset. Develop offers one copy. |
| Profile | Migration preserves DCP, ICC, ICM and CUBE files separately. This check does not validate their colour rendering. |

**Copy full report** copies all entries as JSON, including those hidden by the filter. The report includes names, groups, filenames and control names. Check these for private information before sharing. It omits source paths, slider values, photo metadata and profile data. The complete migration plan contains additional private details and should stay with the project.

To inspect the current library without loading photos, run `kehpt project preset-report "My Shoot"`. The same `kehpt.preset-review/1` report appears under `presetReview` in the project open, migration and preset import results. `counts` omits zero totals. `failedFolders` counts folders that could not be scanned. A report with failed folders is incomplete.

#### Version 1 examples

In a test project's `.kehpt/presets/Practice` folder, place [Daylight.xmp](examples/presets-v1/Daylight.xmp) and [Evening.lrtemplate](examples/presets-v1/Evening.lrtemplate). In a project without other presets the result matches [review.json](examples/presets-v1/review.json). Daylight keeps exposure +0.25 and texture +16 but skips the studio camera profile. Evening maps exposure −0.5 and vibrance +12. These examples use synthetic settings.

## Crop a photo

Press **R** on an editable version or open **Develop → Crop** beside Profile. The editor shows your adjustments and shades the area outside the frame.

1. Turn a sideways photo with **90° left** or **90° right**. Choose **Flip horizontal** to swap left and right or **Flip vertical** to swap top and bottom. The frame follows the subject. Flipping reverses the angle shown in **Straighten** to keep the same edge level.
2. Select **Draw line** and drag along a horizon or a vertical edge in either direction. Kehpt levels the edge and trims empty corners while preserving the photo’s proportions. Fine-tune the angle with **Straighten** or type a value between −45° and +45°. Positive values turn clockwise. **Zero angle** keeps the quarter turns.
3. Choose **Free** to resize each side independently, **Original** for the photo’s proportions or a fixed ratio. **Swap sides** switches between portrait and landscape.
4. Drag a handle to resize. Drag inside the frame or use the arrow keys to move it. Hold Shift for larger steps. The **−** and **+** buttons resize around the centre. The percentages estimate the width and height retained after straightening and cropping.
5. Choose **Apply crop** to save the framing as one edit. **Cancel** discards the draft. Escape exits **Draw line** first if active, then cancels the crop. To clear all framing, open **Edit crop**, choose **Reset**, then **Apply crop**.

Cropping leaves the original file intact. Kehpt applies masks, repairs and global effects to the full photo first, so a clone can use an area outside the crop. Framing follows the version through history, snapshots, previews, exports and proof review. Shared presets, Copy and Sync preserve each destination’s crop, rotation and flips. Check tight crops at **1:1** because Fit uses a reduced preview.

### Correct lens distortion

Press **R**, turn on **Fine grid** and look for a straight edge near the side of the photo. A door frame or a tiled wall works well. Adjust **Lens distortion** before choosing a tight crop.

- If the edge bows outwards, move right towards **Barrel**.
- If it bows inwards, move left towards **Pincushion**.
- If the lines are straight but converge, the issue is perspective. This control only corrects a symmetrical curve around the centre of the image.

Check all four sides because correction can trim edge detail. Choose **Apply crop**, then check the corners at **1:1**. Undo reverses the framing and correction together. To remove only the correction, reopen Crop and choose **Zero distortion** followed by **Apply crop**. The grid stays out of the finished image.

For photos taken with the same lens and focal length, select just **Lens distortion** in [Sync](#sync-develop-settings). Check the preview for each destination, especially if it already has a tight crop. Kehpt does not apply a Lightroom lens profile.

In **RC 12**, the native workspace reads Lightroom’s manual distortion slider (`LensManualDistortionAmount`) from Classic catalogs, photo XMP, XMP presets and legacy `.lrtemplate` presets. Develop lists the amount under the preset name. **Reset lens distortion** means the preset includes an explicit zero. Presets without this slider keep your correction. Your crop, rotation and flips stay in place, but the image inside the crop can change.

The amount is an approximation. Compare straight lines near the edges with a Lightroom export before syncing a shoot. A disabled or unreadable lens corrections switch, a fractional amount or a value outside ±100 leaves the control unapplied and listed for review. Automatic profile settings stay separate. To update an existing migration, [review a refresh](#changes-after-the-move) or reapply the preset.

Kehpt stores the whole number from −100 to +100 in `settings.distortion` on the version. Zero and an absent setting give identical pixels and proof comparisons. The same correction applies to previews, JPEGs and working TIFFs.

### Check imported framing

Kehpt reads crop rectangles from Lightroom Classic and Camera Raw XMP beside a photo. On JPEG, TIFF and supported RAW files, it reconciles all eight camera orientations with Lightroom or XMP, including mirrored orientations, before applying straightening. A virtual copy can have a different orientation from its master. When the XMP has no orientation, Kehpt follows the original file. A shared preset leaves crop edges, rotation and flips alone. Check the [manual distortion amount](#correct-lens-distortion) before applying it.

Compare a portrait, a landscape and a straightened photo with Lightroom exports. In **Library → Check imported edits**, look for skipped orientation or crop fields. Use **R** to set the frame yourself when the conversion would trim more of the photo than you chose.

- All four edges must be present and the crop must retain at least 1% of each dimension. A tilted crop must fit inside Kehpt’s automatic border trim. Angles are rounded to 0.01° and limited to ±45°.
- Separate flip adjustment fields, perspective corrections and conflicting orientation tags can prevent conversion. Kehpt keeps other supported adjustments where possible.
- For RAW files, the bundled decoder reads the original camera orientation and active image dimensions. When a DNG specifies a smaller default image area, Kehpt measures explicit crop coordinates within it. Other RAW files use the full active image, which may differ from Lightroom’s camera-specific crop.
- **RAW framing unavailable** means Kehpt could not verify the frame. Check that the original is online and that you have the [current Kehpt build of LibRaw](../NATIVE.md). Stock LibRaw lacks this information through its public C interface. Some rotated Fuji sensors and non-square pixels also require manual framing. Kehpt skips the frame in these cases, even for upright crops. A catalog refresh keeps the previously converted frame and puts incoming changes in a separate version.

The conversion follows the [LightCraft description of Lightroom crop coordinates](https://github.com/storytold/lightcraft/blob/main/crates/engine/src/crs.rs). The tests cover all 64 combinations of camera and XMP orientation plus eight cases without an override, synthetic catalog copies, a tilted TIFF chart and [RAW samples with generated XMP](release-checklist.md#raw-framing). Real Lightroom exports still need comparison.

## Inspect focus at 1:1

![Kehpt at actual pixel size with the navigator showing the crop on NASA photograph AS11-40-5903](native-detail.jpg)

Double-click the area you want to check in **Loupe**, or press **Z** to start at the centre. In **1:1**, one photo pixel occupies one physical screen pixel. Drag the photo to pan. The white rectangle in the navigator shows the visible area. Click or drag in the navigator to move while using a brush, mask or repair tool. Use **Fit** or press **Z** again to return. **2×** enlarges the fitted preview for a quick look.

Press **C** for **Compare**. In **1:1**, drag either photo to inspect the same relative position on both frames. Each frame keeps its own resolution, so a face may look larger on a higher-resolution camera. Use the arrow keys to keep checking that area through a burst. In Cull, choose **Pin as reference** to keep that frame on the left. Kehpt selects the next available frame on the right and skips the reference as you step through the others.

Press **K** or choose **Focus peaking** from the zoom menu in **Loupe** or **Compare**. Kehpt switches to **1:1** and marks strong edges in green on each photo. Pan across the subject and press **K** again to check the same area without the marks. Peaking pauses while you view the original or draw on the photo. Choosing **Clipping** switches off peaking and vice versa.

Adjust **Sensitivity** beneath the navigator or in the zoom menu. Choose **Low** for busy textures and grain, **Mid** for everyday use or **High** for subtle detail in soft light. Both frames use the same setting throughout the session.

Use the green edges as a guide. Noise, grain and sharpening can all trigger them. A face in soft light can be sharp even if very few edges light up. The marks never change ratings, RGB readings, proofs or exports.

The first view renders the entire photo with the same processing as full-size delivery, before JPEG compression. **Updating detail** marks a previous crop while new settings render. Wait for the indicator to clear before judging sharpness. Inspecting pixels saves no edit. The desktop uses temporary storage of about 3 MB per megapixel for each open detail view, in addition to working memory. Leaving **1:1** releases those temporary renders unless [RGB pins](#compare-rgb-readings) are measuring the active photo.

## Turn adjustments on or off

In **Develop**, clear the **Use** checkbox in a section to compare the photo without that adjustment. The sliders keep their values. Check the box again to restore the effect. For example, under **Effects** you can turn off film grain and keep the vignette. Under **Light → Curve**, switch between the point and region controls to try each separately.

Kehpt reads these switches from Lightroom Classic catalogs, XMP files and legacy presets.

| Lightroom switch | Kehpt controls |
| --- | --- |
| Tone curve | Point curves and curve regions |
| Detail | Noise reduction and sharpening |
| Effects | Vignette and film grain |
| Colour adjustments | Colour mixer |
| Grayscale mix | B&W mix |
| Split toning | Colour grading |
| Calibration | Shadow tint and the three primaries |

Each group has its own switch after import. **Presence** also has a switch in Kehpt. Turning off the B&W mix leaves the photo in black and white. Turning off the colour mixer keeps global saturation and vibrance.

[Sync](#sync-develop-settings) copies the switch with the selected group. A preset that omits a switch leaves its current state alone. Disabled settings stay in the saved version. They have no effect on previews or exports, and changing only their values leaves [proof comparisons](#compare-changed-favourites) unchanged.

## Sync Develop settings

To carry one edit through a burst, open the finished version in **Develop** and choose **Sync…** beside **Edit**. Check individual versions or choose **Picks** or **All visible**. These choices use the entire filtered list, including results beyond the screen. Kehpt excludes the source version, rejected photos and read-only classic edits.

To start with one destination, choose **Copy** (Shift+C), move to another version and choose **Paste…** (Shift+V). Paste opens the same review with that version checked if eligible. The copy captures the settings at that moment and clears when you open a project.

Click a destination name to compare its current edit with the proposed result. Its checkbox controls whether it will be saved. **Edited only** selects the groups changed on the source. Each checked group replaces **all** its controls. For example, copying Tone with only Shadows adjusted also resets Contrast to the source default. Groups marked **reset** restore defaults. Linear colour includes white balance and highlight roll-off. [Film negative](#convert-a-film-negative) transfers the base, range, gamma and on/off setting separately. [Lens distortion](#correct-lens-distortion) transfers separately and preserves each photo’s crop. Masks, spot repairs, skin softening, ratings, flags and keywords stay with each destination.

Check the count on **Apply** before saving. **Back** or Escape cancels the review. During saving, **Stop after this version** or Escape leaves completed saves in place. A conflict or write error stops the queue for review. Use **Edit history** on an individual version to recover its previous adjustments.

## Choose preview settings

Open **☰ → Preview settings…** or press **Ctrl+,** on Windows and Linux or **Cmd+,** on Mac. Use Tab and Shift+Tab to move between controls and Space to select. Choose **Save settings** or press **Ctrl/Cmd + Enter** to remember your choices on this computer. Escape cancels.

- **Use a smaller preview while dragging Exposure** is off by default. Enable it if Exposure feels slow in Develop. In Fit, Kehpt can show an 800 px preview while you drag. Fine edges may look softer until you release the slider. Wait for the normal Fit preview before judging detail. Compare, 1:1, clipping warnings, mask overlays and exports keep their usual rendering paths.
- Choose **64 MiB** on a memory-constrained computer, **128 MiB** for the default or **256 MiB** when you often return to the same photos. Each view has its own cache. The meter shows the main workspace’s retained preview pixels, histograms, scope data and clipping masks. Full-resolution tiles, temporary renders, driver allocations and disk files are separate.
- While a preview loads, Kehpt shows the largest cached view of the same version with matching adjustments. Original and edited previews stay separate. In Develop, you may see the previous adjustment with a spinner until the new render arrives. Wait for the spinner to clear before sampling a colour or placing a mask.
- When a cache fills, Kehpt drops older previews. Dense grids can use smaller thumbnails to keep visible photos together. This has no effect on full-resolution detail or exports.
- To release the main workspace’s cached previews, check **Clear workspace previews when saving**. Visible photos reload as needed. Your originals, edits, disk thumbnails and resumable deliveries stay in place.
- Choose a starting scope for Fit. When **Histogram** is selected, choose its starting channel too. **Defaults** selects the RGB histogram, 128 MiB and normal Fit quality during drags. These choices live in your user folder and stay out of project sidecars.

On main after RC 12, the desktop keeps one reduced image available for repeated adjustments in Fit. The image can use up to 30 MiB in addition to the workspace meter. The optional 800 px working image adds up to 8 MiB. The desktop can also keep one spare RGB transfer buffer of under 8 MiB per preview session. Clearing workspace previews releases these allocations. If the preview process exits, Kehpt retries the edit with the standard command and starts a new process on the next request. The original must stay connected. Full-resolution detail, mask overlays and exports keep their existing render paths.

Kehpt checks newly saved project thumbnails on disk before displaying them. If a thumbnail is damaged, reopening the photo rebuilds it from the available original. If the cache is full or read-only, Kehpt renders in memory and may take longer the next time you open the photo. Keep the original connected. A preview cannot replace a missing file or restore an edit.

## Check colour and clipping

In Library, Cull or Develop, press **H** to return to the histogram. Press **H** again to cycle through **RGB**, **Red**, **Green**, **Blue** and **Luma**. The inspector shows the percentage of preview pixels at 0 and 255. Hover for a more precise reading. RGB counts each pixel once per end even if several channels clip. A saturated pixel can count at both ends. Single channels count only that colour. Luma uses Rec. 709 weights on the displayed RGB values. To remember a channel across restarts, save it in [Preview settings](#choose-preview-settings).

Press **D** to open Develop and **J** to toggle **Clipping**. Warnings check all three RGB channels regardless of the selected scope.

| Warning | Meaning |
| --- | --- |
| Blue | At least one channel is at 0 |
| Red | At least one channel is at 255 |
| Pink | One channel is at 0 and another at 255 |

Use Fit to spot problem areas. Press **Z** to check at **1:1**, then drag to inspect highlights, coloured lights or shadow detail. Fit can miss individual clipped pixels when it averages neighbouring samples. At 1:1 the warnings use the rendered RGB values before JPEG compression. They describe the current edit and cannot tell you whether the camera sensor clipped.

Warnings pause while viewing the original, comparing frames or using on-photo tools. They never appear in saved edits, JPEGs or proofs.

### Read the waveform, parade and vectorscope

In Fit, open the menu above the graph in the right inspector or press **Shift+H**. For example, to check a portrait against a bright window, start with the waveform to see where the highlights are, then switch to the parade to check the colour of a white shirt.

| Scope | How to read it |
| --- | --- |
| Histogram | Shows how often each level occurs across the photo. Press **H** to change channels. |
| Luma waveform | Read left to right across the photo. Bright areas rise toward 255 and shadows fall toward 0. A bright stripe along the top can reveal where highlights have lost detail. |
| RGB parade | Each lane repeats the same left-to-right view for one channel. Compare the same position in each lane. A neutral patch has matching levels. |
| Vectorscope | Greys gather at the centre. The angle shows hue and the distance shows colour strength. R, Y, G, C, B and M mark full red, yellow, green, cyan, blue and magenta. |

Brighter traces indicate more pixels on a logarithmic scale. The three parade lanes share one scale. The scopes measure the active photo’s displayed RGB preview before overlays, including any crop and colour edits. Grid keeps the histogram. At 1:1 the navigator takes the graph’s place. Save the starting scope in [Preview settings](#choose-preview-settings).

### Float scopes over the photo

In **Develop → Fit**, choose **1**, **2** or **4** above the graph. Each plot has its own menu. For instance, put **Luma waveform** beside **RGB parade** to see how bright a white shirt is and check it for a colour cast. **Shift+H** cycles the first plot. Histograms share the channel selected with **H**.

Choose **Float** or press **F7**. Drag the title to move the panel, release near a corner to snap it into place, or drag any edge to resize. On a narrow canvas the plots stack vertically. Scroll inside the panel to reach the lower plots.

- Choose **…** to dim the traces or change the background opacity independently. **Reset position and size** restores the default panel for the chosen layout.
- Choose **Dock** or press **F7** to return to the inspector. Choose **… → Hide scopes** to put the panel away, then **Show scopes** to bring it back.
- The layout stays with the open workspace. It leaves the photo, undo history, proofs and exports unchanged.

### Measure a mask

Open **Develop → Masking** in Fit, select a mask and turn on **Measure selected mask** above the graph. The scope panel shows the percentage of the cropped preview covered by the mask and the mean red, green and blue values of those pixels. The histogram and other scopes now describe that area. Press **O** to check the boundary without changing the readings.

Kehpt measures pixels with at least 50% coverage, even at zero adjustment opacity. The readings include the effects of all edits. Inverting the mask changes the area measured. A mask outside the crop can leave no pixels to measure. Switch off the checkbox to see the whole photo again. Measurements run locally and stay out of edits and exports. Use [RGB pins](#compare-rgb-readings) for exact full-resolution samples.

### Compare RGB readings

In **Develop → Loupe**, press **I** or choose **RGB pins** beneath the scope. Click up to four points on the photo. For example, pin a white shirt, a face and a dark jacket before adjusting exposure. **Pin centre** places a point at the centre of the visible photo, including after you pan at **1:1**.

Each row shows the first completed reading on the left and the current reading on the right. The numbers are red, green and blue from 0 to 255. Hover over a swatch for its hex value. **Set reference** replaces the left column with the current values. **×** removes a single point and **Clear** removes all of them.

The readings come from the full-resolution edited image before JPEG compression and clipping warnings. Fit can show a slightly different colour because it averages nearby pixels. A full render can take a moment after a change. Let the first readings appear before moving the sliders. Press **Z** to inspect a fine edge at **1:1**.

Pins track the original through framing changes. **Cropped** means the point falls outside the current frame. Restore the framing to see it again. Measurements pause while you use a mask or repair tool, view the original or compare photos. Press **I** or **Esc** to hide pins. Switching photos or versions clears them. They never enter sidecars, proofs or exports.

## Set Whites and Blacks

Open **Develop → Light** and press **J** to see where channels clip. Set exposure first, then adjust the ends of the tonal range.

- Raise **Whites** for brighter whites or lower it to soften bright areas. Watch for red warnings in clouds and light fabrics.
- Lower **Blacks** for deeper blacks or raise it to lift the darkest areas. Watch for blue warnings in dark clothing.
- Double-click a slider label to reset it.

Kehpt applies Whites and Blacks to the upper and lower halves of each RGB channel. Both taper to zero at the midpoint. They cannot recover detail lost to clipping in the original. Compare coloured lights and skin tones against a reference export.

Lightroom Classic, XMP and legacy presets can supply `Whites2012` and `Blacks2012`. Kehpt keeps the slider values and uses its own tone curve. To transfer them to other versions, select **Tone** in [Sync](#sync-develop-settings). That group also includes Contrast, Highlights and Shadows.

## Adjust tone curve regions

In **Develop → Light → Curve**, choose **Regions**. The graph shows how the four region sliders affect the tones in the photo. The diagonal means no change. The other tabs let you edit point curves.

1. Adjust **Shadows**, **Darks**, **Lights** or **Highlights**. For example, to brighten dark clothing while keeping the deepest shadows dark, raise **Darks** and leave the curve’s **Shadows** at zero.
2. Drag the three handles below the graph or enter percentages beside **Splits**. From left to right they separate Shadows from Darks, Darks from Lights, and Lights from Highlights. They start at 25%, 50% and 75%. A boundary cannot cross its neighbours.
3. Choose **Reset regions** to clear the four sliders and restore those boundaries. This keeps the basic Light settings and the RGB and channel point curves. To copy the four sliders and splits together, select **Regions** in [Sync](#sync-develop-settings). Use **Tone** for basic settings and **Curves** for point curves.

Lightroom stores basic Shadows and Highlights separately from the same names in its parametric curve. Kehpt now imports both from Classic catalogs, XMP and older presets. If any supplied split is missing, fractional, out of order or outside 1–99%, Kehpt lists the supplied boundaries as skipped and keeps the existing boundaries. Valid slider adjustments still apply. The graph isolates the curve regions. Check the photo to see all adjustments combined.

Existing Kehpt versions keep their saved rendering. To bring in newly supported Lightroom settings, [refresh the catalog](#changes-after-the-move) or reapply the preset. Compare with a Lightroom export before delivery because the two renderers use different tone curves.

## Adjust Texture and Clarity

Open **Develop → Presence**. Texture, Clarity and [Dehaze](#reduce-haze-or-add-mist) work on colour and black-and-white versions. Start at zero and try one at a time.

- Raise **Texture** to bring out fabric, feathers or hair. Lower it to soften fine detail across the frame.
- Raise **Clarity** to separate broader shapes such as folds in clothing or clouds. Lower it for softer transitions.
- Press **Z** for [1:1](#inspect-focus-at-11) and check skin, noise and edges against a bright sky. Double-click a slider label to reset it. Choose **Presence** in [Sync](#sync-develop-settings) to transfer all three Presence values.

Kehpt reads global `Texture`, `Clarity2012` and legacy `Clarity` values from Lightroom Classic, XMP and older presets. If both clarity fields are present, Kehpt uses the newer value unless it is zero and the older one is nonzero. The skipped field appears in the import report.

Kehpt uses its own local contrast filter on rendered RGB pixels. The effect depends on image resolution, so Fit can differ from a full-size export. Check the result against a Lightroom reference before applying a preset across a shoot.

## Reduce haze or add mist

Open **Develop → Presence** and try **Dehaze** at +15. Look at the distance between ridges or buildings, then check shadow detail and sky colour at [1:1](#inspect-focus-at-11). Lower the value if shadows look too dark or colours get too strong. Negative values add a light mist. Double-click the label to return to zero.

The slider accepts whole numbers from −100 to +100. Kehpt estimates a neutral haze level from the whole frame before applying Texture and Clarity. Uneven fog, coloured light and scenes without deep shadows can need a lighter touch. Review a full-size export before syncing a shoot.

Kehpt reads global `Dehaze` values from Lightroom Classic catalogs, XMP and legacy presets. Local Lightroom mask values stay out of the global slider. Existing versions keep their edits until you [refresh the catalog](#changes-after-the-move) or reapply the preset. Compare with your Lightroom export because the two renderers estimate haze differently.

## Reduce noise

Open **Develop → Noise reduction** and choose **Inspect at 1:1**. Look at a smooth shadow, then pan to fine texture such as hair or fabric. Wait for **Updating detail** to clear. The Fit preview uses fewer pixels and can hide grain.

| What you see | What to adjust |
| --- | --- |
| Grain in an even tone | Raise **Luminance** gradually. Try 25 first. |
| Soft hair or fabric | Raise **Fine detail**. Lower it if you still see too much grain. |
| Shapes look flat | Raise **Contrast** to protect local transitions. |
| Coloured speckles in shadows | Raise **Colour** until the speckles fade. |
| Thin coloured lines lose definition | Raise **Colour detail**. |
| Wider patches of colour noise | Raise **Smoothness** to sample a wider area. |

All six sliders accept whole numbers from 0 to 100. Set **Luminance** or **Colour** to zero to turn off that correction while keeping its other settings. Black-and-white versions remember colour settings for when you switch back. Double-click a label to reset one value. Choose **Noise reduction** in [Sync](#sync-develop-settings) to copy all six settings independently of sharpening.

Kehpt reads global `LuminanceSmoothing`, `LuminanceNoiseReductionDetail`, `LuminanceNoiseReductionContrast`, `ColorNoiseReduction`, `ColorNoiseReductionDetail` and `ColorNoiseReductionSmoothness` from Classic catalogs, XMP and legacy presets. During migration an invalid value skips its group of three while preserving the other group. [Refresh the catalog](#changes-after-the-move) or reapply a preset to pick up newly supported adjustments.

Both amounts default to zero. Kehpt filters rendered RGB pixels before Presence and Sharpening. This runs locally without a model download. Lightroom uses a different algorithm, so compare at 1:1 before syncing a shoot. Lightroom AI Denoise results require a rendered source such as the enhanced DNG.

For local AI noise reduction or 2× enlargement today, see [Studio’s RGB workflow](studio.md#colour-and-detail). The [Develop Enhance plan](../ROADMAP.md#denoise-raw-details-and-super-resolution) covers future sensor-level denoising and Raw Details. Keep any existing enhanced DNG alongside the original when migrating.

## Sharpen edges

Open **Develop → Sharpening** and choose **Inspect at 1:1**. Drag to an edge you want crisp, such as an eyelash. Check a second area with little texture, such as sky. Wait for **Updating detail** to clear after each change.

| Control | What to look for |
| --- | --- |
| Amount (0–150) | Start around 40. Reduce it if bright or dark outlines appear. Zero turns sharpening off and remembers the other sliders. |
| Radius (0.5–3.0 px) | Start at 1.0. Try a smaller radius for fine feathers and a larger one for broader edges. |
| Detail (0–100) | Raise it for fine texture. Lower it if noise becomes distracting. |
| Masking (0–100) | Raise it to protect smooth areas while retaining stronger edges. This control uses local contrast across the image and creates no saved mask. |

Double-click a label to reset that slider. Choose **Return to Fit** or press **Z** to see the whole photo. The Fit preview uses fewer pixels, so use 1:1 to judge the full-size export. In [Sync](#sync-develop-settings), **Sharpening** copies all four values together. **Presence** controls Texture, Clarity and Dehaze as a separate group.

Kehpt reads global `Sharpness`, `SharpenRadius`, `SharpenDetail` and `SharpenEdgeMasking` values from Lightroom Classic, Camera Raw XMP and legacy presets. Reapply a preset or [review a catalog refresh](#changes-after-the-move) for existing versions. A partial preset changes only the fields it contains. Kehpt sharpens luminance after Presence and before grain. Compare with a Lightroom export because edge contrast and masking can differ between renderers.

## Adjust colour calibration

Open **Develop → Calibration** to change how red, green and blue combine across the photo. For example, shifting the blue primary toward cyan can change a purple jacket as well as the sky. To limit a change to one hue range, use the [colour mixer](#refine-a-preset-in-develop).

- Move **Shadow tint** left for green or right for magenta. The tint fades out by middle grey.
- Under each primary, adjust **Hue** and **Saturation**. All seven controls accept whole numbers from −100 to +100. Double-click a label to reset that value.
- Clear **Use Calibration** to compare with the previous colours. Choose **Calibration** in [Sync](#sync-develop-settings) to transfer these settings independently of the mixer and colour grading.

Kehpt reads global calibration values from Classic catalogs, XMP and legacy presets. If a hue or saturation is invalid, migration skips the supplied adjustments for that primary and reports their names. For existing versions, reapply the preset or [review a catalog refresh](#changes-after-the-move).

Kehpt adjusts the primaries in linearised sRGB before the global exposure and curves. It preserves luminance and reduces colour intensity where a channel would clip. Adobe camera profiles do not transfer. Compare a familiar portrait or colour target with your Lightroom export before syncing a full shoot.

## Grade shadows, midtones and highlights

In **Develop → Colour grading**, choose **Shadows**, **Midtones**, **Highlights** or **Global**. A dot marks a wheel with stored adjustments. Try a blue shadow at 225° and a warm highlight at 30°, starting with saturation around 15 on each.

- Drag around the wheel to choose a hue. Drag outwards to increase saturation. The centre removes the tint and remembers the hue. You can also use the **Hue**, **Saturation** and **Luminance** sliders or enter exact numbers.
- **Blending** sets how much the three tonal ranges overlap. **Balance** favours the shadows at negative values and the highlights at positive values. These controls appear when you select a tonal range. The **Global** wheel applies across the image independently.
- Check the strip under the controls to see the combined grade on a neutral ramp. Double-click the wheel to remove its tint. **Reset wheel** clears that wheel including luminance. **Reset grade** clears all four wheels, balance and blending.
- To tint a monochrome version, switch to **B&W** and adjust the grade. For a neutral black and white, clear the grade. [Sync](#sync-develop-settings) has a **Colour grading** group separate from the profile and colour mixers.

Kehpt imports the 14 global grading fields from Lightroom Classic and Camera Raw, including the split-toning fields used for the shadows, highlights and balance. For an older split tone with both hue and saturation pairs, at least one active tint and no modern grading fields, Kehpt sets blending to 100 for full overlap. Partial presets leave unspecified controls alone. Review the grade on your photos before syncing it. Kehpt approximates Lightroom in display RGB, after tone curves and before vignette and grain.

## Mix black and white

In **Develop**, choose **B&W** or set **Profile** to **B&W**. Open **B&W mix** to adjust how bright each original colour appears in the monochrome image.

- Lower **Blue** to darken a clear sky. Raise **Orange** to lighten warm skin tones. Adjust **Aqua** or **Red** if nearby hues need attention. The bands blend at their edges. Neutral greys stay unchanged.
- Drag a slider or enter a number from −100 to +100. Double-click the colour name to reset one band. **Reset mix** clears all eight bands and leaves the rest of the edit intact.
- Switch to **Colour** to see the colour edit. Kehpt keeps the B&W mix with this version and ignores it for colour previews, exports and proof comparisons.
- In [Sync](#sync-develop-settings), choose **B&W mix** to copy the eight sliders. Include **Profile** to switch the destination versions to B&W too. **Mixer** copies the separate colour adjustments.

Kehpt reads Lightroom’s saved `GrayMixer` values from Classic catalogs, XMP and legacy presets. A preset with mix values alone leaves the current profile unchanged. If Lightroom’s automatic mix is enabled, Kehpt flags that switch for review and uses any explicit slider values available. It cannot reconstruct missing automatic values. Compare a portrait and a landscape with Lightroom exports before applying the mix to a shoot.

## Refine a preset in Develop

![The point curve open on the same NASA photograph](native-curves.jpg)

Open **Colour → Colour mixer**. Choose **Band** and click a swatch to adjust one colour. To compare all eight colours, choose **Hue**, **Sat** (saturation) or **Lum** (luminance). **All** stacks the three groups. Switching views keeps your edits and undo history.

For example, to darken a blue sky, choose **Lum** and drag **Blue** to the left. Other blue objects in the photo will also darken. Hold **Shift** before dragging for finer control, or click the number to enter a value from −100 to +100.

**Adjust on the photo.** In Fit, choose **Hue**, **Sat** or **Lum** and click **On photo**. Wait for the crosshair. Press on a colour and drag up to increase the value or down to decrease it. The small circle marks your starting colour. The highlighted sliders follow that colour even when you cross another part of the photo. Neutral areas are ignored.

Release to save one undo step. Repeat on another colour or click **Done**. **Esc** discards the current drag and exits the tool. The adjustment affects matching colours throughout the photo. To work on just one object, [limit a mask with Point Colour](#point-colour).

Double-click a slider or its label to return one value to zero. In **Band**, **Reset band** clears the three values for the selected colour. **Reset mixer** clears all eight colours and keeps Vibrance, Colour grading and the monochrome mix. To compare without losing any values, turn **Use Colour mixer** off and back on.

**Experimental GPU previews.** On a desktop with OpenGL 3.2 or later, launch Kehpt with `KEHPT_GPU_EXPOSURE=1`. In Develop, choose Fit, Linear colour and Histogram. Turn off clipping warnings. With just exposure, white balance, highlight roll-off, Vibrance and the mixer in use, Kehpt can keep one 800 px preview on the GPU while you drag. Other adjustments can switch the preview back to the CPU. Release the slider and wait for the full Fit image and histogram before judging colour. To end the trial, unset the variable and restart. The setting leaves exports and sidecars unchanged.

Open **Light → Curve** to adjust the overall RGB curve or a single channel. Click the graph to add or select a point, then drag it. Use **Point**, **In** and **Out** for precise edits. The input and output range is 0–255. **Remove** leaves at least two points. **Reset channel** returns one channel to a straight line.

A preset that specifies only a red curve keeps your RGB, green and blue curves. Kehpt draws each curve with the same interpolation it uses for the exported JPEG. Imported Adobe settings can still look different from Lightroom. Use **Show original** to compare with the original or save a snapshot before trying a different preset.

## Convert a film negative

Start with a scan or a camera photograph of a negative that includes a clear, unexposed film border. Use the same backlight, capture exposure and camera white balance for every frame you intend to sync. A high-bit-depth TIFF or a supported RAW gives you more room to adjust a dense negative.

1. Open **Develop → Colour → Sample film base**. Click a clear stretch of the film border, away from lettering, sprocket holes and the backlight outside the film. Sample before cropping off the border. Press **Esc** to cancel.
2. Kehpt measures a patch up to 9 × 9 pixels on the full-resolution original. It switches on **Linear colour** and **Film negative** and shows the positive. If the sample is uneven, too dark or clipped, try another patch or rescan with a different exposure.
3. Use **Range (stops)** to set how much denser than the clear film a white highlight should be. Raise it to reveal detail in bright areas. Lower it if the image is too dark. **Film gamma** adjusts midtone brightness. Raising it lightens midtones. Start with 4 stops and gamma 0.65.
4. Choose **Sample grey** on a neutral midtone of the positive to correct a residual cast. Finish with the usual light, colour and crop controls. For a monochrome negative, choose **B&W**.
5. To reuse the conversion, choose [Sync…](#sync-develop-settings), then **None** and **Film negative**. Preview the other frames before applying. This enables linear processing on the destinations and preserves each frame’s white balance, exposure and roll-off.

Clear **Film negative** to compare with the scan while retaining the measured base and sliders. **Resample base** always reads the original scan. Turning off **Linear colour** removes the conversion along with the other linear adjustments. Undo restores them.

Kehpt divides each linear RGB channel by its measured base and converts transmission to a positive using a single film gamma. Conversion happens before preview resizing, white balance, exposure and roll-off. The chosen density range sets the white limit. The same conversion applies to JPEGs, proofs and both working TIFF formats. A film stock’s individual dye curves, ageing and scanner colour response can require further correction.

For scripts, run `kehpt project film-base Shoot 0.05 0.5 < version.json` with a row from `project open`. Coordinates are fractions of the oriented original before a Develop crop or rotation. The result contains the three linear RGB values in `base`. Assign the result to `settings.linear.negative` on that version. Optional fields include `enabled`, `range` (1–10 stops) and `gamma` (0.3–2.0). Sampling alone leaves the project unchanged.

## Set white balance from the original

In **Develop → Colour**, turn on **Linear colour** for the current version. For RAW files, Kehpt uses LibRaw’s 16-bit linear output with camera white balance and automatic brightening off. A photo may look darker at first. Adjust **Light → Exposure** to taste. You can use the same controls on JPEGs and TIFFs.

1. Click **Sample grey** and choose a midtone on a neutral surface in the photo. Sampling also switches on linear colour. Press **Esc** to cancel.
2. Kehpt checks a 9 × 9 patch on the full-size original. If it is too dark, clipped or strongly coloured, choose a different area. A successful sample resets Warmth and Tint and saves the correction in the version.
3. Raise **Warmth** to move towards amber or lower it to cool the image. Raise **Tint** for magenta or lower it for green. **As shot** resets the sample and both trims.
4. Increase **Roll-off** to soften bright highlights as exposure rises. It cannot recover detail already clipped in the source. **As shot** keeps this control and your exposure setting.

Turning off **Linear colour** removes these adjustments and restores the previous rendering method. **Undo** restores them. Existing versions stay on their original processing path until you opt in. These controls use relative colour changes. Lightroom temperature, tint and camera profiles still need a visual check.

Kehpt applies white balance, exposure and roll-off in floating point before converting to 8-bit sRGB for repairs, masks, creative adjustments and JPEG output. The preview uses reduced linear data and can differ in fine detail. Sampling and delivery always read the original. To continue editing in another application, [save a working TIFF](#save-a-working-tiff) directly from this version.

## Mask and repair a photo

In **Develop**, choose **Masks**. For a two-point tool, drag directly on the photo. The white marker shows the start and the blue marker shows the end. Press **O** to show or hide the selected mask. The pink overlay is the default. Press **Shift+O** to [inspect edges against other backgrounds](#inspect-mask-edges).

![A two-point subject mask in the native Develop workspace](native-masks.jpg)

*Public Apollo 11 photo from NASA. The overlay shows the selected areas before refinement.*

| Tool | Gesture |
| --- | --- |
| Linear | Drag from the area you want to adjust toward the area to leave unchanged. |
| Radial | Drag from the centre to the edge of a circle. |
| Colour range | Click a colour on the photograph. Add more samples to include other shades. |
| Luminance | Select by brightness. Drag the handles on the grey scale or enter the two endpoints. |
| Brush | Click for one dab or drag a stroke. Radius is a percentage of the short image edge. |
| Subject | Drag from the subject to a nearby background colour. Check the overlay and try Fine edges, Patterned background or Solid background. |

Choose an existing mask in the list. Use **Paint** or **Erase** for corrections. **Invert** switches the adjustment to the other side. Adjust exposure, saturation, warmth, tint, feather and opacity independently for each mask. **Reposition** replaces the two markers. **Done** hides the guides. Each version holds up to eight masks with a shared limit of 96 strokes and 1,200 points.

In **Repair**, select **Heal** to blend colours at the edge or **Clone** to copy the sample. Drag from the blemish to a clean sample. Select a saved repair to change its size, opacity or position. Undo reverses a whole stroke or repair. Each version holds up to 96 repairs.

Kehpt saves local edits with the photo version. Preview, full-size JPEG, batch and proof exports apply repairs first, then masks, then global adjustments. Check subject edges at export size because the preview uses fewer pixels. Recheck favourites after changing a mask or repair.

### Inspect mask edges

Select a mask in **Develop → Masks**. Choose a view below **Show mask** or press **Shift+O** to cycle through the four views. **O** switches between your chosen view and the edited photo.

| View | What to look for |
| --- | --- |
| **Pink overlay** | Check the overall selection on the edited photo. |
| **Black and white mask** | White is selected, black is outside and grey shows partial coverage. Look for holes, stray brush strokes and hard transitions. |
| **Photo on black** | Light halos, pale strands and bright background spill stand out. |
| **Photo on white** | Check dark fringes and gaps along the outline. |

Start in Fit, then press **Z** to check hair or fabric at **1:1**. Use **Paint** and **Erase** to correct the selection. Press **O** to check the adjustment on the actual photo.

These views show the selection after brush corrections, inversion and any colour or luminance limits. **Opacity** controls the strength of the adjustment, so lowering it leaves the selection visible. The two background previews blend the edited photo in linear light. They can reveal contamination from the original background. They do not remove that colour or change the background in a delivery. Inspection settings stay out of sidecars, undo history and exports.

### Point Colour

To darken a blue sky and keep a blue jacket unchanged, open **Develop → Masking** in Fit. Use **Brush** to paint over the sky, choose **Limit by Point Colour…** and click a blue patch. The colour limit applies inside the painted area. For a change across the whole photo, choose **Point Colour** under **New mask** and click the colour directly.

1. Use **Include…** to sample another shade and **Exclude…** to protect a nearby colour. You can save up to five of each. Click a numbered swatch to replace it or **×** to remove it.
2. Turn on **Show mask** and choose **Black and white mask**. Under **Range**, narrow **Hue** in degrees, **Saturation** or **Luminance** in percentage points around the samples. **Softness** controls how gradually the selection fades inside those limits. White shows full coverage. Black stays untouched by this mask.
3. Press **O** to hide the overlay. Under **Shift**, lower **Luminance**. Use **Hue** to turn the colour around the wheel, or **Saturation** to change its intensity. Click a number to type a value. Double-click a slider to reset it. **Reset shifts** keeps the selection.
4. Turn on **Measure selected mask** above the graph to inspect the edited pixels. The overlay stays out of the readings and exported photos.

Syncing the Colour mixer keeps each photo’s own Point Colour masks. Fit may average fine detail when it scales a photo down. Check fine edges at 1:1.

Point Colour uses HSL values sampled after linear development and repairs. A grey swatch selects neutral tones. If an included colour and an exclusion overlap, pixels closer to the exclusion receive less of the adjustment. To separate identical colours, use a spatial mask. **Remove limit** discards the Point Colour samples and shifts while keeping the underlying mask and its other edits.

### Select a colour range

To adjust the red flowers in a portrait, choose **Develop → Masks → Colour range**, then click a petal. The current mask view shows the selection. Choose **+ Sample** and click a shaded petal to include that colour too. Press **O** to hide the overlay and adjust Saturation or Exposure.

- Use up to five colours per mask. Click a numbered swatch to replace it, or **×** to remove it when several are present. Hover over a swatch to read the saved RGB values.
- **Tolerance** sets how closely a pixel must match its nearest swatch for full coverage. Increase it to include similar shades. **Colour fade** softens the transition beyond the tolerance. Both controls use distance in CIELAB (ΔE76), which includes lightness. Zero for both controls selects exact RGB matches.
- **Paint** can add another area and **Erase** can remove one. To keep a similar colour elsewhere in the photo unchanged, start with a brush or subject mask around the flowers instead. Enable **Limit by colour** and click a petal. Add **Limit by luminance** to restrict the effect further. Both limits apply after painting and inversion.

The picker reads a 3 × 3 patch at full resolution and chooses a pixel close to its average. It samples after linear development and repairs, before masks and creative adjustments. A monochrome version can still select flowers by their original colour. The project saves the swatches, so later changes to white balance or repairs may require resampling. Check the result at **1:1** before delivery.

### Select a luminance range

To lift the dark parts of a portrait, choose **Develop → Masks → Luminance → Shadows**. Press **O** to hide the mask while adjusting Exposure. A new mask starts at **Midtones** with the overlay on.

- Drag the upper handle to set **Low** and the lower handle to set **High**, or type the values. The scale runs from black at 0 to white at 100. Tones between the endpoints receive the full adjustment at 100% opacity.
- **Range fade** softens the transition outside both endpoints. A fade of 10 extends a 35–65 range to 25–75. Set it to zero for a hard cutoff.
- **Paint** adds areas outside the range and **Erase** removes areas. **Brush feather** controls the softness of those strokes. **Invert** switches to the opposite selection.

To brighten only the dark parts of a face, first select the face with a brush or subject mask. Enable **Limit by luminance**, then choose **Shadows**. The range restricts the entire selection, including brush corrections and inversion. Turn the limit off to recover the underlying selection. Refining a subject with ViTMatte leaves the range editable.

Kehpt measures perceptual lightness (CIE L*) after linear development and repairs, before other masks and creative adjustments. Changing the mask’s exposure keeps its selection stable. Changing RAW development or repairing the underlying pixels can change the selection. Check fine transitions at **1:1**. These controls are for Kehpt project versions. Lightroom’s local masks do not transfer.

### Optional automatic masks

Expand **Automatic masks → Model setup**. Select a trusted ONNX Runtime library for the current session or configure `ORT_DYLIB_PATH`. Choose which models to download. Kehpt verifies the pinned files from Hugging Face. Review the [model terms](../NATIVE.md#automatic-subject-masks-on-main) before using them commercially. Your photos stay on the computer.

- **Select subject** runs BiRefNet Lite. **Select with fine edges** adds ViTMatte.
- [Inspect mask edges](#inspect-mask-edges), especially on hair, transparent areas and complex backgrounds. Use **Paint** and **Erase** to correct mistakes.
- **Refine selected mask** runs ViTMatte on an existing brush, guided subject or automatic mask. Include clear areas on both sides of the edge. The new selection incorporates earlier brush corrections and retains the adjustments and inversion. Use **Undo** to restore the prior mask.
- The models work at up to 512 pixels on the long side. **Refine edges with photo detail** uses local image detail when rendering the mask. Check a full-size export before relying on fine details.

![A brush-corrected selection after refinement with ViTMatte](native-automatic.jpg)

**Move the whole project folder, including the hidden `.kehpt/masks` directory.** Kehpt stores each generated opacity map once and references it in edit history. Other computers can adjust and export these masks offline without either model. Keep the maps even after deleting a mask because undo history and earlier versions can still use them. If a required map is missing or damaged, restore it from backup before delivery.

## Bring over classic Kehpt picks

If you culled a shoot in the earlier Kehpt app, open the folder containing its original photos and classic database. Save your decisions in the folder before moving it to another computer. For an Adobe catalog, use [Continue from Lightroom](#choose-how-to-start).

1. Choose **Library → Project → Review Classic Picks…**. The same control is in the **☰** menu. It appears when the folder contains a classic Kehpt database.
2. Review the thumbnails and compare flags, ratings and colour labels. **Select manual only** checks decisions marked as human overrides. **Select all** includes automatic results. You can also check individual photos. Nothing is selected initially.
3. Choose **Save selected…** and review the counts. **New edit file** saves the decision beside the original. **Keep both** adds a separate **Classic decision** version with the first version's adjustments and the classic rating, flag and label. Existing versions keep their own decisions.
4. Choose **Save to folder**. Kehpt checks the selection again, saves and reloads the folder. The original photos, classic database and companion files stay in place. If you stop during saving, run the review again for the remaining photos.

![Manual choices selected for three NASA Apollo 11 photographs, with a conflicting five-star version preserved](native-classic-picks.png)

Kehpt checks each original against the fingerprint stored at ingest. **Skipped** explains missing, changed or unverified originals and unreadable edits. Reconnect moved classic projects before importing decisions. Continue using Classic Review for photos with classic Develop adjustments. Keep your database backed up for these photos and for any decisions you leave behind.

Matching versions and previously imported decisions are omitted on the next review, even if you subsequently edit an imported copy. A new decision in the database can be reviewed again. If you save both versions, check your filters before delivering a set because each version can be exported separately.

For scripts, run `kehpt project decisions "My Shoot"`. Review `choices` and `skipped`, then send a JSON array containing the selected `id` and `plan` pairs on standard input to `kehpt project decisions "My Shoot" --write`. If a choice has changed, review the current files again.

## Review suggested picks

![Cull shows a previously rated frame with focus and exposure scores](native-cull.jpg)

*Public Apollo 11 photographs from NASA, with ratings from the example catalog.*

In **Cull**, choose a genre and a target keep rate. The count covers the entire open project, even with a filter active. **Suggest picks** analyses each original once. Existing picks and non-rejected star ratings count toward the target. A rejection stays rejected. If a virtual copy has a decision, the original is protected too. Similar frames compete for a place and exposure brackets can take the result over the target.

- **Suggested picks** shows new recommendations on the first version of each original. Press **P** to keep a frame, **X** to reject it or leave it undecided. The queue is a snapshot so you can revisit your choices.
- **Second Look** flags close calls and possible focus, exposure or eye problems. Use **Survey burst** or [compare against a pinned photo](#compare-across-bursts) to check neighbouring frames. Scores describe the original preview. Face checks depend on the local detector.
- [Variations](#compare-variations) shows similar shots kept in separate groups because the original previews differ. [Exact copies](#review-exact-copies) finds identical files.
- Choose **All photos** to return to every version. Run the analysis again to update the queues after making decisions. Reopening the project clears them.

Analysis uses temporary in-memory tables and a preview cache under your home directory. The built-in detector also caches measurements there so changing the target or genre can reuse previous work. You can stop it without changing flags, ratings, XMP or project sidecars. The same read-only ranking is available as `kehpt project suggest PROJECT --genre wedding --target 20`.

### Compare across bursts

After **Suggest picks**, use **Review bursts** in Cull to see groups of two or more originals. The list follows project order and skips extra versions of the same file. It starts with the selected photo’s burst when available. A single frame outside a burst starts you at the first group.

1. Select a frame you like and press **Shift+C** or choose **Pin as reference**. The reference stays on the left. You can pin a frame from a different folder in the same project.
2. Choose **Compare burst** in the inspector or **Review bursts** in the sidebar. Without a reference, the burst opens in Survey.
3. Use **[** and **]** to change bursts and the left and right arrow keys to step through candidates. Press **K** to check focus at the same spot on both photos. In Compare, new ratings, flags and colour labels apply to the candidate. If only the reference matches your filters, rating pauses.
4. Press **Shift+C** to replace the reference with the current candidate or **Shift+U** to clear it. **Back to queue** restores your previous view, search and photo filters. Your original selection returns if it still matches. Any decisions you made stay in place.

Opening a burst temporarily clears the search and minimum rating so you can see the entire group. Choosing another source or running **Suggest picks** again discards the return point.

### Check imported files in Library

Use this source-build check when you suspect an edit was left behind, an original was moved or a backup needs checking. It compares the files with a completed Kehpt card import. It can only check files that import recorded.

1. Open the **destination folder** in Library. For example, if the import created `Pictures/2026-04-18`, open `Pictures`.
2. Under **Project**, choose **Check Import Files…** and select a trusted `kehpt_import_logs/<run>/summary.json`. You can use a copy of the summary after moving the library. The card can stay offline.
3. If that import included a second copy, choose **Choose backup…** and select its current root. The review checks both destinations again. A verified copy must match the recorded size and checksum.
4. Filter by **Missing**, **Changed** or **Unreadable**. Use the arrow keys to move between results. Select a sidecar to see its associated photos. A shared `A.xmp` can belong to both `A.NEF` and `A.JPG`. A full-name `A.JPG.xmp` or `.greycard/A.JPG.gcd` follows the JPEG.
5. Use **Show in Library** for a verified photo that is open in the project. A grid badge marks photos affected at the last check. Select one and choose **Review Import** to return to its issue. **Clear report** removes the badges. Opening another project also clears the results.

**Changed can mean a newer edit.** Keep both versions until you have compared them. **Copy file path** copies the location of the counterpart to the clipboard. The review never writes to your photos or sidecars. Check for a renamed file before recovering a missing copy, then choose **Check again**. If no library files match, check the folder you opened first.

### Restore a missing imported edit

After [checking the import](#check-imported-files-in-library) with its backup connected, select a missing XMP or Greycard file on the library drive. **Restore missing edit…** appears when the associated original or RAW/JPEG pair matches the import and there is a single verified backup for that edit.

1. Check whether the edit was intentionally moved or renamed. Close other editors.
2. Choose **Restore missing edit…**. Compare the backup path, destination and associated photos. Press **Esc** to cancel without writing.
3. Choose **Restore and Verify** to recheck both folders and return this one file to its original library location. A large import can take time to recheck. The result shows the restored path and any remaining issues.

Kehpt never replaces an existing file. A changed original, a different backup, a conflicting filename or an extra photo that could share the XMP stops the restore. Check again after resolving the conflict. Reopen the folder to refresh imported metadata. Greycard files remain in their original format and existing Kehpt versions stay unchanged. For missing Kehpt versions, use [Restore Edits](#restore-missing-or-damaged-edits).

### Compare variations

After **Cull → Suggest picks**, choose **Variations** when it appears. For example, two shots of the same scene may look alike until you compare the lighting. The queue shows the first frame that started a separate group and the earlier frame Kehpt compared it with.

1. The reference is on the left. Use the left and right arrow keys to step through candidates on the right. The reference follows each candidate, even if it falls outside the current search. A manually pinned reference resumes when you leave Variations.
2. Use **All changes** to filter by brightness, colour, composition or aspect ratio. The inspector explains the change and identifies the reference by its folder path. If several groups were considered, the comparison uses the last one ruled out by the variation check.
3. Start with the unedited originals. Choose **Show both with edits** to see the first version of each photo with its saved or pending edits. Press **Z** for linked detail or **K** for focus peaking. Press **C** to return to Compare after inspecting a photo alone.
4. Choose **P**, **X** or a star rating for the candidate. Use **Ctrl/Cmd Z** to undo a decision. Opening a pair leaves both files and all decisions unchanged.

The comparison uses the original previews. Kehpt checks the aspect ratio, then colour, brightness and the distribution of light across 25 regions. A change in composition can also come from movement or a lighting change. The queue only covers frames the burst check considered similar and then separated. It cannot tell whether a variation was deliberate. It omits later frames in the same group and extra virtual versions. Run **Suggest picks** again to refresh the pairs.

### Review exact copies

After **Cull → Suggest picks**, choose **Exact copies** to see every file whose original bytes match another file in this project. The queue appears only when matches exist. Its count includes every matching path once, even if the photo has several virtual versions.

Select a photo and choose **Survey copies** to compare its set across folders and bursts. Check the path in the inspector to tell identical filenames apart. Opening a set clears the search and photo filters so you can see unrated copies too. Survey shows up to four at a time. Use the filmstrip to move through larger sets and **All exact copies** to return to the grid.

Each file keeps its own flags, stars and edits. A different sidecar can give two copies different looks. Changing metadata inside a file changes its bytes and takes it out of the set. Kehpt never deletes or merges files during this review. Run **Suggest picks** again to refresh the queue.

### Check saved picks

Use a shoot you have already reviewed. In **Cull**, set the genre and target keep rate and choose **Check saved picks…**. Kehpt ranks the whole project with saved flags and ratings hidden, then compares the result with the decisions on disk. The check leaves the current selection, suggestion queues, original photos and sidecars alone.

- **Shortlisted** counts saved keepers that made the initial cut.
- **Second Look only** shows additional frames worth checking. A warning on a frame already shortlisted adds nothing to this count.
- **Missed by both** shows keepers that neither queue surfaced. Where a different frame from the same burst was shortlisted, compare the two originals side by side.
- **Saved rejects** lets you inspect rejected frames that either queue surfaced. Photos without a decision contribute to review workload and stay outside the keeper and reject counts.

Use the left and right arrows to move within a list. Choose **Back** or press Escape to return to Cull.

Each original counts once. A pick on any version takes precedence, followed by a star rating on a non-rejected version, then a rejection. The check uses an original preview even when the decision came from a virtual copy. Saved decisions can include imported or automatic flags. For a meaningful quality check, use independently reviewed shoots and avoid testing on photos used to tune custom weights. Kehpt reports when project weights are present.

For scripts, run `kehpt project suggest "My Shoot" --check-picks --genre wedding --target 20`. The `pick_check` report includes counts for `originals`, `shortlist` and `extra`, fractions of saved keepers found before and after Second Look (`shortlist_recall` and `review_recall`), and per-original results in `frames`. It requires at least one saved keeper.

#### Compare keep rates

Choose **Compare targets…** in the saved picks report. Kehpt scores the shoot once and compares your target with 10%, 20%, 30%, 50%, 75% and 100%. Each target appears once. Use the up and down arrows or select a percentage to see the change from your current target.

| Column | What it counts |
| --- | --- |
| Shortlist | All originals selected at that target, including protected exposure brackets. |
| Extra | Additional originals surfaced by Second Look. Add this to the shortlist to estimate review work. |
| Keepers found | Saved keepers on the shortlist plus additional keepers in Second Look. |
| Missed | Saved keepers outside both queues. |
| Rejects | Saved rejects you would encounter across the two queues. |

For example, if moving to 30% adds 50 frames and finds two more saved keepers, you can decide whether that extra review is worthwhile. A 100% target can still miss a keeper when another photo won its burst. Protected brackets can exceed a small target. The comparison measures frame counts. Actual review time depends on the shoot.

Choose **Back to saved picks** or press Escape to keep the current target and return to the same frame. **Use 30% in Cull** sets the chosen percentage and returns to Cull. Run **Suggest picks** to refresh your queues. Suggestions honour existing flags and ratings, so the final shortlist can differ from this check.

For scripts, each entry in `pick_check.targets` contains `target`, `shortlist`, `extra`, `missed`, `shortlist_recall` and `review_recall`. The detailed `frames` list covers the requested percentage only.

## Save a working TIFF

Choose a working TIFF to continue editing a single photo in another application. Kehpt reads the full-resolution original and applies **Linear colour**, exposure and framing. These files include any film conversion, sampled white balance, warmth, tint, highlight roll-off, flips, turns, straightening and crop.

1. In **Develop → Colour**, turn on **Linear colour** and check the exposure. RAW decoding can look different after enabling this option.
2. Open **Deliver → Single** and choose a format.
3. Choose **Save working TIFF…** and a new filename outside the project. Kehpt checks the original before and after processing. It leaves existing files alone.

| Format | When to use it |
| --- | --- |
| **Finished JPEG** | Send the photo with all current edits applied. |
| **Working TIFF · 16-bit** | Continue retouching in an application that reads sRGB. Values above white are clipped. |
| **Working TIFF · 32-bit** | Keep highlight values above white in linear sRGB. Use an editor that supports floating-point TIFFs. Leave Roll-off at zero to keep uncompressed highlight values. |

Both TIFFs use lossless Deflate compression and contain an ICC profile. They leave out repairs, masks, calibration, curves, grading, sharpening and other finishing edits. The canvas shows the finished version, so the working file may look different. These intermediate files stay out of client proofs and delivery history. Kehpt leaves the project path, captions, keywords and edit history out of the TIFF.

### Export a working TIFF from the command line

Supply one photo version from `kehpt project open` as JSON on standard input. The version must have Linear colour enabled. If it contains finishing edits, review them first and add `--before-finishing` to explicitly leave them out.

```sh
kehpt project working-tiff Shoot Portrait.tif < version.json
kehpt project working-tiff Shoot Highlights.tif --float --before-finishing < version.json
```

## Edit a copy in another application

Use **Deliver → Single** for a round trip to your retouching application.

1. Choose **Finished JPEG** to include all edits, or a [working TIFF](#save-a-working-tiff) to start from linear colour, exposure and framing.
2. Choose **Edit a copy in…**, select a trusted editor application and save a new file outside the project. Kehpt gives the editor only the path to that copy. If the editor fails to start, open the saved file manually.
3. Finish the edit and save a flattened RGB JPEG or TIFF. Return to **Deliver → Single** and check the photo and version shown under **Return from editor**. Choose **Add retouched copy…** and select the finished file. You can also bring back an earlier export this way.
4. Compare the source version on the left with the returned photo on the right. Press **P** to pick the returned photo if you want to include it in a picks-only delivery. To compare again later, select the retouch and choose **Deliver → Single → Compare with source**.

Kehpt copies the file into **Retouched** and gives it an independent sidecar. It checks the file contents, opens the image and verifies the selected source version before publishing both files together. The original and external file stay in place. The returned photo inherits stars, colour label, title, caption, capture time, keywords and collections. It starts unflagged with no creative adjustments. Returned TIFFs start with Linear colour enabled to retain floating-point highlights.

Selecting the same file again for the same source version reopens the existing copy and preserves its edits. A changed file creates a separate copy. Kehpt uses the selected source version for this association, so check the name before adding a file. **Compare with source** shows that version’s current edits. The external file can be offline.

#### Compare a retouch after a rename

If you moved the original inside the project, reopen the project folder. [Reconnect edits](#reconnect-edits-after-a-rename) if you left its sidecar behind. Select the returned photo and choose **Deliver → Single → Compare with source**. Kehpt checks both files and finds the same source version, including a Lightroom virtual copy. Adding the same finished file again for that version reuses the copy in **Retouched** and keeps its picks and adjustments.

The search runs when you ask to compare or add a retouch. It requires one exact match of the same file type. If another file occupies the old path, several copies match or the saved version is missing, restore the original location and edits first. For photos without saved edits, a move also requires the same starting settings. Older retouches may lack that record and require the original path.

For scripts, add `--editor` and a trusted application path to `project export` or `project working-tiff`. For the return, pass the source version from `project open` on standard input. To check the association later, pass the retouch’s current row as `returned.json`.

```sh
kehpt project working-tiff Shoot Working.tif --editor "/path/to/editor" < version.json
kehpt project retouched Shoot Finished.tif < version.json
kehpt project retouch-source Shoot < returned.json
```

## Deliver a set and collect favourites

Choose **Deliver** in the same window. **Single** saves the active version. For **Batch** or **Proof**, use the Library filters to narrow the set by folder, collection, search, rating, flag or colour label. Choose **In view** for every visible version except rejects, or **Picks in view** for visible picks only. Virtual copies are separate versions.

1. For **Proof**, enter a client-facing gallery title. Select the maximum long edge in pixels. Full resolution is available for batch JPEGs and returns.
2. Choose a new folder outside the project. **Check delivery** verifies the selection. Confirm the count to start. You can stop between photos. Kehpt publishes the new folder only after rendering and checking the JPEGs.
3. Share the proof folder. The client opens `index.html` offline, selects favourites and chooses **Save List**. Proofs have numbered filenames. The private link to original paths and edits stays in `.kehpt/proofs` in your project.
4. In **Returns**, load the client's list and choose a new destination. Check the delivery. **Show client favourites** lets you inspect the exact versions in the grid without changing any ratings. This selection is available for the current session.
5. If any favourites changed, choose **Compare changed edits…** to [compare the two edits](#compare-changed-favourites). You can also export all current edits directly. A changed original, missing version, rejection or unrecognised return blocks the export. Recheck after further edits. The final JPEGs follow the order of the returned list.

### Find an exported JPEG

Open **Deliver → Delivery history…** in the project you exported from. Choose **Find JPEG…** and select a delivered file. Kehpt compares the file contents with the JPEGs recorded in this project. Renaming or moving the file keeps the match. Re-saving it, resizing it or changing its embedded metadata can break the match.

Choose **View files** and select a filename to see the original path, version name and edit choice at export. For client returns, you can see the proof number and whether the export used the proofed edit, a newer edit or an unchanged version. If several exports produced identical JPEGs, Kehpt shows all matches. Use **Show all** to browse deliveries by date without a copy of the JPEG.

New native single JPEGs, batches, galleries and returned favourites get a private record in `.kehpt/deliveries` after successful publication. Keep that folder with the project. Share only the output files or finished gallery folder. **File and edit identifiers** shows the version ID, the recorded revision when available, and fingerprints for the adjustments, original and JPEG. These can identify a particular edit. Restoring it still requires the original and saved adjustments.

History starts with exports made in this version. Earlier deliveries and classic exports are outside its scope. If history cannot be written, Kehpt warns you and keeps the finished export. A forced quit immediately after publication may also leave an export without a record.

From the command line, use `kehpt project deliveries PROJECT` to list deliveries, `kehpt project deliveries PROJECT --id ID` to inspect one or `kehpt project deliveries PROJECT --jpeg FILE` to find exact matches.

### Reopen a delivered edit

1. In **Deliver → Delivery history…**, choose **View files** and select a JPEG. If more than one file matches, check the original and version name.
2. Choose **Check edit**. Kehpt verifies the original by content and looks for the delivered adjustments in that version’s current settings, history, snapshots and unedited defaults. It renders the photo at the delivered size and checks for a byte-for-byte match. This step leaves your edits alone.
3. Choose **Open as new version**. Kehpt repeats the check and opens a separate editable copy in **Develop**. The copy shares the original and inherits the version’s current rating, flag, keywords and collections. The existing version keeps its own settings, snapshots and history.

The receipt stores fingerprints. It cannot reconstruct adjustments that were never saved or have dropped out of history. Save a named snapshot for important looks. A missing mask, changed original or different renderer can prevent verification. Moving the entire project together is fine.

#### After moving an original

If the original is missing from its recorded location, **Check edit** searches for identical file contents in the open project. Check **New location** before choosing **Open as new version**. The new version goes beside the photo there. The original delivery record keeps its old path. If the photo moves again before saving, repeat the check.

- Move each photo with its Kehpt sidecar. If the edits stayed behind, [reconnect the photo](#reconnect-edits-after-a-rename) first. If you moved the files while the project was open, reopen the project to refresh the Library.
- Kehpt stops if a replacement occupies the old path, the file type changed, several visible originals match, or the delivery included identical photos under different paths. Restore the intended photo and edits to their original location to resolve ambiguity.
- Older records lack the original file size and may require reading every photo. Use **Stop** to cancel before a copy is saved.

#### Check a delivered edit from the command line

Use the delivery ID and the **exported filename** in its record. Use the returned plan to confirm the copy.

```sh
kehpt project deliveries PROJECT --id ID --file=photo-000001.jpg
kehpt project deliveries PROJECT --id ID --file=photo-000001.jpg --write --expect PLAN
```

### Resume a JPEG batch

1. In **Deliver → Batch**, turn on **Allow resume** before checking the delivery. Leave enough space on this computer for a second copy of the JPEGs. Kehpt saves completed photos under `~/.kehpt/export-queue`, separate from the destination.
2. Choose **Stop** to pause between photos. You can quit Kehpt, change Library filters or start another delivery. Reopen the same project at the same location on this computer.
3. Open **Deliver → Batch → Saved batches…** and choose **Check batch**. Review the saved order, versions, size and destination. The folder you chose must still be unused. A change to an original, edit or rendering software can require a new batch.
4. Choose **Resume export**. Kehpt verifies each saved JPEG before reuse and renders any missing or damaged frames again. The delivery folder appears only when the whole set is ready. Kehpt then removes its saved batch.

For [linked originals](#keep-originals-on-existing-drives), keep the source drives in place during delivery. If Kehpt reports that the approved folders or index changed, check the drive locations and reload the project. Choose **Check batch** again. If the output folder is now inside a source folder, start a new batch with a different destination.

To free space without finishing, choose **Discard… → Discard batch**. This removes only the local batch. Originals, edits and delivered folders stay in place. A forced quit can also leave a temporary `.kehpt-delivery-*` folder beside the destination. Resume always starts in a fresh temporary folder.

### Resume a proof gallery

Choose **Deliver → Proof**, enter the title your client should see and turn on **Allow resume**. The [same local storage requirements](#resume-a-jpeg-batch) apply. Single photos still use their usual export workflow.

After a stop, open **Saved batches…** from **Batch**, **Proof** or **Returns**. Choose **Check batch** next to the gallery. Check its title, destination, photo order and size before choosing **Resume gallery**. To change the title or selection, start a new gallery.

Share only the completed gallery folder. Keep the project's private `.kehpt/proofs` folder so Kehpt can match returned favourites to the correct versions. Your client sees the title and numbered photos. The original filenames, version names and editing instructions stay in the project.

### Resume a client delivery

In **Deliver → Returns**, load the client's list and turn on **Allow resume**. Choose a destination, check the delivery and [review any edits that changed](#compare-changed-favourites). When you start the export, Kehpt saves the ordered proof numbers and your edit choices locally with the completed JPEGs.

1. Reopen **Saved batches…** and choose **Check batch** for the client delivery. Kehpt checks the saved selection against the private gallery record, originals, edits and available history. It can do this even if the downloaded list has moved.
2. Check the order and the edit beside each photo. **Proofed** uses the earlier adjustments your client saw. **Current** uses your newer adjustments. **Unchanged** means the two match. Hover over a row to check the numbered proof, original path and version. If files moved before the batch started, confirm their locations again.
3. Choose **Resume export**. A later change to an original, selected version or verified path can block resume. Restore the original state or start a fresh delivery.

A revised client list requires a new delivery. Replacing the downloaded file leaves the saved selection intact. Use **Discard…** to remove a superseded batch when you no longer need it.

#### From the command line

To check a JPEG batch, run `kehpt project deliver PROJECT OUTPUT --all --resumable --edge 1600`. To check a gallery, run `kehpt project deliver PROJECT OUTPUT --all --resumable --proof "Client proofs"`. Review the result, then repeat the command with `--write --expect PLAN`, replacing `PLAN` with the returned plan identifier.

For returned favourites, check with `kehpt project deliver PROJECT OUTPUT --favourites LIST --resumable`. Add `--as-proofed` to use the verified earlier adjustments on every changed photo. Repeat the checked command with `--write --expect PLAN` to start.

After an interruption, run `kehpt project export-queue PROJECT`. Check the saved selection with `kehpt project deliver PROJECT OUTPUT --resume PLAN` and repeat that command with `--write --expect PLAN` to finish. To discard a batch, use `kehpt project export-queue PROJECT --discard PLAN`.

### Return favourites after a rename

If you move photos within a project, move their edit files with them or [reconnect the edits](#reconnect-edits-after-a-rename) first. Keep the project’s private `.kehpt/proofs` folder with the originals. The client can still use the gallery you sent.

In **Deliver → Returns**, check the list as usual. For missing paths, Kehpt reads the contents of possible matches by file size and checks each original and version against the private gallery record. Review **From** and **To** for each move. Hover over a shortened path to read it in full. Select **I checked the new paths** before exporting. A second move requires a fresh check.

If the previous location is occupied, the old edit file is stranded, the extension changed or identical originals make the move ambiguous, restore the original layout or resolve the conflict first. A moved photo without a saved edit file must still have the same version as when proofed. Original files, client lists and private gallery records stay unchanged. For scripts, inspect each `from` and `to` in the check's `moved` array before using its plan.

### Compare changed favourites

Use the left and right arrows to move through changed favourites. Choose **Proofed edit** or **Current edit** for each one. Both previews render from the original. **All verified proofs** switches every available match to its earlier settings. An unavailable proof keeps the current edit and shows a warning. **All current** clears those choices.

Choose **Check choices** to verify the list and destination again, then confirm the counts in **Returns** before exporting. **Back** or Escape discards unconfirmed choices. Changing the destination or JPEG size starts a fresh check with current edits. Export choices never change the project versions or the client's list.

Kehpt verifies the earlier adjustments against the project's private gallery record. It checks this version’s history, named snapshots and the original without adjustments. Keep a named snapshot before sending proofs if you expect more than 40 changes to a version. Missing mask assets can make earlier settings unavailable. The proofed option renders a fresh JPEG at your chosen size, so it can differ from the smaller gallery JPEG.

For scripted delivery, run `kehpt project deliver PROJECT OUTPUT` to check picks. Add `--all` to include unflagged photos, `--min-stars 4` to set a threshold, `--proof "Gallery title"` to make a gallery or `--favourites FILE` for a returned list. With `--favourites`, add `--as-proofed` to require verified proof adjustments for every changed favourite. If any are unavailable, this check fails. Repeat the same command with `--write --expect PLAN_VALUE` using the plan from the check.

## What carries over

| Input | Behavior in this preview |
| --- | --- |
| Lightroom Classic SQLite catalogs | Reads known tables for folder paths, ratings, flags, labels, virtual copies, keywords, collection membership, [folder stacks and their order](#browse-lightroom-stacks) and available captions. Catalog schemas vary. Cloud-only libraries need local originals and a Classic catalog. |
| Camera Raw XMP and develop settings | Approximates supported exposure, contrast, saturation, vibrance, [Texture and Clarity](#adjust-texture-and-clarity), [Dehaze](#reduce-haze-or-add-mist), [noise reduction](#reduce-noise), [sharpening](#sharpen-edges), tonal adjustments, [calibration](#adjust-colour-calibration), colour mixer, curves, monochrome, [colour grading and split toning](#grade-shadows-midtones-and-highlights), vignette, grain, [manual lens distortion](#correct-lens-distortion) and [supported photo framing](#check-imported-framing). Unsupported settings are reported where detected. Kehpt uses its own rendering pipeline. |
| Profiles and local adjustments | Profile files from selected preset roots are archived. Adobe profile rendering, masks, healing, perspective corrections, AI data, smart collections, smart previews and Lightroom undo history are not recreated. Keep Lightroom and its supporting files for those. |
| Companion files | Preserves stem and full-name XMP, full-name `.gcd` and `.gcd.other` beside the original or inside `.greycard`. Greycard files are preserved as bytes. Use Greycard to interpret them. |
| Other media | Some media can be copied without being viewable. The native grid shows supported photos. RAW decoding depends on camera support and LibRaw. |
| Earlier Kehpt shoots | Use the menu for classic AI culling, review, masks, older proof returns, film and database-based output. These still use the classic database and some open a browser. Existing database edits stay protected. Portable edits are separate and are exported from native Deliver. |

## Check a migration from the command line

Run the first command without `--write`. Use the returned plan value for the second command. Repeat the same options for both. Add `--root '10=/Volumes/Photos'` to map a root shown in the report, or repeat `--presets PATH` for each custom preset folder. Supply these paths explicitly when resuming or refreshing.

```sh
kehpt project migrate "/path/Library.lrcat" "/path/New project"
kehpt project migrate "/path/Library.lrcat" "/path/New project" --write --expect PLAN_VALUE
kehpt project open "/path/New project"
```

For a later check, add `--refresh` to both migration commands. For an interrupted copy use `--resume` instead. Check `alreadyVerified` for the number of matching originals in the destination and `resumeIssues` for changes that prevent resuming. For either operation, inspect `changes.newOriginals`, `changes.additions`, `changes.updates` and `changes.copies` for the remaining work. The review token applies only to the chosen operation and the reviewed files. Pass it with `--write --expect PLAN_VALUE` to reject stale approvals. The migration result includes the full `missing` array. For newly written projects, use `project.missingCount` in the `open` response. The inline `project.missing` list is omitted above 256 unavailable paths. A failed or paused copy can leave verified files in the destination. Keep the source until the report is complete and the results have been checked.

## Linear colour checks on Linux

The source build rendered 300-pixel previews for the [ten public RAW samples](release-checklist.md#mixed-camera-and-pairing-trials) using the Linux LibRaw library from RC 8. Each preview used +0.5 EV, Warmth 15, Tint −5 and Roll-off 40. All ten source hashes stayed unchanged.

A separate check used the system LibRaw library and NASA image ISS030-E-122639. After sampling a grey point, changing Warmth and Roll-off and reopening the folder, the 1,600-pixel preview and the 4,284 × 2,844 JPEG resized to match had a normalized root mean square error of 0.0121. This measures consistency on one image. Camera accuracy still needs calibrated reference shots.

The native clipping check used those same ten public RAW files with +1 EV, Warmth 15, Tint −5 and Roll-off 0. All ten rendered at a maximum edge of 1,600 pixels and kept their original checksums. For three files we also counted pixels with at least one channel at 0 or 255 across the full uncompressed render.

| Sample | Fit at 0 | Full size at 0 | Fit at 255 | Full size at 255 |
| --- | ---: | ---: | ---: | ---: |
| Canon CR2 | 1.90% | 2.18% | 2.07% | 2.07% |
| Nikon NEF | 1.70% | 11.59% | 0.13% | 0.13% |
| Pentax DNG | 0.00% | 0.00% | 16.12% | 16.13% |

The synthetic check uses an unprofiled 16-bit sRGB TIFF with grey and individual channel ramps. At −2, 0 and +2 EV, Fit and 1:1 agree on each uniform patch. The test allows one 8-bit level of rounding against a separate sRGB calculation. Run `cargo test --locked -p kehpt --test portable linear_ramps` to repeat it.

Run `cargo test --locked -p kehpt --test portable linear_colour` to check the 16-bit grey patch, preview cache recovery, single export, proof JPEG and changed favourite detection without downloading any photographs.
