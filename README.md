# portable-tree

[![CI](https://github.com/faizanali2k05/portable-tree/actions/workflows/ci.yml/badge.svg)](https://github.com/faizanali2k05/portable-tree/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)

Find paths that may fail or collide when a tree moves between operating systems.
Validate a local directory, a directory manifest, or archive entry names using
the same library and policy. The CLI supports human-readable output and
versioned JSON for CI.

## CLI

Install from a checkout with `cargo install --path . --locked`.

```sh
portable-tree scan ./dist
portable-tree --json path assets/COM1.txt
portable-tree --json manifest tree.json
portable-tree --json --policy policy.json archive archive-names.json
```

A manifest is a JSON array of objects with `path` and `kind` fields.

```json
[
  {"path": "docs", "kind": "directory"},
  {"path": "docs/README.md", "kind": "file"},
  {"path": "Docs/notes.md", "kind": "file"}
]
```

This manifest reports a case collision between `Docs` and `docs`. Parent paths
are checked even when the manifest has no explicit directory entries. Supported
kinds are `file` and `directory`. Declare `symlink`, `hardlink`, or `other`
to have those entries reported as unsupported.

For `archive`, pass a JSON array of raw UTF-8 entry names. A final slash
denotes a directory. Use `manifest` when the archive format represents entry
types separately. Both commands accept `-` for standard input.

| Exit code | Meaning |
| --- | --- |
| `0` | Validation completed with zero findings |
| `1` | Validation completed with findings |
| `2` | Invalid usage or policy, malformed input, or an I/O failure |

JSON reports include `schema_version` (currently `1`), `valid`,
`checked_entries`, and `issues`. Each issue has a stable snake-case `code`,
a `path`, a human-readable `message`, and, where applicable, a zero-based
`component` index and a `related_path`. The report count includes supplied
entries and excludes implicit directories. Validation paths are reported on
stdout. Usage and I/O errors go to stderr.

## Rust API

```rust
use portable_tree::{validate_manifest, Entry, IssueCode, Policy};

let entries = [
    Entry::file("docs/README.md"),
    Entry::file("Docs/notes.md"),
];
let report = validate_manifest(&entries, &Policy::default());

assert!(!report.is_valid());
assert_eq!(report.issues()[0].code, IssueCode::CaseCollision);
assert_eq!(report.issues()[0].related_path.as_deref(), Some("Docs"));
```

The API also provides `validate_path`, `validate_archive_paths`, and
`scan_directory`. Run `cargo run --example manifest` for a runnable example.
Use `default-features = false` for the library without CLI or serialization
dependencies. Enable `serde` to serialize reports and read or write JSON
policies and manifests through your own serializer.

## Policies

The default rejects Windows device names (including extensions and superscript
digits), disallowed characters, leading or trailing ASCII spaces, and trailing
dots. It compares sibling names using Unicode canonical caseless matching.
A collision may be classified as case-only, normalization-only, or a
combination of the two. A standalone decomposed name is valid unless another
name conflicts with it. Conflicts are reported once per distinct alias against
a deterministic representative, including at implicit directory prefixes.
Duplicate declarations and file/directory conflicts are reported independently.

| Policy field | Default |
| --- | --- |
| `windows_names` | `true` |
| `case_sensitivity` | `"unicode_fold"` |
| `normalization` | `"nfc"` |
| `max_component_bytes` | `255` UTF-8 bytes |
| `max_component_utf16_units` | `255` UTF-16 units |
| `max_path_bytes` | `null` |
| `max_path_utf16_units` | `null` |

Policy JSON may omit fields to inherit defaults. Set a limit to `null` to
disable it, use `"sensitive"` to retain case distinctions, or `"none"` to
retain canonical spelling distinctions. The following policy retains case
distinctions and sets a 200-unit UTF-16 path budget.

```json
{"case_sensitivity":"sensitive","max_path_utf16_units":200}
```

All policies require relative, slash-delimited paths with nonempty
components and reject NUL, backslashes, rooted and drive-prefixed paths,
and `.` and `..` components. The optional total path budget counts only the
relative name, including separators, and excludes a final directory marker.

## Scope and limitations

- Case folding and normalization model Unicode portability rather than any one
  filesystem's exact lookup algorithm. Results can differ from NTFS, APFS, or a
  particular mount. Compatibility characters, confusables, and legacy short
  names can require additional checks.
- Archive validation operates on the names and kinds supplied by an archive
  reader. Extraction needs its own destination containment, link handling,
  overwrite policy, and resource limits.
- Directory scans are read-only and intended for quiescent trees. They reject
  links and Windows reparse points encountered during traversal and skip
  descendants of non-UTF-8 names. Filesystem changes during a scan can race path
  lookups. Existing regular files with multiple hard links are treated as files.
- The validator indexes the supplied entries in memory. End-to-end limits on
  untrusted manifest size and archive parsing belong at the calling boundary.

## Related tools

- `relative-path` provides portable UTF-8 path types and path operations.
  `portable-tree` audits whether a collection of names can coexist under a
  portability policy. [relative-path documentation](https://docs.rs/relative-path/latest/relative_path/)
- `safename` validates and sanitizes individual filenames and path components.
  `portable-tree` surfaces tree conflicts without rewriting the input.
  [safename documentation](https://docs.rs/safename/latest/safename/)
- `pakt-spec` validates path namespaces in the PAKT archive format, and
  `zipship-audit` audits ZIP artifacts directly. `portable-tree` takes entries
  from any archive reader and applies the same policy to manifests and live
  trees. [PAKT name policy](https://docs.rs/pakt-spec/latest/pakt_spec/name_policy/) ·
  [zipship-audit](https://github.com/KanadeK/zipship-audit)

## Development

Minimum supported Rust is **1.85**. CI tests Linux, Windows, macOS, and the MSRV.
The benchmark covers a large shared-directory manifest and a multilingual
manifest with collisions.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-features
cargo test --locked --no-default-features
RUSTDOCFLAGS="-D warnings" cargo doc --locked --all-features --no-deps
cargo bench --locked --bench manifest
cargo deny --locked --all-features check advisories
cargo package --locked
```

## License

Licensed under either [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at
your option.
