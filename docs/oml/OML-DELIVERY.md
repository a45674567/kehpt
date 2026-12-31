# Client collections and workspace permissions

A studio can share a cut and two stills in one review link. The client sees the studio name, a short brief and the details the operator selected. They can watch the cut, search the shared details and decide on each item separately. An operator can later restrict a folder across invitations without rebuilding the package.

## Try the local collection

Start the [Studio demo](../../services/studio/README.md) and open the temporary **@client** link. The demo uses synthetic footage and the example name Field Studio. Search for `opening`, select the frame and inspect its title, credit and stage. Clear the search to see all three thumbnails. The search filters the thumbnail strip. Use the selector or Previous and Next to move through the whole permitted collection.

The client can save the video proxy. The demo withholds original downloads, attachments and the private estimate. For the separate two-person exercise, use the **@director** and **@editor** links in different browser profiles. All three links are local to the machine running the demo.

## Set up your own invitation

Use the [Studio shell helper](../../services/studio/README.md#keep-a-project) with a private vault and an indexed revision. The following example uses the bundled timing project after annotation. Get the project and revision IDs from `studio history`. Obtain the file ID using `studio search "$REV"`.

```sh
studio share-fields "$REV" "$FILE" --fields custom.project width height
```

Inspect the values and sources. If they are suitable for sharing, use the returned plan token as `TOKEN`. Confirming replaces the existing approval for that file. Review any other local shared views that use it.

```sh
studio share-fields "$REV" "$FILE" --fields custom.project width height --expect "$TOKEN"
studio invite "$REV" --files "$FILE" --role approver --password --hours 2 \
  --title "Field Studio" --theme indigo --message "Please check the timing of the cut." \
  --metadata custom.project width --proxy
studio serve
```

The service listens on loopback. Open the invitation fragment as described in the [Studio guide](../../services/studio/README.md#keep-a-project). Keep the password separate. The title, generated initials and brief appear after access succeeds. Available themes are `teal`, `indigo` and `clay`. The brief is plain text shared across the entire invitation. Avoid references to restricted items in the brief or in public feedback.

- **Metadata needs two choices.** Approve the values for each item, then name the fields permitted on this invitation. Every requested field must already be approved on every selected item. In the example, height remains out of the client view. Without `--metadata`, clients get neutral item numbers. With `meta.title`, that value becomes the item label.
- **Approvals expire on change.** Studio checks the value and source again when serving the collection. Clearing or replacing the approval makes the earlier invitation lose those fields, even when the exact same values are approved again. Issue a new invitation to expose the newly approved values.
- **Downloads are independent.** `--proxy`, `--original` and `--attachments` are separate permissions. Anyone who can play a preview can record its bytes. The metadata settings filter catalogue details only. Original and attached files may carry embedded location, author and camera information. Check those files before sharing.
- **Roles still apply.** A viewer can read visible comments, a reviewer can comment and an approver can decide. Staff can also read and create internal threads. The [feedback guide](OML-FEEDBACK.md) describes mention routing and attachment limits.

## Restrict existing links

A logical drive groups projects inside a single Studio workspace. It moves no bytes and mounts no filesystem. Each project can belong to one drive. A drive rule covers all its member projects and their revisions. A project rule follows that project even when its drive changes.

Choose only the rules needed for your workspace. The commands below illustrate independent restrictions. Each denial returns an ID for later removal.

```sh
studio policy assign Campaigns "$PROJECT"
studio policy drives
studio policy deny original --guests
studio policy deny proxy --drive Campaigns
studio policy deny metadata --project "$PROJECT" --file "$FILE"
studio policy deny attachments --project "$PROJECT" --folder data
studio policy explain "$REV" "$FILE"
studio policy list
studio audit
```

| Scope | Matching rule |
|---|---|
| Workspace | Omit the drive and project to cover all review invitations in this vault. |
| Logical drive | Use `--drive NAME`. Assign projects with `policy assign NAME PROJECT`. Drive names are case-sensitive. |
| Project | Use `--project PROJECT`. Includes all historical and future revisions of that project. |
| Folder | Add `--folder data/Proof` to a project rule. Match exact package path components, including descendants. A sibling named `data/Proofs` stays outside it. The folder must exist in a stored revision when creating the rule. |
| File | Add `--file FILE` to a project rule. Matches that file ID within the project. A replacement with a new ID needs its own rule or an enclosing folder rule. |
| Audience | Omit the audience for everyone. Use `--guests` for any invitation without a named account, including staff links. Use `--account SUBJECT` for one registered subject. An inbox handle alone does not establish an account. |

A rule blocks one of `view`, `original`, `proxy`, `metadata` or `attachments`. All applicable denials accumulate. **A view denial hides the item** from the collection, previews, references, downloads, feedback, mentions and shared search. When no item remains, login and collection access are blocked. A comparison cannot bypass a restriction on its reference. Losing one reference never changes another reference's URL.

Use `policy explain REV FILE` to inspect guest restrictions or append `--account SUBJECT` for a named account. The output describes matching restrictions. Actual access also requires a valid, enabled invitation, an active session and the required role or grant.

To lift a rule, use `studio policy remove "$RULE_ID"`. To move a project, first verify its current drive, then use `studio policy unassign Campaigns "$PROJECT"` and assign the new drive. Unassigning immediately removes inherited drive restrictions. Disable sensitive invitations before moving projects. Rules on an empty drive remain in place if its name is reused.

**Changes affect subsequent server requests.** Choose Refresh in the page to rebuild the visible collection. Restricting an item cannot recall data already displayed, cached in memory, downloaded or in transit. Removing a rule can restore access on an existing session. To invalidate sessions explicitly, use `studio access grant "$GRANT_ID" disable`. Re-enabling that invitation requires a new login.

## Application integration and limits

`GET /collection` returns the permitted items, theme and brief. Each item contains `metadata` and effective flags for `original`, `proxy` and `attachments`. Legacy top-level flags are true only if all returned items allow that operation. Pair each reference revision with its corresponding `referenceSlots` value when requesting a preview. Do not infer the URL slot from its list position. `GET /collection?q=opening` matches visible item labels and approved values only. The browser filters the already delivered collection locally.

Policies apply to the loopback review service. Trusted operator commands, the source filesystem, local CSV exports and full-revision handovers remain separate. Drive memberships and restrictions are included in private backups. Invitations and sessions are excluded. The policy database and branding stay outside the independent Open Media List 0.5 format.

[Service tests](../../services/studio/test_delivery.py) cover overlapping restrictions, drive changes, backup, separate downloads, metadata approval, expiry and revocation. The [browser test](../../services/studio/test_browser.py) exercises live permission changes, keyboard navigation, dark mode, high contrast and enlarged text. Hosted tenant isolation, real client pilots and independent security review remain open.
