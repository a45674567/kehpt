# Open Media List · Proposed charter

**v0.5 review copy · Unadopted.** All offices are vacant. No partner, consent, grant, public issue channel or publication is implied. This draft gives reviewers a starting point for roadmap items 01–03.

## Purpose

A recipient should be able to identify and verify the media a project needs without the sender’s catalogue or a compulsory service. The core is vendor-neutral. Storage, billing, editing software and account systems stay outside this charter.

The working format is a standalone UTF-8 `.ml` file. Its first line is `Open Media List 0.5` followed by LF. This replaces the earlier roadmap’s assumption that each new list is an RO-Crate. Neither RO-Crate nor JSON is required. The specification controls technical behaviour. The [register](ISSUES.md) tracks publication decisions and compatibility risks. The [pilot brief](PILOT.md) covers recruitment, permissions and handover evidence.

## Proposed offices

| Office | Responsibility | Status |
|---|---|---|
| Specification editor | Maintain the text, issue register and explicit decision record | Vacant |
| Project maintainer | Maintain the reference implementation and co-approve releases | Vacant |
| External maintainer | Independently ship a reader and exporter and co-approve releases | Vacant |
| Test and pilot lead | Obtain permissions, compare implementations and record failures | Vacant |
| Backup custodian | Preserve releases, verify access recovery and coordinate succession | Vacant |

At adoption, record each person’s acceptance, affiliation, duties, term and conflicts. The founding team may combine duties. Keep the external seat independent and the backup custodian distinct from the primary access holder. Each maintainer has one vote regardless of other roles. Funding confers no approval right.

## Contributions and decisions

1. **Submit.** Once an authorised issue channel exists, accept proposals there or in an accessible text document. Give the affected version, problem, proposed wording, one passing and one failing example, compatibility impact, source and permission to contribute. Use synthetic examples. Route sensitive findings privately through a designated steward once appointed.
2. **Review.** The editor assigns an ID, names the reviewer and records alternatives. A contributor discloses relevant employer, vendor or financial interests. Anyone with a material conflict abstains from approval. Record an accepted independent replacement or leave the decision pending.
3. **Resolve.** Log each objection with its basis, proposed remedy and disposition. Preserve dissent. Invite reconsideration with new evidence and obtain a fresh reviewer for disputes. Silence never constitutes consent. A disagreement affecting recovery, safety, rights or interoperability blocks release until both maintainers record a resolution and the relevant checks pass.
4. **Approve.** Both maintainers approve substantive rule changes and the same release digest in writing. The editor may log a wording correction alone when behaviour is unchanged. Allow at least 30 days for public candidate review. A behavioural change restarts the review. Archive the reviewed text, change record, evidence, approvals and known limits together.

## Rights review before distribution

Every item below is **open**. Record owner, exact material and version, proposed terms, evidence reference, qualified reviewer, decision and date. Withhold uncleared material.

- [ ] Verify text, grammar, examples and diagrams can be copied, adapted and redistributed. Identify third-party quotations and required notices.
- [ ] Review implementation and contribution terms, including employer authority, relevant patent disclosures and royalty-free independent implementation.
- [ ] Inventory code, dependencies, bundled binaries and fonts. Check compatibility, notices and source obligations separately.
- [ ] Verify sample media, likenesses, music, metadata and test evidence have appropriate permissions. Permission for a private trial does not confer redistribution rights.
- [ ] Review the name, identifier custody and file association risks in the register. Obtain explicit publication approval for the final bundle.

These proposed checks grant no licence, appointment or publication authority.

## Continuity

Before release, inventory repositories, identifiers, channel ownership, release archives and recovery contacts in a restricted record. Test restoration with the backup custodian. Keep secrets out of this kit. When a steward leaves, transfer control, revoke obsolete access and record the handover. Remaining unconflicted officers propose a successor for recorded community review and written acceptance. If either approval seat remains vacant, preserve existing versions and pause new releases.
