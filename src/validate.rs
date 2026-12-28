use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use caseless::Caseless;
use unicode_normalization::UnicodeNormalization;

use crate::{CaseSensitivity, Entry, EntryKind, Issue, IssueCode, Normalization, Policy, Report};

/// Validate one relative path and its components.
///
/// Use [`validate_manifest`] to also compare it with other entries.
///
/// ```
/// use portable_tree::{validate_path, EntryKind, IssueCode, Policy};
///
/// let report = validate_path("data/NUL.csv", EntryKind::File, &Policy::default());
/// assert_eq!(report.issues()[0].code, IssueCode::WindowsReservedName);
/// ```
pub fn validate_path(path: &str, kind: EntryKind, policy: &Policy) -> Report {
    validate([(path, kind)], policy)
}

/// Validate a directory manifest, including implicit directories.
///
/// Explicit directories may also have children. Duplicate declarations and
/// entries that occupy the same portable path as a directory are reported.
pub fn validate_manifest(entries: &[Entry], policy: &Policy) -> Report {
    validate(
        entries
            .iter()
            .map(|entry| (entry.path.as_str(), entry.kind)),
        policy,
    )
}

/// Validate archive entry names without opening the archive.
///
/// A final slash denotes a directory. For formats that represent entry kinds
/// separately, pass names and kinds to [`validate_manifest`] instead. Use the
/// archive parser's original names, before any lossy conversion or sanitization.
pub fn validate_archive_paths<'a>(
    paths: impl IntoIterator<Item = &'a str>,
    policy: &Policy,
) -> Report {
    validate(
        paths.into_iter().map(|path| {
            let kind = if path.ends_with('/') {
                EntryKind::Directory
            } else {
                EntryKind::File
            };
            (path, kind)
        }),
        policy,
    )
}

fn validate<'a>(
    entries: impl IntoIterator<Item = (&'a str, EntryKind)>,
    policy: &Policy,
) -> Report {
    let mut entries: Vec<_> = entries.into_iter().collect();
    // Pick the same representatives for a diagnostic regardless of input order.
    entries.sort_unstable();
    let mut tree = Tree::new(policy);
    for &(path, kind) in &entries {
        tree.add(path, kind);
    }
    Report::new(entries.len(), tree.issues)
}

