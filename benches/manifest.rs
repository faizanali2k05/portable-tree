#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::{Duration, Instant};

use portable_tree::{validate_manifest, Entry, Policy};

fn run(label: &str, entries: &[Entry], expected_findings: usize) {
    let policy = Policy::default();
    assert_eq!(
        validate_manifest(entries, &policy).issues().len(),
        expected_findings
    );
    let start = Instant::now();
    let mut iterations = 0;
    while start.elapsed() < Duration::from_millis(750) {
        black_box(validate_manifest(black_box(entries), black_box(&policy)));
        iterations += 1;
    }
    let elapsed = start.elapsed().as_secs_f64();
    println!(
        "{label}: {:.2} ms/manifest ({:.0} entries/s, {iterations} iterations)",
        elapsed * 1000.0 / f64::from(iterations),
        entries.len() as f64 * f64::from(iterations) / elapsed
    );
}

fn main() {
    let ascii: Vec<_> = (0..25_000)
        .rev()
        .map(|i| Entry::file(format!("build/group-{}/file-{i}.txt", i / 100)))
        .collect();
    let unicode: Vec<_> = (0..5_000)
        .flat_map(|i| {
            [
                Entry::file(format!("مستندات/{i}/Straße/café.txt")),
                Entry::file(format!("مستندات/{i}/STRASSE/cafe\u{301}.txt")),
            ]
        })
        .collect();
    run("25,000 ASCII paths with shared directories", &ascii, 0);
    run(
        "10,000 multilingual paths with collisions",
        &unicode,
        10_000,
    );
}
