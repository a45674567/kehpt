# Sending feedback with a file and a mention

A director wants an editor to check colour at 1.7 seconds. The director attaches a reference image and mentions the editor. The editor opens the mention, jumps to the shot and replies. Studio can later export the approved revision, its public feedback and the reference image for offline review.

## Try the exchange locally

Follow the [Studio setup](../../services/studio/README.md) and run `python services/studio/demo.py`. The two temporary links have separate permissions. Keep them private.

1. Open the **@director** link in one browser profile and **@editor** in another. Choose **Open review** on each. Profiles keep their session cookies separate.
2. As the director, pause the current video, choose **Use playhead** and enter a comment. Open **Mention or attach a file**. Enter `@editor` in the handle field and choose a small PNG, JPEG or UTF-8 text file. Choose **Post**.
3. As the editor, choose **Refresh**. Expand **@editor · Mentions** and select the timestamp. Check the highlighted comment. Save its attachment with the download link. Choose **Reply** and mention `@director` to return feedback.
4. Refresh the director’s view to see the reply. [Compare revisions](OML-COMPARISON.md) and record a decision separately. Stop the demo to discard its temporary workspace.

**A mention does not make a comment private.** Everyone who can read the thread can read the text. Use the separate handle field for routing. Typing a handle in the body leaves it in the text, including any public export. Only staff can create or see internal threads.

## Configure access

Use the [Studio shell helper](../../services/studio/README.md#keep-a-project) with a published, indexed revision. Replace the identifiers. Each command prints a secret invitation.

```sh
studio invite "$REV" --files "$FILE" --role approver --handle director --attachments --hours 2
studio invite "$REV" --files "$FILE" --role reviewer --handle editor --attachments --hours 2
studio serve
```

| Option or action | Effect |
|---|---|
| `--handle editor` | Assigns one case-insensitive handle to this invitation for this revision. Use up to 32 ASCII letters, digits, underscores or hyphens, starting with a letter. A disabled or expired invitation retains its handle so new recipients cannot inherit its inbox. |
| Mention field | Routes one comment or reply to an active invitation for the same revision and file. The recipient must already have access to that thread. A reference preview alone is insufficient. An unavailable handle prevents the entire post. |
| **Refresh** | Fetches mentions and feedback. Inbox counts include previously opened items. No email, Slack or push notification is sent. |
| `--attachments` on an invitation | Enables downloads for visible threads on the selected files, including existing attachments. A commenting role can also add files. A viewer can only download. Existing invitations default to off. A mention alone never grants access to the file. |
| Disable or expire an invitation | Blocks new reads and mentions. Previously downloaded bytes remain with the recipient. Re-enabling a grant requires a new session. |

One comment or reply can include one file up to 2 MiB. The cumulative upload limit is 32 MiB per invitation. Use a simple filename with English letters, numbers, spaces, underscores or hyphens and one extension. The first character must be a letter or digit. The server checks size, file signatures or text encoding and SHA-256 integrity. It preserves the original bytes, including embedded metadata. Remove sensitive information before uploading. Files are served as downloads under generated names. There is no malware scanner. Use trusted files in this local pilot.

## Deliver and verify offline

A handover exports the **whole revision**. A recipient with only preview permission should not receive this package. By default, `handover` and `feedback` omit attachments and report the omitted count. To include public comment files, the operator must explicitly select them.

```sh
studio handover "$REV" Delivery --attachments
sha256sum Delivery/Receipt.json
```

Share the expected receipt digest separately through a trusted channel. On Linux the recipient can use a trusted copy of the [Rust checker](../RUST-PORT.md). It needs no vault, interpreter, Git repository, decoder or network.

```sh
./kehpt-verify-delivery Delivery --receipt-sha256 "$EXPECTED"
```

The independent reference checker uses Python 3.11 or newer.

```sh
python3 -B -S services/studio/verify_delivery.py Delivery --receipt-sha256 "$EXPECTED"
```

The checker reads the sealed `Package/Project.ml`, verifies the listed package bytes, checks `Feedback.json` against the receipt and matches each event to a file, revision and digest. It checks reply links, public visibility and the exact set of files in `Attachments/`. Each attachment path uses its event ID. The original name, size and digest are in the corresponding feedback event. A missing, changed, linked or extra file in that folder fails the check. The checker allows 64 MiB of feedback JSON.

Inspect `attachmentsOmitted` even on success. Without an independently supplied digest, success establishes internal consistency only. The receipt cannot prove authorship, editorial intent or that the sender included every required file.

A private workspace backup retains verified attachments, including internal files. It omits invitations, handles, routing records, sessions and outbound notifications. Protect the unencrypted backup. After restoration, reindex and issue fresh invitations. The old inbox does not transfer.

## Integrate another local client

These are optional Studio operations. They leave the Open Media List 0.5 file format unchanged. Use the [session and invitation controls](OML-COMPARISON.md#application-integration) for every request. Send `X-Kehpt: 1` on POST.

- `GET /collection` returns the current invitation’s own `handle` and `attachments` permission.
- `POST /notes/{fid}` accepts optional `mention` and `attachment` fields on a comment or reply. The latter contains a display name and standard base64 data. A comment, its file and the mention commit in one transaction. Retry the identical event ID and payload after a lost response. A changed payload under the same ID returns 409.
- `GET /mentions` returns only the current invitation’s visible event IDs, file IDs and start times. `GET /notes/{fid}` marks the recipient’s entries with `mentioned` and includes attachment metadata only where permission allows.
- `GET /attachments/{fid}/{eventId}` checks the active session, scope, visibility and stored digest before returning the original bytes. The external notification queue contains no attachment content, filenames or mention handles.

Example comment with a six-byte text file containing “Check” and a newline

```json
{
  "id": "df9b158fbdf843c7bd723da4b1318b53",
  "kind": "comment",
  "body": "Check the colour at this point.",
  "start_ms": 1700,
  "end_ms": 1700,
  "mention": "editor",
  "attachment": {"name": "grade.txt", "data": "Q2hlY2sK"}
}
```

See [service tests](../../services/studio/test_feedback.py) and the [two-profile browser exercise](../../services/studio/test_browser.py).
