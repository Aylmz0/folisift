use std::path::Path;
use std::process::Command;

fn fixture_pdf() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/pdf/blocks.pdf")
}

#[test]
fn inspects_an_ad_hoc_pdf_without_a_guide_bundle() {
    let root = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(root.path().join("sources")).expect("sources");
    std::fs::copy(fixture_pdf(), root.path().join("sources/adhoc.pdf")).expect("fixture");

    let output = Command::new(env!("CARGO_BIN_EXE_folisift"))
        .args([
            "--root",
            root.path().to_str().expect("root"),
            "read-source",
            "--source",
            "sources/adhoc.pdf",
            "--pages",
            "1",
        ])
        .output()
        .expect("read source");
    assert!(
        output.status.success(),
        "standalone read-source failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).expect("read JSON");
    assert!(
        value["returned_pages"].as_u64().unwrap_or_default() >= 1,
        "{value}"
    );
    assert!(
        !root.path().join("guides").exists(),
        "standalone inspection must not need a guides/<slug> bundle"
    );
}

#[test]
fn rejects_an_ad_hoc_pdf_outside_the_root_with_a_next_step() {
    let root = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(root.path().join("sources")).expect("sources");
    let outside = tempfile::tempdir().expect("outside");
    let pdf = outside.path().join("adhoc.pdf");
    std::fs::copy(fixture_pdf(), &pdf).expect("fixture");

    let output = Command::new(env!("CARGO_BIN_EXE_folisift"))
        .args([
            "--root",
            root.path().to_str().expect("root"),
            "read-source",
            "--source",
            pdf.to_str().expect("pdf"),
        ])
        .output()
        .expect("read source");
    assert!(!output.status.success(), "an escaping path must fail");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("workspace root"), "{stderr}");
    assert!(stderr.contains("adhoc.pdf"), "{stderr}");
    assert!(
        stderr.contains("--root") && stderr.contains("sources/"),
        "missing next step: {stderr}"
    );
}
