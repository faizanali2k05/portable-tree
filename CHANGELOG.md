# Changelog

## 0.1.0

- Add policy-driven path validation for directory trees, typed manifests, and
  archive entry names.
- Detect Unicode case and canonical normalization collisions, including implicit
  directory aliases, duplicate entries, and file/directory conflicts.
- Check Windows device names, invalid characters, relative path syntax, and
  configurable UTF-8 and UTF-16 length limits.
- Add read-only directory scans and a CLI with text and versioned JSON reports.
- Include a multilingual benchmark, cross-platform tests, and Rust 1.85 CI.
