#![forbid(unsafe_code)]

use portable_tree::{
    validate_archive_paths, validate_manifest, validate_path, CaseSensitivity, Entry, EntryKind,
    IssueCode, Normalization, Policy, Report,
};

fn check_path(path: &str) -> Report {
    validate_path(path, EntryKind::File, &Policy::default())
}

#[test]
fn rejects_host_independent_unsafe_shapes() {
    for (path, expected) in [
        ("", IssueCode::EmptyComponent),
        ("a//b", IssueCode::EmptyComponent),
        ("file/", IssueCode::EmptyComponent),
        ("/tmp/file", IssueCode::RootedPath),
        ("//server/share", IssueCode::RootedPath),
        ("\\\\?\\C:\\file", IssueCode::RootedPath),
        ("\\\\.\\NUL", IssueCode::RootedPath),
        ("\\relative", IssueCode::RootedPath),
        ("D:relative", IssueCode::RootedPath),
        ("d:/absolute", IssueCode::RootedPath),
        ("./file", IssueCode::DotComponent),
        ("dir/../escape", IssueCode::DotComponent),
        ("dir/.", IssueCode::DotComponent),
        ("a\\b", IssueCode::Backslash),
        ("a\0b", IssueCode::InvalidCharacter),
    ] {
        assert!(
            check_path(path).issues().iter().any(|i| i.code == expected),
            "{path:?}"
        );
    }
}

#[test]
fn checks_windows_rules_in_intermediate_components() {
    let report = check_path("CON.tar.gz/COM³.dat/edge./ leading/a:b/\u{1f}tail");
    let expected = [
        (0, IssueCode::WindowsReservedName),
        (1, IssueCode::WindowsReservedName),
        (2, IssueCode::WindowsEdgeCharacter),
        (3, IssueCode::WindowsEdgeCharacter),
        (4, IssueCode::InvalidCharacter),
        (5, IssueCode::InvalidCharacter),
    ];
    let found: Vec<_> = report
        .issues()
        .iter()
        .map(|i| (i.component.unwrap(), i.code))
        .collect();
    assert_eq!(found.len(), expected.len());
    for finding in expected {
        assert!(found.contains(&finding), "{finding:?}");
    }
    for path in [
        "docs/.gitignore",
        "résumé.txt",
        "نمونہ/فائل",
        "a name/中文/🙂",
        "dir/CONSOLE",
    ] {
        assert!(check_path(path).is_valid(), "{path}");
    }
}

#[test]
fn reports_case_normalization_and_combined_aliases() {
    let entries = [
        Entry::file("Report/one"),
        Entry::file("report/two"),
        Entry::file("أول/one"),
        Entry::file("ا\u{654}ول/two"),
        Entry::file("Å/one"),
        Entry::file("a\u{30a}/two"),
        Entry::file("other/report/two"),
    ];
    let report = validate_manifest(&entries, &Policy::default());
    assert_eq!(report.issues().len(), 3);
    for (path, related, code) in [
        ("report", "Report", IssueCode::CaseCollision),
        ("ا\u{654}ول", "أول", IssueCode::NormalizationCollision),
        ("Å", "a\u{30a}", IssueCode::CaseNormalizationCollision),
    ] {
        assert!(
            report.issues().iter().any(|issue| issue.path == path
                && issue.related_path.as_deref() == Some(related)
                && issue.code == code
                && issue.component == Some(0)),
            "{path}"
        );
    }
}

#[test]
fn detects_new_aliases_inside_already_aliased_parents() {
    let report = validate_archive_paths(
        [
            "Docs/Intro/a",
            "docs/intro/b",
            "docs/intro/c",
            "docs/Intro/d",
        ],
        &Policy::default(),
    );
    assert_eq!(report.issues().len(), 2);
    assert_eq!(report.issues()[1].path, "docs/intro");
    assert_eq!(
        report.issues()[1].related_path.as_deref(),
        Some("Docs/Intro")
    );
}