// Each key represents a sibling inside its parent's portable namespace.
// Edges and spelling references borrow from the input when possible.
struct Tree<'a, 'p> {
    policy: &'p Policy,
    nodes: Vec<Node<'a>>,
    edges: HashMap<(usize, Cow<'a, str>), usize>,
    aliases: HashSet<(usize, &'a str)>,
    declarations: HashSet<(&'a str, EntryKind)>,
    issues: Vec<Issue>,
}

#[derive(Default)]
struct Node<'a> {
    spelling: &'a str,
    prefix: &'a str,
    directory: Option<&'a str>,
    leaf: Option<&'a str>,
}

impl<'a, 'p> Tree<'a, 'p> {
    fn new(policy: &'p Policy) -> Self {
        Self {
            policy,
            nodes: vec![Node::default()],
            edges: HashMap::new(),
            aliases: HashSet::new(),
            declarations: HashSet::new(),
            issues: Vec::new(),
        }
    }

    fn add(&mut self, input: &'a str, kind: EntryKind) {
        if !matches!(kind, EntryKind::Directory | EntryKind::File) {
            self.issues.push(issue(
                input,
                IssueCode::UnsupportedEntryKind,
                None,
                None,
                "Use a regular file or directory. Links and special entries are unsupported.",
            ));
        }
        if is_rooted(input) {
            self.issues.push(issue(
                input,
                IssueCode::RootedPath,
                None,
                None,
                "Use a relative path without a root or drive prefix.",
            ));
            return;
        }

        let path = if kind == EntryKind::Directory {
            input.strip_suffix('/').unwrap_or(input)
        } else {
            input
        };
        check_length(
            path,
            path,
            None,
            self.policy.max_path_bytes,
            self.policy.max_path_utf16_units,
            &mut self.issues,
        );

        let mut well_formed = true;
        for (index, name) in path.split('/').enumerate() {
            well_formed &= check_component(input, name, index, self.policy, &mut self.issues);
        }
        if !well_formed {
            return;
        }

        if !self.declarations.insert((path, kind)) {
            self.issues.push(issue(
                path,
                IssueCode::DuplicateEntry,
                None,
                None,
                "This entry kind and path were already declared.",
            ));
            return;
        }

        let mut parent = 0;
        let mut end = 0;
        for (index, name) in path.split('/').enumerate() {
            end += name.len();
            let prefix = &path[..end];
            let is_directory = end < path.len() || kind == EntryKind::Directory;
            let key = (parent, portable_key(name, self.policy));
            let node_id = *self.edges.entry(key).or_insert_with(|| {
                let id = self.nodes.len();
                self.nodes.push(Node {
                    spelling: name,
                    prefix,
                    ..Node::default()
                });
                id
            });
            let node = &mut self.nodes[node_id];
            if name != node.spelling && self.aliases.insert((node_id, name)) {
                let code = collision_code(name, node.spelling, self.policy);
                self.issues.push(issue(
                    prefix,
                    code,
                    Some(index),
                    Some(node.prefix),
                    "Sibling names compare equal under the selected portability policy.",
                ));
            }

            let (slot, other) = if is_directory {
                (&mut node.directory, node.leaf)
            } else {
                (&mut node.leaf, node.directory)
            };
            if slot.is_none() {
                *slot = Some(prefix);
                if let Some(other) = other {
                    self.issues.push(issue(
                        prefix,
                        IssueCode::FileDirectoryConflict,
                        Some(index),
                        Some(other),
                        "A directory and a leaf occupy the same portable path.",
                    ));
                }
            }
            parent = node_id;
            end += 1;
        }
    }
}

fn is_rooted(path: &str) -> bool {
    path.starts_with(['/', '\\'])
        || matches!(path.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic())
}

fn check_component(
    path: &str,
    name: &str,
    index: usize,
    policy: &Policy,
    issues: &mut Vec<Issue>,
) -> bool {
    let syntax = match name {
        "" => Some((
            IssueCode::EmptyComponent,
            "Use one slash between nonempty components.",
        )),
        "." | ".." => Some((IssueCode::DotComponent, "Remove dot and parent components.")),
        _ if name.contains('\\') => Some((
            IssueCode::Backslash,
            "Use slash-delimited names without backslashes.",
        )),
        _ => None,
    };
    if let Some((code, message)) = syntax {
        issues.push(issue(path, code, Some(index), None, message));
        return false;
    }
    let invalid = name.chars().find(|&c| {
        c == '\0' || (policy.windows_names && (c <= '\u{1f}' || "<>:\"|?*".contains(c)))
    });
    if let Some(c) = invalid {
        issues.push(issue(
            path,
            IssueCode::InvalidCharacter,
            Some(index),
            None,
            format!("Remove invalid character U+{:04X}.", u32::from(c)),
        ));
    }
    if policy.windows_names {
        if is_windows_reserved(name) {
            issues.push(issue(
                path,
                IssueCode::WindowsReservedName,
                Some(index),
                None,
                "Rename the component to avoid a reserved Windows device name.",
            ));
        }
        if name.starts_with(' ') || name.ends_with([' ', '.']) {
            issues.push(issue(
                path,
                IssueCode::WindowsEdgeCharacter,
                Some(index),
                None,
                "Remove leading spaces and trailing spaces or periods.",
            ));
        }
    }
    check_length(
        path,
        name,
        Some(index),
        policy.max_component_bytes,
        policy.max_component_utf16_units,
        issues,
    );
    !name.contains('\0')
}

fn check_length(
    path: &str,
    value: &str,
    component: Option<usize>,
    max_bytes: Option<usize>,
    max_utf16: Option<usize>,
    issues: &mut Vec<Issue>,
) {
    let code = if component.is_some() {
        IssueCode::ComponentTooLong
    } else {
        IssueCode::PathTooLong
    };
    if let Some(limit) = max_bytes.filter(|limit| value.len() > *limit) {
        issues.push(issue(
            path,
            code,
            component,
            None,
            format!("Uses {} UTF-8 bytes. Limit is {limit}.", value.len()),
        ));
    }
    // UTF-16 cannot have more code units than the same text has UTF-8 bytes.
    if let Some(limit) = max_utf16.filter(|limit| value.len() > *limit) {
        let units = value.encode_utf16().count();
        if units > limit {
            issues.push(issue(
                path,
                code,
                component,
                None,
                format!("Uses {units} UTF-16 code units. Limit is {limit}."),
            ));
        }
    }
}

fn is_windows_reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .any(|reserved| stem.eq_ignore_ascii_case(reserved))
    {
        return true;
    }
    if let Some(prefix) = stem.get(..3) {
        (prefix.eq_ignore_ascii_case("COM") || prefix.eq_ignore_ascii_case("LPT"))
            && matches!(
                &stem[3..],
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
    } else {
        false
    }
}

fn portable_key<'a>(name: &'a str, policy: &Policy) -> Cow<'a, str> {
    let fold = policy.case_sensitivity == CaseSensitivity::UnicodeFold;
    let normalize = policy.normalization == Normalization::Nfc;
    if name.is_ascii() {
        return if fold && name.bytes().any(|byte| byte.is_ascii_uppercase()) {
            Cow::Owned(name.to_ascii_lowercase())
        } else {
            Cow::Borrowed(name)
        };
    }
    match (fold, normalize) {
        (true, true) => Cow::Owned(name.nfd().default_case_fold().nfc().collect()),
        (true, false) => Cow::Owned(name.chars().default_case_fold().collect()),
        (false, true) => Cow::Owned(name.nfc().collect()),
        (false, false) => Cow::Borrowed(name),
    }
}

