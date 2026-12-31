# Comparing two revisions in Kehpt Studio

An editor sends a new cut for approval. The reviewer needs to see a previous cut without receiving the rest of that project. One invitation selects the files for review and lists which earlier or alternate previews can appear beside each file. Only the current item accepts feedback.

## Try the six-second example

Follow the [Studio installation instructions](../../services/studio/README.md). From the repository root, run the demo with its virtual environment active.

```sh
python services/studio/demo.py
```

1. Open the temporary @director link and choose **Open review**. Keep the invitation private.
2. Choose the numbered entry in **Compare**. The monochrome clip is current. The colour clip is the reference. On a narrow screen the reference appears below the current clip.
3. Play, change speed or seek on the current clip. Pause, choose **Use playhead** and post a comment. Select the timestamp on the comment to revisit that moment on both clips.
4. Choose **Agree** to record a reaction. An approver or staff member can **Resolve** and **Reopen** a top-level comment. Refresh to see other reviewers’ changes. The event history survives a reload.
5. Choose **Approve** or **Request changes** for the current item. Resolving a thread leaves the decision unchanged. A replacement starts without a decision. The @editor link in a separate browser profile lets you [test mentions and file exchange](OML-FEEDBACK.md). Stop the demo to discard its temporary workspace.

The demo creates a second sealed list and a new file ID from the included synthetic clip. Both revisions retain their own bytes. The demo needs FFmpeg with H.264 encoding, Python and the local Studio dependencies. It works without the native CLI or Git.

## Invite a reviewer to your own project

Use the [Studio shell helper](../../services/studio/README.md#keep-a-project) in a protected local workspace. Publish both complete packages. Get their revision IDs from `studio history` and file IDs from `studio search`. Substitute the four identifiers below. Check that you may share each preview, including its sound.

```sh
studio index "$OLD_REV"
studio index "$REV"
studio invite "$REV" --files "$FILE" --role approver --hours 2 --password \
  --compare "$FILE" "$OLD_REV" "$OLD_FILE"
studio serve
```

Repeat `--compare` for each additional reference. The three values are the selected current file ID, the reference revision and the reference file ID. An invitation accepts different revisions of the same project and matching media types. The operator selects each pair explicitly because filenames and file IDs can change. Studio does not check that two shots depict the same subject. Without a pair the comparison selector stays hidden.

- **Access.** A reference grants the video proxy or photo poster only. Its original, review history and unrelated files stay outside that grant. A muted player still receives the proxy audio track. A recipient can save any bytes already delivered. Disabling the invitation blocks further requests. An independently issued comparison invitation has its own lifetime.
- **Timing.** The two players use elapsed seconds from the beginning. The reference follows playback speed, seeks and pauses. The player attempts to correct drift above 80 ms on time updates. A shorter reference stops at its end. The player does not align different edit points, match source timecodes or guarantee frame lock.
- **Decisions.** The status shows the latest non-internal approval or change request for the current item. Each event records the revision, file ID, original digest and granting invitation. A new approval requires a verified current original and playable preview. On a verification failure, check the package with `studio verify "$REV"` and regenerate the index if needed. Earlier approvals remain historical records. Use `studio feedback "$REV" feedback.json` for the public history.
- **Threads.** Replies and reactions inherit their parent’s visibility. Only staff can read or add internal events. Private actions stay out of the public feedback export and notification queue. Thread actions record individual events. Agree is a reaction, with no vote count or approval power.
- **Restoring a version.** Use `studio compare "$OLD_REV" "$REV"` for the operator’s file comparison. Use `studio checkout "$OLD_REV" Recovered` to recover a copy. Only an authorized operator should run `studio choose "$OLD_REV" "$REV"` to make a previous revision current. This checks the expected head and retains both snapshots. Existing invitations remain pinned.

## Application integration

The session and collection responses include a `review` invitation ID. Pass it as the `review` query parameter on subsequent requests alongside the session cookie. The browser does this automatically. An old page fails closed when another tab has switched the active invitation. Use separate browser profiles for simultaneous accounts.

`GET /collection` returns the permitted reference revisions in each item's `references` array. Fetch `GET /reference/{currentFileId}/{zeroBasedSlot}` with the session cookie. The service selects the actual reference file from the stored grant, supports byte ranges and verifies the artifact. No endpoint accepts a guest-supplied reference path. Reference slots add no rights to the usual media and notes routes.

Post feedback to `/notes/{currentFileId}` with the existing event fields. For `reaction`, `resolve` or `reopen`, supply the comment ID in `parent` and match its visibility. Retrying the same event ID and payload is safe. A conflicting thread transition returns HTTP 409. A failed media integrity check on approval returns HTTP 412. Older single-revision invitations still work. This protocol is local to Studio. There is no change to the independent Open Media List 0.5 file format.

## Verification

[API tests](../../services/studio/test_compare.py) exercise two video revisions, three photo revisions, range requests, invalid pairings, scoped grants, changed media, private actions, restoration of access and stale browser tabs. The [Chromium test](../../services/studio/test_browser.py) uses the synthetic demo at 390, 800 and 1,280 pixels, including increased contrast, dark mode and 200% text at 800 pixels. It checks a 1.2-second seek, observes playback within 100 ms at 1.25× and checks a paused position within 20 ms. Those are sampled assertions on a short local clip. They do not establish a worst-case drift bound.
