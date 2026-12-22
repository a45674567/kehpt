# Native Open Media List 0.5 for Node.js

Run with Node.js 18+ from the project root. These tools use the Node standard library. They require no Git repository, external executables or network access.

```sh
node node/create.mjs clip.mov one.ml
node node/read.mjs one.ml data/clip.mov
node --test node/wire.test.mjs
node node/conformance.mjs
```

The writer creates a fresh 0.5 project for a single external original. It streams the source through SHA-256 and records the portable basename as the key within `shelf`. Map that alias separately to the authorised source directory. The MIME type defaults to `application/octet-stream`. The writer copies no media, grants no rights and requires a new output path.

The reader accepts the exact 0.3, 0.4 and 0.5 headers. All three use the same field rules. It checks framing, the seal, fields and intrinsic graph constraints. Supply a prevalidated list for planning. The reader never opens media or executes content. It cannot establish editorial scope, authorship, availability, presence of embedded files or byte integrity of any media. The seal only detects changes to the list.

Omit the path to include every file. For a single selection, give the exact portable path. Only `requires` expands the selection. Totals are decimal strings. Exit 0 means no declared gaps, 2 means incomplete edits or unresolved labels, and 1 indicates an error. The manifest limit is 16 MiB and 250,000 lines before the seal. Use stable local directories protected from concurrent changes.

## Testing

The standalone tests run the reader and writer with no executable search path. They check strict version recognition, identical plans for both versions, exact totals, exclusions, invalid lists and safe output creation.

The conformance runner executes the reader on `conformance/cases.json` fixtures. It prints a JSON report with pass and failure counts and one result per case. For each valid list it compares the exit status and every plan field. It compares selected IDs and unresolved labels without assuming an order. For invalid lists it checks both CLI failure and independent rejection by the parser before selection. The runner exits 1 if a case fails or fixtures cannot be read.
