# Open Media List in Rust

This command reads, validates and plans lists offline. It writes 0.5 snapshots. It accepts exact 0.3, 0.4 and 0.5 frames and checks each original seal before decoding the records.

## Build and test

Run in this directory with stable Rust and Cargo. The tested compiler was rustc 1.100.1 on x86-64 Linux. The first command needs access to the locked dependencies unless they are already cached. Subsequent builds and tests work offline with that cache.

```sh
cargo fetch --locked
cargo build --release --locked --offline
cargo test --release --locked --offline
```

By default the executable is `target/release/oml-rust`. Setting `CARGO_TARGET_DIR` moves the build tree outside the kit. Tests use the adjacent `../conformance` directory. They compare every valid plan against the published JSON, check rejection of invalid cases and reparse every rewritten record set. They also exercise source hashing, exclusive output creation and strict value checks.

## Use

```sh
target/release/oml-rust plan ../conformance/valid/cut.ml data/cut.txt
target/release/oml-rust plan ../conformance/valid/whole.ml
target/release/oml-rust rewrite ../conformance/valid/legacy.ml upgraded.ml
target/release/oml-rust create clip.bin inventory.ml
```

The last example requires your own regular file named `clip.bin`. Supply new output names on each run.

- **plan** selects all files or one case-sensitive recovery path and follows only requirements. JSON on standard output gives sorted file IDs, exact decimal byte totals, sorted unresolved labels and incomplete edits in path order. The summary includes each exact Unicode string once. Rewriting keeps each declaration on its original file. Exit 0 indicates complete declarations within the selection. Exit 2 indicates a valid selection with gaps.
- **rewrite** sorts records by ID and fields by key and value. It keeps identities, revision history, extension strings and all other values. A list with a package copy must remain in the same directory. No media are moved. Success returns 0 even for partial declarations.
- **create** streams a regular file through SHA-256 and makes a new one-file project with random v4 identities. The external store alias is `shelf`, the key is the portable basename, and the path is `data/` followed by that basename. The role is `original`, the type is `application/octet-stream` and the project grants no rights. Choose an input with a portable basename. The command records no store mapping and creates no media copy.

Both writers validate the serialized records before exclusive creation and compare the resulting bytes on disk. An error returns 1 with a diagnostic on standard error. A write or readback failure can leave a failed new output. Use stable, trusted local directories and files that will stay unchanged during the operation.

## Scope and implementation

The parser, schema checks, graph validation, selection and serializer were written independently from the draft specification, wire reference and published cases. No other Open Media List implementation was consulted or invoked. General-purpose Rust crates supply SHA-256, UUIDs, dates and JSON. The executable uses no repository software or network services.

Lists are limited to 32 MiB and must fit in memory with the decoded records and indexes. Oversized inputs produce a limit diagnostic without a validity claim. Cycle checking and planning use iterative traversals. Unsigned 128-bit totals suffice even if each file in a list of this size has the maximum 64-bit length. Plan and rewrite never open declared media keys. They use package declarations for counting and preserve external versions as metadata. This tool performs no retrieval, copy verification, discovery, reference audit or playback test. A complete plan alone says nothing about availability.

## Embed the reader

The package now builds both a library and a thin command. Add `oml-rust` as a local path dependency on this directory. There is no crates.io release. Supply already authorized bytes and keep them alive while using the borrowed graph.

```rust
use oml_rust::{List, ListError};

fn inspect(bytes: &[u8]) -> Result<String, ListError> {
    let list = List::decode(bytes)?;
    let plan = list.plan(None)?;
    Ok(plan.to_string())
}
```

Decode validates framing, seal, field rules and graph. Errors distinguish framing, structure and selection. `list.records()` exposes the validated records, `list.plan(Some("data/cut.otio"))` selects a closure and `list.encode()` writes 0.5 text. Cache the original bytes for byte-exact retention. Planning opens no files. The host performs recovery and decides which roots are trusted. Never execute a file based on its suffix.
