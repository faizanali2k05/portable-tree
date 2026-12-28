#![forbid(unsafe_code)]
#![warn(missing_docs)]
//! Validate portable relative paths, file trees, and archive entry names.
//!
//! ```
//! use portable_tree::{validate_archive_paths, IssueCode, Policy};
//!
//! let report = validate_archive_paths(
//!     ["Reports/summary.csv", "reports/totals.csv", "assets/COM¹.png"],
//!     &Policy::default(),
//! );
//! assert!(report.issues().iter().any(|issue| issue.code == IssueCode::CaseCollision));
//! assert!(report.issues().iter().any(|issue| issue.code == IssueCode::WindowsReservedName));
//! ```
//!
//! Validation is lexical. A passing report is insufficient to establish that an
//! extractor can write to a destination safely. See the README for policy limits.

mod scan;
mod validate;

pub use scan::scan_directory;
pub use validate::{validate_archive_paths, validate_manifest, validate_path};

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// How sibling names are compared for case collisions.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(Deserialize, Serialize),
    serde(rename_all = "snake_case")
)]
pub enum CaseSensitivity {
    /// Keep case distinctions.
    Sensitive,
    /// Compare using Unicode default case folding, independent of locale.
    #[default]
    UnicodeFold,
}

/// How sibling names are compared for Unicode normalization collisions.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(Deserialize, Serialize),
    serde(rename_all = "snake_case")
)]
pub enum Normalization {
    /// Keep distinct Unicode spellings.
    None,
    /// Compare canonical Unicode equivalents.
    #[default]
    Nfc,
}

/// Settings applied on every host, including when validating archive names.
///
/// Relative slash-delimited syntax, exact duplicates, file/directory conflicts
/// and unsupported entry kinds are checked under every policy.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(Deserialize, Serialize),
    serde(default, deny_unknown_fields)
)]
pub struct Policy {
    /// Check Windows device names, reserved characters, and edge spaces/dots.
    pub windows_names: bool,
    /// Choose how sibling names are compared for case collisions.
    pub case_sensitivity: CaseSensitivity,
    /// Choose how sibling names are compared for canonical equivalence.
    pub normalization: Normalization,
    /// Maximum UTF-8 bytes per component, or no limit.
    pub max_component_bytes: Option<usize>,
    /// Maximum UTF-16 code units per component, or no limit.
    pub max_component_utf16_units: Option<usize>,
    /// Maximum UTF-8 bytes per relative path, including separators, or no limit.
    pub max_path_bytes: Option<usize>,
    /// Maximum UTF-16 units per relative path, including separators, or no limit.
    pub max_path_utf16_units: Option<usize>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            windows_names: true,
            case_sensitivity: CaseSensitivity::UnicodeFold,
            normalization: Normalization::Nfc,
            max_component_bytes: Some(255),
            max_component_utf16_units: Some(255),
            max_path_bytes: None,
            max_path_utf16_units: None,
        }
    }
}

/// An entry in a directory manifest or archive index.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(Deserialize, Serialize),
    serde(deny_unknown_fields)
)]
pub struct Entry {
    /// A relative UTF-8 path with slash separators. Directory entries may end in a slash.
    pub path: String,
    /// The kind of entry declared by the source.
    pub kind: EntryKind,
}

impl Entry {
    /// Construct an entry for a regular file.
    pub fn file(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            kind: EntryKind::File,
        }
    }

    /// Construct an entry for a directory.
    pub fn directory(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            kind: EntryKind::Directory,
        }
    }
}

/// The kind of object at a manifest path.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[cfg_attr(
    feature = "serde",
    derive(Deserialize, Serialize),
    serde(rename_all = "snake_case")
)]
pub enum EntryKind {
    /// A regular file.
    File,
    /// A directory.
    Directory,
    /// A symbolic link.
    Symlink,
    /// A hard link declared by an archive or manifest.
    Hardlink,
    /// A special object, such as a FIFO or a Windows reparse point.
    Other,
}

/// Machine-readable reason for a finding.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "snake_case"))]
#[non_exhaustive]
pub enum IssueCode {
    /// The path was empty or contained an empty component.
    EmptyComponent,
    /// The path was rooted, UNC, or drive-prefixed, including drive-relative paths.
    RootedPath,
    /// A component was `.` or `..`.
    DotComponent,
    /// A backslash appeared in a slash-delimited path.
    Backslash,
    /// A NUL or a character forbidden by the Windows naming policy appeared.
    InvalidCharacter,
    /// The component matches a reserved Windows device name.
    WindowsReservedName,
    /// The component starts or ends in ASCII space or ends in a dot.
    WindowsEdgeCharacter,
    /// A component exceeds one or more configured length limits.
    ComponentTooLong,
    /// The path exceeds one or more configured length limits.
    PathTooLong,
    /// A directory used exactly the same path spelling as another directory entry,
    /// or a leaf of the same kind was listed more than once.
    DuplicateEntry,
    /// Two sibling spellings collide under Unicode case folding.
    CaseCollision,
    /// Two sibling spellings collide under canonical Unicode normalization.
    NormalizationCollision,
    /// Two sibling spellings collide only when normalization and case folding are combined.
    CaseNormalizationCollision,
    /// A leaf occupies the same portable path as a directory or ancestor.
    FileDirectoryConflict,
    /// An entry kind other than regular file or directory was encountered.
    UnsupportedEntryKind,
    /// A filesystem name could not be represented as UTF-8.
    NonUtf8Name,
}

/// An individual portability finding.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[cfg_attr(feature = "serde", derive(Serialize))]
pub struct Issue {
    /// Relative entry path or conflicting directory prefix. Non-UTF-8 names use a lossy display.
    pub path: String,
    /// Stable machine-readable finding code.
    pub code: IssueCode,
    /// Zero-based path component index, when applicable.
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub component: Option<usize>,
    /// The other path involved in a collision or structural conflict.
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub related_path: Option<String>,
    /// Human-readable explanation. Its wording may change.
    pub message: String,
}

/// Deterministic validation result, sorted by path, code, and diagnostic details.
///
/// With the `serde` feature, JSON includes `schema_version`, `valid`,
/// `checked_entries`, and `issues`.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize))]
pub struct Report {
    schema_version: u8,
    valid: bool,
    checked_entries: usize,
    issues: Vec<Issue>,
}

impl Report {
    fn new(checked_entries: usize, mut issues: Vec<Issue>) -> Self {
        issues.sort_unstable();
        issues.dedup();
        Self {
            schema_version: 1,
            valid: issues.is_empty(),
            checked_entries,
            issues,
        }
    }

    /// Whether there are zero findings.
    pub fn is_valid(&self) -> bool {
        self.valid
    }

    /// Number of supplied or observed entries. Implicit parent directories are excluded.
    pub fn checked_entries(&self) -> usize {
        self.checked_entries
    }

    /// All distinct findings, including collisions between implicit directory prefixes.
    pub fn issues(&self) -> &[Issue] {
        &self.issues
    }
}
