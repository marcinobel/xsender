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

fn ids(doc: &str) -> std::collections::BTreeSet<String> {
    doc.lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| ID"))
        .filter_map(|l| l.split('|').nth(1).map(|c| c.trim().to_string()))
        .filter(|c| !c.is_empty() && !c.starts_with('-'))
        .collect()
}

/// The parity matrix has exactly the rows of the gSender inventory, and the
/// inventory names every gSender feature folder and package (or says why a
/// folder has no user-facing feature). The folder check runs when the gSender
/// sources are in .refs (scripts/fetch-refs.sh).
#[test]
fn inventory_covers_every_gsender_feature_folder() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let inv = std::fs::read_to_string(root.join("docs/gsender-inventory.md")).unwrap();
    let par = std::fs::read_to_string(root.join("docs/parity.md")).unwrap();
    let (a, b) = (ids(&inv), ids(&par));
    assert!(a.len() > 250, "inventory rows: {}", a.len());
    assert_eq!(a.difference(&b).collect::<Vec<_>>(), Vec::<&String>::new(), "inventory rows missing from parity.md");
    assert_eq!(b.difference(&a).collect::<Vec<_>>(), Vec::<&String>::new(), "parity rows not in the inventory");
    let refs = root.join(".refs/gsender");
    if !refs.exists() {
        eprintln!("gSender sources not fetched; folder check skipped");
        return;
    }
    let mut missing = vec![];
    for dir in ["src/app/src/features", "packages"] {
        for e in std::fs::read_dir(refs.join(dir)).unwrap() {
            let name = e.unwrap().file_name().to_string_lossy().to_string();
            if !inv.contains(&name) {
                missing.push(format!("{dir}/{name}"));
            }
        }
    }
    assert!(missing.is_empty(), "gSender folders the inventory does not name: {missing:?}");
}
