#![forbid(unsafe_code)]
#![cfg(feature = "cli")]

mod common;

use std::fs;
use std::io::Write;
use std::process::{Command, Output, Stdio};

use serde_json::Value;

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_portable-tree"))
}

fn use_stdin(args: &[&str], input: &str) -> Output {
    let mut child = cli()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn archive_json_reports_prefixes_and_versioned_status() {
    let output = use_stdin(
        &["archive", "--json", "-"],
        r#"["docs/Readme.md","DOCS/manual.md","assets/COM¹.txt"]"#,
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["schema_version"], 1);
    assert_eq!(json["valid"], false);
    assert_eq!(json["checked_entries"], 3);
    assert_eq!(json["issues"].as_array().unwrap().len(), 2);
    assert_eq!(json["issues"][0]["code"], "windows_reserved_name");
    assert_eq!(json["issues"][1]["path"], "docs");
    assert_eq!(json["issues"][1]["related_path"], "DOCS");
}

#[test]
fn reads_policy_and_typed_manifest_files() {
    let temp = common::TempDir::new();
    let policy = temp.path().join("policy.json");
    let manifest = temp.path().join("manifest.json");
    fs::write(
        &policy,
        r#"{"case_sensitivity":"sensitive","max_path_bytes":null}"#,
    )
    .unwrap();
    fs::write(
        &manifest,
        r#"[{"path":"D/file","kind":"file"},{"path":"d/file","kind":"file"}]"#,
    )
    .unwrap();
    let output = cli()
        .arg("--policy")
        .arg(&policy)
        .arg("manifest")
        .arg(&manifest)
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("Checked 2 entries, 0 findings."));
    fs::write(&policy, r#"{"case_sensitive":true}"#).unwrap();
    let output = cli()
        .arg("--policy")
        .arg(&policy)
        .args(["path", "foo"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown field"));
}

#[test]
fn malformed_inputs_fail_without_a_success_report() {
    for (mode, data) in [
        ("manifest", r#"[{"path":"a","kind":"unknown"}]"#),
        ("archive", "["),
        ("archive", r#"[{"path":"a"}]"#),
    ] {
        let output = use_stdin(&[mode, "--json", "-"], data);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("read JSON"));
    }
    assert_eq!(
        cli()
            .args(["scan", "--wrong"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn scans_a_directory_and_accepts_a_path_starting_with_a_dash() {
    let temp = common::TempDir::new();
    fs::write(temp.path().join("plain.txt"), "").unwrap();
    let output = cli()
        .args(["scan", "--json"])
        .arg(temp.path())
        .output()
        .unwrap();
    assert!(output.status.success());
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["checked_entries"], 1);
    assert!(cli()
        .args(["path", "--", "-notes"])
        .output()
        .unwrap()
        .status
        .success());
}

#[test]
fn exposes_help_and_version() {
    let output = cli().arg("--help").output().unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Usage: portable-tree"));
    let output = cli().arg("--version").output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "portable-tree 0.1.0"
    );
}
