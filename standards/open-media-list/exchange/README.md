# Two-way exchange from independent source code

Separate coding agents working with fresh contexts implemented the [C++20](../cpp/README.md) and [Rust](../rust/README.md) commands from the written rules and public conformance data. Each implemented the parser, field checks, graph traversal and serializer. No shared parser, resolver or catalogue was supplied. They share a project, workspace, task description and model family. This is internal engineering evidence. The roadmap's independent outside organisation is still needed.

A third agent authored [ten holdout fixtures](holdout/README.md) from written rules without consulting implementations or the public corpus. The exchange harness operates the programs as separate processes with an empty executable search path. It uses a byte-level record comparison after ignoring record and field ordering. Every key, value, ID and extension must survive, including significant spaces, combining marks and embedded Unicode line separators. The input files, binary SHA-256 values, outputs and reports are retained in [evidence](evidence/results.json). The kit ships source code. Compiler and library changes can alter executable hashes.

## What we learned

The first 83 public cases and 10 previously unseen cases agreed across Python, Node.js, Rust and C++. Review of the written rules raised two further questions. A new two-file case showed that both compiled readers reported a repeated gap twice while the earlier readers reported it once. Section 4.2 now defines a distinct-label summary while preserving both declarations. A second case confirmed that a case-folded file/directory prefix collision is invalid under section 6.1. Both cases are now public regression tests. They are separate from the ten holdouts.

The final run exercised 85 public cases and 10 holdouts. Of 95 inputs, 20 were valid and 75 were rejected. Valid partial and uncertain plans must exit 2. Both compiled writers must refuse invalid input without producing a new file. The 20 accepted cases were rewritten and read in both directions, for 40 routes. Each route included a return rewrite and another read. Unknown extensions survived. Tests compare all eight plan fields between the four readers. For the holdouts the answer key fixes a subset of these fields and the harness checks four-way agreement on the rest.

In a separate authoring check each compiled writer created two new external lists from a PNG and a WAV. The peer read and rewrote each one. Python recovered the original bytes from each returned list. This exercises fresh creation for one file at a time. Multi-file exchange uses validated rewrites. The compiled tools do not themselves retrieve or decode media.

## Reproduce from the kit root

Use Python 3.10+, Node 18+, a Linux C++20 toolchain with libcrypto, and Rust with the locked crates. Run in a trusted workspace with a fresh output name.

```sh
build=$(mktemp -d)
g++ -std=c++20 -O2 -Wall -Wextra -Wpedantic cpp/oml.cpp -lcrypto -o "$build/oml-cpp"
cargo build --manifest-path rust/Cargo.toml --target-dir "$build" --release --locked
python3 -B -S exchange/run.py "$build/oml-cpp" "$build/release/oml-rust" new-results
```

The first Rust build may need registry access. Use `--offline` with a populated Cargo cache. The programs need no repository commands at runtime. Fresh UUIDs and times vary on creation. Compare the selections, payload hashes and preservation results rather than expecting identical generated identities. See [tool versions](versions.txt). The archived exchange manifests with package references are parser fixtures only. They are not redistributions of a media package.
