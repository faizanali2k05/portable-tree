use std::fs::{self, Metadata};
use std::io;
use std::path::Path;

use crate::validate::issue;
use crate::{validate_manifest, Entry, EntryKind, IssueCode, Policy, Report};

/// Inspect descendants of a directory using the same policy as a manifest.
///
/// The root is excluded from the report. Symlinks and Windows reparse points
/// are reported without deliberately following them. Non-UTF-8 names are
/// reported and their descendants are skipped. Use this on a quiescent tree.
///
/// # Errors
///
/// Returns an error if the root is a link or is not a directory, or if
/// reading the tree or inspecting an entry fails.
pub fn scan_directory(root: impl AsRef<Path>, policy: &Policy) -> io::Result<Report> {
    let root = root.as_ref().components().collect::<std::path::PathBuf>();
    let metadata = fs::symlink_metadata(&root).map_err(|error| at(&root, error))?;
    if !metadata.is_dir() || is_reparse_point(&metadata) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("expected an ordinary directory at {root:?}"),
        ));
    }

    let mut entries = Vec::new();
    let mut unreadable_names = Vec::new();
    let mut pending = vec![(root, String::new())];
    while let Some((directory, prefix)) = pending.pop() {
        for item in fs::read_dir(&directory).map_err(|error| at(&directory, error))? {
            let item = item.map_err(|error| at(&directory, error))?;
            let os_name = item.file_name();
            let Some(name) = os_name.to_str() else {
                unreadable_names.push(issue(
                    &join(&prefix, &os_name.to_string_lossy()),
                    IssueCode::NonUtf8Name,
                    Some(prefix.split_terminator('/').count()),
                    None,
                    format!("Cannot represent filename {os_name:?} as UTF-8."),
                ));
                continue;
            };
            let path = join(&prefix, name);
            let kind = entry_kind(&item)?;
            if kind == EntryKind::Directory {
                pending.push((item.path(), path.clone()));
            }
            entries.push(Entry { path, kind });
        }
    }
    let mut report = validate_manifest(&entries, policy);
    if !unreadable_names.is_empty() {
        let checked = report.checked_entries + unreadable_names.len();
        report.issues.append(&mut unreadable_names);
        report = Report::new(checked, report.issues);
    }
    Ok(report)
}

fn join(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}/{name}")
    }
}

fn entry_kind(item: &fs::DirEntry) -> io::Result<EntryKind> {
    let file_type = item.file_type().map_err(|error| at(&item.path(), error))?;
    if file_type.is_symlink() {
        return Ok(EntryKind::Symlink);
    }
    #[cfg(windows)]
    if is_reparse_point(&item.metadata().map_err(|error| at(&item.path(), error))?) {
        return Ok(EntryKind::Other);
    }
    if file_type.is_dir() {
        Ok(EntryKind::Directory)
    } else if file_type.is_file() {
        Ok(EntryKind::File)
    } else {
        Ok(EntryKind::Other)
    }
}

#[cfg(windows)]
fn is_reparse_point(metadata: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_: &Metadata) -> bool {
    false
}

fn at(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{path:?}: {error}"))
}
