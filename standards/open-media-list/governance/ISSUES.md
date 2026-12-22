# Issue and objection register

**Initial review questions.** These entries were identified during drafting. No external objections or decisions have been recorded. The proposed owners below are offices to fill.

| ID | Question and impact | Proposed owner | Closure evidence | Status |
|---|---|---|---|---|
| GOV-01 | Who may decide, accept contributions and receive confidential findings? | Editor | Accepted charter, role holders, conflict disclosures, approved channels and tested succession plan | Open |
| FMT-01 | Which durable identifier and extension namespace can survive a change of steward? Older vocabulary URLs cannot silently identify the new format. | Editor and custodian | Recorded ownership, allocation and migration rules, offline test and transfer exercise. Document which prior identifiers remain historical. | Open |
| FMT-02 | OCaml source files already use `.ml`. An extension-only handler could misidentify source or displace an editor. | Project maintainer | Review naming and association policy. Test a genuine list, an OCaml file and a misleading suffix. Check the exact first line before parsing and require full validation. Avoid automatic association changes. | Open |
| FMT-03 | Which earlier data can migrate to the standalone draft? | Editor and external maintainer | Link each technical decision to the controlling rule and positive and negative examples. Test old and mixed versions. Disclose unsupported conversions and losses. | Open |
| LEG-01 | Is redistribution and independent implementation authorised? | Both maintainers | Complete the [rights review](CHARTER.md) for the exact bundle and retain written evidence | Open |
| PIL-01 | Can outside teams reproduce recovery independently? | Pilot lead | Record one independent maintainer’s commitment, three permitted pilots and their actual outcomes separately | Open |

## Record a decision or objection

Copy this block for each entry. Preserve earlier entries when the disposition changes. Public summaries must exclude contact details, private reports and client data.

- ID, date, affected version, issue or decision link
- Contributor alias, review owner, declared interests and recusals
- Objection, concrete impact, proposed remedy and alternatives
- Relevant clause, passing example, failing example and evidence reference
- Disposition and rationale, remaining dissent, release impact
- Reviewers, written approval references and dates, or next action if open

A new objection reopens the affected issue when evidence challenges the earlier outcome. Mark deferred work explicitly. Deferring a release blocker leaves the release blocked.