#[test]
fn exact_duplicates_and_file_directory_conflicts_are_distinct() {
    let entries = [
        Entry::file("nested"),
        Entry::file("nested/child"),
        Entry::file("nested/child/descendant"),
        Entry::directory("nested/"),
        Entry::directory("nested"),
        Entry::file("nested/child"),
        Entry::file("Folder"),
        Entry::file("folder/item"),
    ];
    let report = validate_manifest(&entries, &Policy::default());
    let count = |code| report.issues().iter().filter(|i| i.code == code).count();
    assert_eq!(count(IssueCode::DuplicateEntry), 2);
    assert_eq!(count(IssueCode::FileDirectoryConflict), 3);
    assert_eq!(count(IssueCode::CaseCollision), 1);
    assert_eq!(report.checked_entries(), entries.len());
    let reversed: Vec<_> = entries.into_iter().rev().collect();
    assert_eq!(validate_manifest(&reversed, &Policy::default()), report);
}

#[test]
fn properly_handles_explicit_and_implicit_directories() {
    let report =
        validate_archive_paths(["tree/", "tree/sub/file", "tree/sub/"], &Policy::default());
    assert!(report.is_valid());
    assert_eq!(report.checked_entries(), 3);
    let report = validate_archive_paths(["/", "tree//"], &Policy::default());
    assert_eq!(report.issues().len(), 2);
    assert!(validate_archive_paths([], &Policy::default()).is_valid());
}

#[test]
fn lets_callers_select_independent_policy_options() {
    let paths = ["Ａ", "A", "AUX", "X", "x", "É", "E\u{301}", "é", "bad|name"];
    let mut policy = Policy {
        windows_names: false,
        case_sensitivity: CaseSensitivity::Sensitive,
        normalization: Normalization::None,
        ..Policy::default()
    };
    assert!(validate_archive_paths(paths, &policy).is_valid());
    assert!(!validate_archive_paths(["foo/../bar", "a\\b", "a\0b"], &policy).is_valid());
    policy.normalization = Normalization::Nfc;
    let report = validate_archive_paths(paths, &policy);
    assert_eq!(report.issues().len(), 1);
    assert_eq!(report.issues()[0].code, IssueCode::NormalizationCollision);
    policy.normalization = Normalization::None;
    policy.case_sensitivity = CaseSensitivity::UnicodeFold;
    let report = validate_archive_paths(paths, &policy);
    assert_eq!(report.issues().len(), 2);
    assert!(report
        .issues()
        .iter()
        .all(|i| i.code == IssueCode::CaseCollision));
}

#[test]
fn distinguishes_utf8_and_utf16_budgets() {
    let mut policy = Policy {
        max_component_bytes: Some(4),
        max_component_utf16_units: Some(2),
        max_path_bytes: Some(6),
        max_path_utf16_units: Some(4),
        ..Policy::default()
    };
    assert!(validate_archive_paths(["a/🦀/"], &policy).is_valid());
    let report = validate_path("a/🦀x", EntryKind::File, &policy);
    assert_eq!(
        report
            .issues()
            .iter()
            .filter(|i| i.code == IssueCode::ComponentTooLong)
            .count(),
        2
    );
    assert_eq!(
        report
            .issues()
            .iter()
            .filter(|i| i.code == IssueCode::PathTooLong)
            .count(),
        2
    );
    policy.max_component_bytes = None;
    policy.max_path_bytes = None;
    assert!(validate_archive_paths(["é/éé/"], &policy).is_valid());
    assert_eq!(validate_archive_paths(["🦀🦀"], &policy).issues().len(), 1);
}

#[test]
fn rejects_explicit_link_kinds_and_special_entries() {
    let entries = [
        Entry {
            path: "shortcut".into(),
            kind: EntryKind::Symlink,
        },
        Entry {
            path: "hard-link".into(),
            kind: EntryKind::Hardlink,
        },
        Entry {
            path: "socket".into(),
            kind: EntryKind::Other,
        },
        Entry::file("socket/child"),
    ];
    let report = validate_manifest(&entries, &Policy::default());
    assert_eq!(report.issues().len(), 4);
    assert_eq!(
        report
            .issues()
            .iter()
            .filter(|i| i.code == IssueCode::UnsupportedEntryKind)
            .count(),
        3
    );
}

#[test]
fn handles_deep_manifests_without_recursion() {
    let mut path = "a/".repeat(10_000);
    path.push('b');
    assert!(check_path(&path).is_valid());
}