fn collision_code(name: &str, other: &str, policy: &Policy) -> IssueCode {
    if policy.normalization == Normalization::Nfc && name.nfc().eq(other.nfc()) {
        IssueCode::NormalizationCollision
    } else if policy.case_sensitivity == CaseSensitivity::UnicodeFold
        && name
            .chars()
            .default_case_fold()
            .eq(other.chars().default_case_fold())
    {
        IssueCode::CaseCollision
    } else {
        IssueCode::CaseNormalizationCollision
    }
}

pub(crate) fn issue(
    path: &str,
    code: IssueCode,
    component: Option<usize>,
    related_path: Option<&str>,
    message: impl Into<String>,
) -> Issue {
    Issue {
        path: path.to_owned(),
        code,
        component,
        related_path: related_path.map(str::to_owned),
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_names_match_stems() {
        for name in [
            "con",
            "lpt9.new",
            "com¹",
            "LPT².tar.gz",
            "cOn .txt",
            "NUL.foo",
            "CONOUT$",
        ] {
            assert!(is_windows_reserved(name), "{name}");
        }
        for name in ["console", "lpt10", "com0", ".nul", "NÚL", "com⁴", "prnter"] {
            assert!(!is_windows_reserved(name), "{name}");
        }
    }

    #[test]
    fn default_folding_is_canonical_and_locale_independent() {
        let policy = Policy::default();
        for (a, b) in [
            ("Å", "a\u{30a}"),
            ("Straße", "STRASSE"),
            ("ς", "Σ"),
            ("\u{1fb3}", "Αι"),
            ("क़", "क़"),
            ("ا\u{654}", "أ"),
        ] {
            assert_eq!(
                portable_key(a, &policy),
                portable_key(b, &policy),
                "{a} / {b}"
            );
        }
        for (a, b) in [("ı", "I"), ("İ", "i"), ("ک", "ك"), ("Ａ", "A"), ("❤", "❤️")] {
            assert_ne!(
                portable_key(a, &policy),
                portable_key(b, &policy),
                "{a} / {b}"
            );
        }
    }
}
