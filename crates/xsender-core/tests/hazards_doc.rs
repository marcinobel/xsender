//! Keeps docs/hazards.md honest: every test it names exists somewhere in the
//! workspace's test files.

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() && !p.ends_with("target") && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn every_hazard_test_exists() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let doc = std::fs::read_to_string(root.join("docs/hazards.md")).unwrap();
    let mut files = Vec::new();
    for d in ["crates", "apps"] {
        rust_files(&root.join(d), &mut files);
    }
    let src: Vec<(String, String)> = files.iter().map(|f| (f.file_stem().unwrap().to_string_lossy().to_string(), std::fs::read_to_string(f).unwrap_or_default())).collect();
    let mut missing = Vec::new();
    let mut n = 0;
    for line in doc.lines().filter(|l| l.starts_with("| H")) {
        let last = line.trim_end_matches('|').rsplit('|').next().unwrap_or("");
        for name in last.split('`').skip(1).step_by(2) {
            let Some((module, test)) = name.rsplit_once("::") else { continue };
            let module = module.rsplit("::").next().unwrap();
            n += 1;
            let found = src.iter().any(|(stem, text)| (stem == module || text.contains(&format!("mod {module}"))) && text.contains(&format!("fn {test}(")));
            if !found {
                missing.push(name.to_string());
            }
        }
    }
    assert!(n >= 20, "only {n} tests named");
    assert!(missing.is_empty(), "named in hazards.md but not found: {missing:?}");
}
