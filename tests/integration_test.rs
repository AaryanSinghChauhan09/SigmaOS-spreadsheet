//! Integration tests for SigmaOS-spreadsheet — file-level load/eval/save.

use sigmaos_spreadsheet_lib::{parse_ref, Sheet, Value};
use std::path::PathBuf;

fn tmp_file(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "sigmaos-spreadsheet-test-{}-{}",
        std::process::id(),
        name
    ));
    let _ = std::fs::remove_file(&p);
    p
}

#[test]
fn load_and_eval_file() {
    let path = tmp_file("basic.csv");
    std::fs::write(&path, "a,b\n1,2\n=SUM(A2:B2)\n").unwrap();
    let s = Sheet::load(path.to_str().unwrap()).unwrap();
    assert_eq!(s.eval_cell(2, 0).unwrap(), Value::Number(3.0));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn save_roundtrip_preserves_formulas() {
    let path = tmp_file("rt.csv");
    std::fs::write(&path, "x\n=1+2\n").unwrap();
    let s = Sheet::load(path.to_str().unwrap()).unwrap();
    let out = tmp_file("rt-out.csv");
    s.save(out.to_str().unwrap()).unwrap();
    let csv = std::fs::read_to_string(&out).unwrap();
    assert!(csv.contains("=1+2"));
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&out);
}

#[test]
fn set_then_eval() {
    let path = tmp_file("set.csv");
    std::fs::write(&path, "1\n=A1*10\n").unwrap();
    let mut s = Sheet::load(path.to_str().unwrap()).unwrap();
    s.set_field(0, 0, "5");
    assert_eq!(s.eval_cell(1, 0).unwrap(), Value::Number(50.0));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn cycle_reported() {
    let path = tmp_file("cycle.csv");
    std::fs::write(&path, "=B1,=A1\n").unwrap();
    let s = Sheet::load(path.to_str().unwrap()).unwrap();
    let errs = s.recalc_errors();
    assert!(!errs.is_empty());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn missing_file_errors() {
    assert!(Sheet::load("/nonexistent/sigmaos-spreadsheet-nope.csv").is_err());
}

#[test]
fn ref_parsing_public() {
    assert_eq!(parse_ref("Z9"), Some((8, 25)));
    assert_eq!(parse_ref("not-a-ref"), None);
}
