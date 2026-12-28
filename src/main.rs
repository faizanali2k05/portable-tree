#![forbid(unsafe_code)]

use std::error::Error;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, BufReader, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use portable_tree::{
    scan_directory, validate_archive_paths, validate_manifest, validate_path, Entry, EntryKind,
    Policy, Report,
};

const HELP: &str =
    "Validate file trees, manifests, and archive names for cross-platform portability.

Usage: portable-tree [--json] [--policy FILE] COMMAND [--] INPUT

Commands:
  path PATH       Check a single relative path (a final slash denotes a directory)
  scan DIRECTORY  Check a directory's descendants
  manifest FILE   Check a JSON array of {path, kind} entries
  archive FILE    Check a JSON array of archive entry names

Use - for standard input in manifest and archive mode.
Exit status: 0 valid, 1 findings, 2 usage, input, or output error.
";

enum Mode {
    Path,
    Scan,
    Manifest,
    Archive,
}

struct Command {
    mode: Mode,
    input: OsString,
    policy: Option<PathBuf>,
    json: bool,
}

fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut json = false;
    let mut policy = None;
    let mut positional = Vec::new();
    let mut args = args.into_iter();
    let mut flags = true;
    while let Some(arg) = args.next() {
        match (flags, arg.to_str()) {
            (true, Some("--")) => flags = false,
            (true, Some("--json")) => json = true,
            (true, Some("--policy")) if policy.is_none() => {
                policy = Some(PathBuf::from(
                    args.next().ok_or("--policy requires a filename")?,
                ));
            }
            (true, Some(flag)) if flag.starts_with('-') && flag != "-" => {
                return Err(format!("unexpected option {flag:?}"));
            }
            _ => positional.push(arg),
        }
    }
    let [mode, input]: [OsString; 2] = positional
        .try_into()
        .map_err(|_| "expected a command and one input (use --help for usage)".to_owned())?;
    let mode = match mode.to_str() {
        Some("path") => Mode::Path,
        Some("scan") => Mode::Scan,
        Some("manifest") => Mode::Manifest,
        Some("archive") => Mode::Archive,
        _ => return Err(format!("unknown command {mode:?}")),
    };
    Ok(Command {
        mode,
        input,
        policy,
        json,
    })
}

fn read_json<T: serde::de::DeserializeOwned>(input: &OsString) -> Result<T, Box<dyn Error>> {
    let parsed = if input == "-" {
        serde_json::from_reader(io::stdin().lock())
    } else {
        let file = File::open(input).map_err(|error| format!("open {input:?}: {error}"))?;
        serde_json::from_reader(BufReader::new(file))
    };
    parsed.map_err(|error| format!("read JSON from {input:?}: {error}").into())
}

fn check(command: &Command) -> Result<Report, Box<dyn Error>> {
    let policy = match &command.policy {
        Some(path) => {
            let file =
                File::open(path).map_err(|error| format!("open policy {path:?}: {error}"))?;
            serde_json::from_reader(BufReader::new(file))
                .map_err(|error| format!("read policy {path:?}: {error}"))?
        }
        None => Policy::default(),
    };
    Ok(match command.mode {
        Mode::Path => {
            let path = command
                .input
                .to_str()
                .ok_or("path input must be valid UTF-8")?;
            let kind = if path.ends_with('/') {
                EntryKind::Directory
            } else {
                EntryKind::File
            };
            validate_path(path, kind, &policy)
        }
        Mode::Scan => scan_directory(&command.input, &policy)?,
        Mode::Manifest => {
            let entries: Vec<Entry> = read_json(&command.input)?;
            validate_manifest(&entries, &policy)
        }
        Mode::Archive => {
            let paths: Vec<String> = read_json(&command.input)?;
            validate_archive_paths(paths.iter().map(String::as_str), &policy)
        }
    })
}

fn print_report(report: &Report, json: bool) -> Result<(), Box<dyn Error>> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    if json {
        serde_json::to_writer_pretty(&mut out, report)?;
        writeln!(out)?;
    } else {
        for finding in report.issues() {
            write!(out, "{:?} {:?}", finding.code, finding.path)?;
            if let Some(related) = &finding.related_path {
                write!(out, " conflicts with {related:?}")?;
            }
            writeln!(out, " — {}", finding.message)?;
        }
        writeln!(
            out,
            "Checked {} entries, {} findings.",
            report.checked_entries(),
            report.issues().len()
        )?;
    }
    out.flush()?;
    Ok(())
}

fn run() -> Result<ExitCode, Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut out = io::stdout().lock();
    match args.as_slice() {
        [arg] if arg == "--help" || arg == "-h" => {
            write!(out, "{HELP}")?;
            return Ok(ExitCode::SUCCESS);
        }
        [arg] if arg == "--version" || arg == "-V" => {
            writeln!(out, "portable-tree {}", env!("CARGO_PKG_VERSION"))?;
            return Ok(ExitCode::SUCCESS);
        }
        _ => drop(out),
    }
    let command = parse(args)?;
    let report = check(&command)?;
    print_report(&report, command.json)?;
    Ok(if report.is_valid() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("portable-tree: {error}");
            ExitCode::from(2)
        }
    }
}
