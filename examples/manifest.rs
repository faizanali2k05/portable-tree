#![forbid(unsafe_code)]

use portable_tree::{validate_manifest, Entry, Policy};

fn main() {
    let entries = [
        Entry::directory("docs"),
        Entry::file("docs/README.md"),
        Entry::file("Docs/intro.md"),
    ];
    let report = validate_manifest(&entries, &Policy::default());
    assert!(!report.is_valid());
    for issue in report.issues() {
        println!(
            "{:?}: {:?} / {:?}",
            issue.code, issue.path, issue.related_path
        );
    }
}
