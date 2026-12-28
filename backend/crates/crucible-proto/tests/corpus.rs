//! Regression test against the SS14 prototype corpus.
//!
//! Set `CRUCIBLE_SS14_PROTOTYPES` to the external `Resources/Prototypes` directory.
//! The test reports when it is skipped because that variable is unset.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crucible_proto::parse_str;

const ENV: &str = "CRUCIBLE_SS14_PROTOTYPES";

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for item in std::fs::read_dir(dir).expect("read corpus directory") {
        let path = item.expect("directory entry").path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|e| e == "yml") {
            out.push(path);
        }
    }
}

/// Scenario: the full SS14 prototype corpus parses.
#[test]
fn ss14_corpus_parses_completely() {
    let Some(dir) = std::env::var_os(ENV) else {
        eprintln!(
            "SKIP ss14_corpus_parses_completely: set {ENV} to Resources/Prototypes from SS14 52cf1558"
        );
        return;
    };
    let mut files = Vec::new();
    collect(Path::new(&dir), &mut files);
    files.sort();
    // Read the files first so the timer measures only parsing.
    let texts: Vec<String> = files
        .iter()
        .map(|p| std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())))
        .collect();

    let started = Instant::now();
    let mut failures = Vec::new();
    let mut tags = 0usize;
    for (path, text) in files.iter().zip(&texts) {
        match parse_str(text) {
            // Count nodes and then drop the tree.
            Ok(docs) => tags += docs.iter().map(|d| d.count_type_tags()).sum::<usize>(),
            Err(errors) => failures.push(format!("{}: {}", path.display(), errors[0])),
        }
    }
    let elapsed = started.elapsed();
    eprintln!(
        "SS14 corpus: {} files, {tags} `!type:` tags, parsed in {elapsed:?}",
        files.len()
    );

    assert!(
        failures.is_empty(),
        "parse errors ({}):\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(files.len(), 2208, "corpus file count");
    assert_eq!(tags, 9765, "`!type:` tag count");
    assert!(
        elapsed.as_secs_f64() <= 5.0,
        "parsing took {elapsed:?}, limit is 5 s"
    );
}
