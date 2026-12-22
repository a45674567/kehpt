## 1  What DataLad already covers

Use DataLad when collaborators need a history of how they produced a deliverable. Use git-annex to manage its media. A recipient who only needs the cut can work with a portable list and regular files.

### Evidence from DataLad 1.8.0

We ran the same synthetic cut on Linux with Git 2.56.1 and git-annex 10.20261215. DataLad saved nine annexed files and two plain lists. We explicitly selected SHA256E. The initial setup in this build used MD5E. A cold clone had both lists and zero annex payloads.

| Operation | Measured outcome |
|---|---|
| Disconnect the origin | Fetching the edit failed. Both lists still selected the same four representation IDs. |
| Request only the OTIO edit | DataLad fetched one file of 5,374 bytes. The saved edit referred to media still outside the clone. |
| Request the planned paths | DataLad added card B’s movie, its XML and the WAV. The four verified files totalled 114,265 bytes. Five other files stayed offline. |
| Record and replay a checksum command | A fresh clone fetched the four declared inputs. The resulting checksum file was identical. No new commit appeared because the output was unchanged. |

### What the result means

DataLad can preserve and replay an explicit selection. In this trial Open Media List supplied the paths. A curated tag or a script can also supply them. A team with a stable repository and a flat delivery set may need only git-annex tags, a saved checklist and DataLad history.

The useful test for a separate standard is a handover across different tools. Can a recipient identify the right take, inspect an unresolved edit and recover it without the sender’s repository? A successful run cannot establish that an exporter included every required input.

### Record evidence separately

A repeated verification may leave no Git commit. If every custody check matters, retain a separate dated receipt with the actual observed copy, agent and outcome. A cached object cannot establish the current state of its remote source.

Source material includes Halchenko et al. (2021), [DataLad, JOSS 6(63), 3262](https://doi.org/10.21105/joss.03262), the [DataLad 1.8.0](https://pypi.org/project/datalad/1.8.0/) command manuals and the bundled experiment in `datalad/check.py` and `datalad/results.json`.

<!-- page -->

## 2  Where each layer belongs

| Layer | Reuse | Keep in the media application |
|---|---|---|
| Git and git-annex | Versioned trees, content keys, selective transfer, copy policies, location logs and integrity scans. | Decide which take, sidecar and representation the edit requires. Keep distinct roles even if two paths share a content key. |
| DataLad | Dataset saves, clones, explicit input retrieval and recorded command replay. | Decide the active inputs and explain why a recipient needs each one. Audit the saved edit separately. |
| Open Media List | One portable inventory with roles, dependency links, coverage, recovery paths and observations. | Obtain authorised access, inspect the delivered media and confirm playback in a named editor. |

### Additional capabilities to evaluate

The DataLad manuals describe pinned subdatasets, publication to configured siblings and RIA stores that separate Git history from annex storage. These may help organise many productions. They were outside the local test. An installed dataset can have missing media. A stored subdataset commit tells you which revision to request.

[MetaLad](https://pypi.org/project/datalad-metalad/0.4.22/) offers metadata extraction and aggregation. [DataLad Catalog](https://pypi.org/project/datalad-catalog/1.1.1/) can build browser catalogues. [DataLad Container](https://pypi.org/project/datalad-container/1.2.8/) supports containerised workflows. Treat these as candidates for indexing and reproducibility. We reviewed their project descriptions without installing them.

### A production decision for v0.5

Compare DataLad with a tagged annex and checklist against the same dataset plus a portable list. Give an outside team a revised edit, reused audio and a changed sidecar policy. Count missing requirements, false successes, unnecessary bytes and time to a usable edit. Repeat after disconnecting the sender’s repositories. Any silent substitution should block acceptance.

Only replay trusted commands after inspection. The tested command wrote a SHA-256 receipt. DataLad uses MIT terms with component notices. [git-annex](https://git-annex.branchable.com/license/) is licensed as a whole under AGPL v3 or later. Review obligations for the intended distribution and service model.

Further sources include the installed manuals for `subdatasets`, `siblings`, `push` and `create-sibling-ria`, and the [DataLad Handbook](https://handbook.datalad.org/). The kit contains the full research and reproduction notes under `datalad/`.
