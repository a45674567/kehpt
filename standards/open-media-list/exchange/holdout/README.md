# Independent reading and planning cases

An agent designed these examples from SPECIFICATION.md and docs/WIRE.md without consulting implementations or existing fixtures. The available texts still bore the 0.4 label at design time. The requested 0.5 framing changed the header and seal while retaining the grammar. This exercise tests interpretation within one team. It provides no evidence of third-party adoption.

Read each .ml as raw bytes. In holdout.json, select is a convenience path to resolve to a file ID, or null for every file. Expected selections are sorted ID lists. Counts are decimal strings. The media and their copy observations are synthetic declarations. No file availability or byte verification follows from these plans.

| Case | Expected result and reasoning |
| --- | --- |
| slate | Valid. Edit v needs w and x. Both need y, which is also an alternative on v. Count y once. Exclude z, an inactive alternative and lineage source. Only w has a package copy. The repeated extension key occurs on different records. Preserve spaces, the decomposed accent and U+2028. Events precede their copy in the stream and include conflicting evidence at or before publication. |
| rushes | Invalid. The requirement z to w closes a cycle with lineage w to z, even though the requested plan would skip z. |
| cafe | Invalid. The seal was calculated after NFC normalization of the body. The received bytes differ. |
| registry | Valid. Three distinct IDs each count the maximum unsigned 64-bit size. Only b has a package copy. The common locator has consistent SHA-512 values where supplied. The zero-byte document has a different object version. |
| registry2 | Invalid. The first and third declarations for one locator disagree on SHA-512. An intervening omission cannot erase the first claim. |
| montage | Valid but incomplete. The complete outer edit needs a partial edit. Report its title-font gap. The translation gap belongs to a file outside the selection. |
| roughcut | Valid but incomplete. The nested edit has unknown coverage and no labels. The unselected translation gap stays out of the result. |
| audio | Invalid. The external key includes a reserved LPT9 stem before the first dot, with mixed case. |
| sheet | Invalid. An extension value consists entirely of U+FEFF, U+205F and U+0085, which together count as blank. |
| notes | Invalid. Two distinct values for one extension key appear on a single record. |

## Points to clarify

- The planning rule calls for surfacing each partial or unknown edit. A Boolean and a list of unresolved strings alone cannot identify the uncertain edits. The expected fields here test the Boolean and labels only.
- The text leaves the ordering of results and the treatment of identical unresolved labels on different files open. These cases avoid duplicate labels across selected files.
- The portable path rule specifies ASCII folding for equality but does not explicitly say whether the file versus directory prefix comparison also folds case. No verdict here depends on that distinction.
