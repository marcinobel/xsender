//! Keeps docs/parity.md honest: every "done" row names at least one test, and
//! every named test exists (`path::test_name`, path from the repo root).

use std::path::PathBuf;

#[test]
fn every_done_row_names_a_real_test() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let doc = std::fs::read_to_string(root.join("docs/parity.md")).expect("docs/parity.md");
    let mut problems = Vec::new();
    let mut done = 0;
    for line in doc.lines() {
        let cells: Vec<&str> = line.split(" | ").collect();
        if cells.len() < 4 || !line.starts_with("| ") {
            continue;
        }
        let id = cells[0].trim_start_matches("| ").trim();
        let status = cells[cells.len() - 2].trim();
        let proof = cells[cells.len() - 1].trim_end_matches('|').trim();
        match status {
            "done" => {
                done += 1;
                if proof.is_empty() {
                    problems.push(format!("{id}: done without a test"));
                }
                for p in proof.split(';').map(str::trim).filter(|p| !p.is_empty()) {
                    let p = p.trim_matches('`');
                    let Some((file, name)) = p.split_once("::") else {
                        problems.push(format!("{id}: proof `{p}` is not path::test"));
                        continue;
                    };
                    match std::fs::read_to_string(root.join(file)) {
                        Ok(src) => {
                            let found = src.contains(&format!("fn {name}(")) || src.contains(&format!("fn {name}<"));
                            if !found {
                                problems.push(format!("{id}: no test `{name}` in {file}"));
                            }
                        }
                        Err(_) => problems.push(format!("{id}: no file {file}")),
                    }
                }
            }
            "out of scope" if proof.is_empty() => problems.push(format!("{id}: out of scope without a reason")),
            _ => {}
        }
    }
    eprintln!("{done} done rows checked");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
