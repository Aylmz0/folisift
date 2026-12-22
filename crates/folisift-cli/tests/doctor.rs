use std::path::Path;
use std::process::Command;

/// OCR is advisory and CLI-only. `doctor` may say it is unavailable in this
/// build, but it must never advertise a server, a network call or a download.
#[test]
fn doctor_reports_ocr_as_local_and_network_free() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(env!("CARGO_BIN_EXE_folisift"))
        .arg("doctor")
        .current_dir(&root)
        .output()
        .expect("run doctor");
    let value: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("doctor JSON on stdout");
    let checks = value["checks"].as_array().expect("checks");
    let ocr = checks
        .iter()
        .find(|check| check["name"] == "ocr")
        .expect("ocr check");
    assert_eq!(ocr["ok"], true);
    assert_eq!(ocr["required"], false);
    assert_eq!(ocr["network"], false);
    assert_eq!(ocr["download"], false);
    assert_eq!(ocr["server_url"], false);
    assert_eq!(ocr["binary_required"], false);
    let mode = ocr["mode"].as_str().expect("mode");
    assert!(
        matches!(mode, "disabled" | "local-tesseract-sidecar"),
        "{mode}"
    );
}
