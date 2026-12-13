//! Compares xsender's file reading with gSender's own reading of gSender's
//! example files (.refs/gsender/examples/gcode).
//!
//! `tests/data/gsender-oracle.json` is produced by running gSender's
//! GCodeVirtualizer: `scripts/gsender-oracle/run.sh`. The example files come
//! from `scripts/fetch-refs.sh all`.

use serde_json::Value;
use std::path::PathBuf;
use xsender_gcode::{analyze, AnalyzeOptions};

const TOL: f64 = 1e-3; // mm

/// Files where gSender's box is wrong and xsender deliberately differs.
/// These files write a space between the letter and its number (`G00 Z 5.0000`).
/// Grbl and grblHAL ignore spaces and run these moves; gSender's line scanner
/// does not read them, so it reports an empty box. Line counts still must match.
const GSENDER_MISREADS_SPACED_WORDS: &[&str] = &["longmill-line_M0.nc", "longmill-line_invalid_gcode.nc"];

#[test]
fn line_counts_and_bounds_match_gsender() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let examples = root.join(".refs/gsender/examples/gcode");
    assert!(examples.is_dir(), "gSender examples missing: run scripts/fetch-refs.sh all");
    let oracle: serde_json::Map<String, Value> =
        serde_json::from_str(&std::fs::read_to_string(root.join("crates/xsender-gcode/tests/data/gsender-oracle.json")).unwrap()).unwrap();
    assert!(oracle.len() >= 80, "oracle covers {} files", oracle.len());

    let mut bad = Vec::new();
    let mut inch_files = 0;
    for (name, g) in &oracle {
        let bytes = std::fs::read(examples.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let text = String::from_utf8_lossy(&bytes);
        let a = analyze(&text, &AnalyzeOptions::default());
        let i = &a.info;
        let total = g["total"].as_u64().unwrap() as usize;
        if i.total_lines != total {
            bad.push(format!("{name}: lines xsender {} gSender {total}", i.total_lines));
        }
        let b = &i.gsender_bbox;
        // xsender refuses a program in inches and reads its numbers as they are;
        // gSender turns them into mm. The shape must still be the same.
        let scale = if i.inches_at.is_some() { 25.4 } else { 1.0 };
        inch_files += usize::from(i.inches_at.is_some());
        if GSENDER_MISREADS_SPACED_WORDS.contains(&name.as_str()) {
            assert_eq!(g["bbox"]["max"]["x"].as_f64(), Some(0.0), "{name}: gSender now reads it; remove the exception");
            assert!(text.contains("G00 Z 5.0000"), "{name}: spaced words expected");
            assert!(b.max[0] > 300.0, "{name}: xsender reads the spaced moves");
            continue;
        }
        for (k, ax) in ["x", "y", "z"].iter().enumerate() {
            let gmin = g["bbox"]["min"][ax].as_f64().unwrap();
            let gmax = g["bbox"]["max"][ax].as_f64().unwrap();
            if (b.min[k] * scale - gmin).abs() > TOL || (b.max[k] * scale - gmax).abs() > TOL {
                bad.push(format!("{name}: {ax} xsender [{:.4}, {:.4}] gSender [{gmin:.4}, {gmax:.4}]", b.min[k], b.max[k]));
            }
        }
    }
    eprintln!("compared {} files with gSender", oracle.len());
    assert_eq!(inch_files, 11, "programs in inches among the examples");
    assert!(bad.is_empty(), "{} differences:\n{}", bad.len(), bad.join("\n"));
}
