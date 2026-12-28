#![forbid(unsafe_code)]

mod common;

use std::fs;
use std::io::ErrorKind;

use portable_tree::{scan_directory, validate_manifest, Entry, Policy};

#[test]
fn scans_nested_and_empty_directories_like_manifest_entries() {
    let temp = common::TempDir::new();
    let root = temp.path();
    let policy = Policy::default();
    assert_eq!(scan_directory(root, &policy).unwrap().checked_entries(), 0);
    fs::create_dir(root.join("empty")).unwrap();
    fs::create_dir_all(root.join("docs/reference")).unwrap();
    fs::write(root.join("docs/reference/readme.md"), "").unwrap();
    let expected = validate_manifest(
        &[
            Entry::directory("empty"),
            Entry::directory("docs"),
            Entry::directory("docs/reference"),
            Entry::file("docs/reference/readme.md"),
        ],
        &policy,
    );
    assert!(expected.is_valid());
    assert_eq!(scan_directory(root, &policy).unwrap(), expected);
    assert_eq!(expected.checked_entries(), 4);
}

#[test]
fn returns_io_errors_for_wrong_roots() {
    let temp = common::TempDir::new();
    let file = temp.path().join("regular.txt");
    fs::write(&file, "").unwrap();
    for (path, kind) in [
        (file, ErrorKind::InvalidInput),
        (temp.path().join("missing"), ErrorKind::NotFound),
    ] {
        assert_eq!(
            scan_directory(path, &Policy::default()).unwrap_err().kind(),
            kind
        );
    }
}

#[cfg(unix)]
#[test]
fn reports_links_and_special_files_without_descending() {
    use std::os::unix::{fs::symlink, net::UnixListener};
    use std::path::Path;

    use portable_tree::IssueCode;

    // Unix socket paths have a smaller length limit than ordinary filenames.
    let temp = common::TempDir::new_in(Path::new("/tmp"));
    let root = temp.path().join("root");
    let outside = temp.path().join("outside");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("external"), "").unwrap();
    symlink(&outside, root.join("link")).unwrap();
    symlink("missing", root.join("dangling")).unwrap();
    let _socket = UnixListener::bind(root.join("socket")).unwrap();
    let report = scan_directory(&root, &Policy::default()).unwrap();
    assert_eq!(report.checked_entries(), 3);
    assert_eq!(report.issues().len(), 3);
    assert!(report
        .issues()
        .iter()
        .all(|i| i.code == IssueCode::UnsupportedEntryKind));

    let linked_root = temp.path().join("linked-root");
    symlink(&root, &linked_root).unwrap();
    assert_eq!(
        scan_directory(linked_root.join(""), &Policy::default())
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );
}

#[cfg(target_os = "linux")]
#[test]
fn reports_non_utf8_names_without_descending() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    use portable_tree::IssueCode;

    let temp = common::TempDir::new();
    let invalid_dir = temp.path().join(OsString::from_vec(vec![b'x', 0xff]));
    fs::create_dir(&invalid_dir).unwrap();
    fs::write(invalid_dir.join("not-visited"), "").unwrap();
    let report = scan_directory(temp.path(), &Policy::default()).unwrap();
    assert_eq!(report.checked_entries(), 1);
    assert_eq!(report.issues().len(), 1);
    assert_eq!(report.issues()[0].code, IssueCode::NonUtf8Name);
    assert_eq!(report.issues()[0].component, Some(0));
}
