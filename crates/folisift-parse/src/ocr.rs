//! Local-only OCR sidecar generation.
//!
//! MCP never calls this module. The CLI opts in explicitly, verifies the local
//! Tesseract executable and traineddata, and writes a bounded JSON sidecar.

use std::path::{Path, PathBuf};
use std::process::Command;

use blake3::Hasher;
use liteparse::{LiteParse, LiteParseConfig, OutputFormat};
use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::pdfium;

pub const OCR_SIDECAR_SCHEMA_VERSION: u32 = 1;
pub const OCR_PREPROCESSING_VERSION: &str = "ocr-preprocess-v1";
pub const OCR_RENDERER_VERSION: &str = "liteparse-2.26-viewport-v1";
pub const OCR_PDFIUM_VERSION: &str = "liteparse-pdfium-1.19";

/// Languages accepted by [`verify_ocr_environment`], split from `tur+eng`.
pub fn parse_ocr_languages(language: &str) -> Result<Vec<&str>> {
    let languages = language.split('+').collect::<Vec<_>>();
    if languages.is_empty()
        || languages
            .iter()
            .any(|code| code.is_empty() || !code.chars().all(|c| c.is_ascii_alphanumeric()))
    {
        return Err(Error::OcrUnavailable {
            message: "invalid OCR language code".to_string(),
        });
    }
    Ok(languages)
}

/// Verify a local, non-downloaded Tesseract installation.
///
/// The engine is compiled into the binary through `tesseract-rs`; only the
/// traineddata files must exist locally. An external `tesseract` executable is
/// reported for diagnostics but is never required or run for OCR.
pub fn verify_ocr_environment(tessdata_path: &Path, language: &str) -> Result<Value> {
    let languages = parse_ocr_languages(language)?;
    let mut traineddata = Vec::new();
    for code in &languages {
        let path = tessdata_path.join(format!("{code}.traineddata"));
        if !path.is_file() {
            return Err(Error::OcrUnavailable {
                message: format!(
                    "missing {}; bundle verified tessdata locally, no runtime download",
                    path.display()
                ),
            });
        }
        traineddata.push(json!({
            "language": code,
            "path": path.display().to_string(),
            "blake3": read_digest(&path)?,
        }));
    }
    let binary = find_binary("tesseract");
    let engine_version = binary
        .as_ref()
        .and_then(|binary| Command::new(binary).arg("--version").output().ok())
        .filter(|output| output.status.success())
        .and_then(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .next()
                .map(|line| line.trim().to_string())
        })
        .unwrap_or_else(|| "tesseract-rs (compiled in)".to_string());
    let binary_hash = binary
        .as_ref()
        .and_then(|binary| read_digest(binary).ok())
        .unwrap_or_default();
    Ok(json!({
        "available": true,
        "engine": "tesseract",
        "engine_version": engine_version,
        "engine_binary": binary.as_ref().map(|binary| binary.display().to_string()),
        "engine_binary_hash": binary_hash,
        "language": language,
        "languages": languages,
        "tessdata_path": tessdata_path.display().to_string(),
        "tessdata_hash": traineddata.first().and_then(|entry| entry["blake3"].as_str()).unwrap_or_default(),
        "traineddata": traineddata,
        "network": false,
        "download": false,
    }))
}

/// First existing local tessdata directory, in precedence order.
///
/// `FOLISIFT_TESSDATA_DIR` wins, then the standard `TESSDATA_PREFIX`, then the
/// workspace's `data/tessdata`, the installed sidecar data and finally the
/// `tesseract-rs` build cache used by development builds. Nothing is ever
/// downloaded.
pub fn default_tessdata_dir(root: &Path) -> Option<PathBuf> {
    // Explicit settings are authoritative even when they are wrong, so
    // verification reports the missing file instead of silently using another
    // directory.
    if let Some(dir) = std::env::var_os("FOLISIFT_TESSDATA_DIR") {
        return Some(PathBuf::from(dir));
    }
    if let Some(prefix) = std::env::var_os("TESSDATA_PREFIX").map(PathBuf::from) {
        return Some(if prefix.join("tessdata").is_dir() {
            prefix.join("tessdata")
        } else {
            prefix
        });
    }
    let from_home = |suffix: &str| {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|home| home.join(suffix))
    };
    let mut candidates = vec![root.join("data/tessdata")];
    if let Some(parent) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        candidates.push(parent.join("tessdata"));
    }
    candidates
        .into_iter()
        .chain(from_home(".local/lib/folisift/tessdata"))
        .chain(from_home(".tesseract-rs/tessdata"))
        .find(|candidate| {
            candidate.is_dir()
                && std::fs::read_dir(candidate).is_ok_and(|entries| {
                    entries.filter_map(std::result::Result::ok).any(|entry| {
                        entry
                            .path()
                            .extension()
                            .is_some_and(|ext| ext == "traineddata")
                    })
                })
        })
}

fn find_binary(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

fn read_digest(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).map_err(|error| Error::Parse {
        path: path.to_path_buf(),
        message: format!("cannot hash OCR dependency: {error}"),
    })?;
    Ok(Hasher::new().update(&bytes).finalize().to_hex().to_string())
}

fn source_digest(path: &Path) -> Result<String> {
    read_digest(path)
}

/// Deterministic, sandbox-safe sidecar path for one source.
pub fn sidecar_path(guide_dir: &Path, source_id: &str, source_digest: &str) -> PathBuf {
    let safe = source_id
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    let short = source_digest.chars().take(12).collect::<String>();
    guide_dir
        .join("data/ocr")
        .join(format!("{safe}-{short}.json"))
}

/// Read a bounded view of a sidecar without ever running OCR.
pub fn read_sidecar(path: &Path, max_pages: usize) -> Result<Value> {
    let text = std::fs::read_to_string(path).map_err(|error| Error::Parse {
        path: path.to_path_buf(),
        message: format!("OCR sidecar unavailable: {error}"),
    })?;
    let mut value: Value = serde_json::from_str(&text).map_err(|error| Error::Parse {
        path: path.to_path_buf(),
        message: format!("OCR sidecar is corrupt: {error}"),
    })?;
    if value["schema_version"] != OCR_SIDECAR_SCHEMA_VERSION {
        return Err(Error::Parse {
            path: path.to_path_buf(),
            message: "unsupported OCR sidecar schema".to_string(),
        });
    }
    if value["pages"].as_array().is_some() {
        let total = value["pages"].as_array().map_or(0, Vec::len);
        if let Some(pages) = value["pages"].as_array_mut() {
            pages.truncate(max_pages);
        }
        value["pages_truncated"] = json!(total > max_pages);
        value["pages_returned"] = json!(total.min(max_pages));
    }
    Ok(value)
}

fn requires_manual_review(text: &str) -> bool {
    let lower = text.to_lowercase();
    text.chars().any(|character| character.is_ascii_digit())
        || lower.contains("madde")
        || lower.contains("kanun")
        || lower.contains("tarih")
        || lower.contains("date")
        || lower.contains("law")
        || lower.contains("%")
        || lower.contains("kg")
        || lower.contains("km")
}

/// Build a sidecar from a source PDF with OCR enabled.
///
/// `tessdata_path` must point at the verified directory containing
/// `<language>.traineddata`. Auto-download is never enabled.
pub async fn build_ocr_sidecar(
    source: &Path,
    content_digest: Option<&str>,
    pages: Option<&str>,
    language: &str,
    tessdata_path: &Path,
    dpi: u32,
) -> Result<Value> {
    if !cfg!(feature = "ocr-tesseract") {
        return Err(Error::OcrUnavailable {
            message: "build folisift-cli with --features ocr-tesseract for local OCR".to_string(),
        });
    }
    let environment = verify_ocr_environment(tessdata_path, language)?;
    pdfium::init(None)?;
    let source_text = source.to_str().ok_or_else(|| Error::Parse {
        path: source.to_path_buf(),
        message: "source path is not valid UTF-8".to_string(),
    })?;
    let result = LiteParse::new(LiteParseConfig {
        ocr_enabled: true,
        ocr_language: language.to_string(),
        ocr_backend: Some(liteparse::config::OcrBackend::Tesseract),
        dpi: Some(dpi as f32),
        ocr_server_url: None,
        tessdata_path: Some(tessdata_path.display().to_string()),
        target_pages: pages.map(ToString::to_string),
        continue_on_page_error: true,
        output_format: OutputFormat::Json,
        extract_text_metadata: true,
        include_complexity: false,
        quiet: true,
        max_pages: 10_000,
        ..Default::default()
    })
    .parse(source_text)
    .await
    .map_err(|error| Error::Parse {
        path: source.to_path_buf(),
        message: format!("OCR failed: {error}"),
    })?;

    let mut pages_out = Vec::new();
    let mut pages_ocr = 0usize;
    for page in &result.pages {
        let lines = page
            .text_items
            .iter()
            .map(|item| {
                json!({
                    "text": item.text,
                    "bbox": {
                        "x": f64::from(item.x),
                        "y": f64::from(item.y),
                        "width": f64::from(item.width),
                        "height": f64::from(item.height),
                        "rotation": f64::from(item.rotation),
                    },
                    "confidence": item.confidence,
                    "font": item.font_name,
                })
            })
            .collect::<Vec<_>>();
        let words = page
            .text_items
            .iter()
            .flat_map(|item| item.words.iter().map(move |word| (item, word)))
            .map(|(item, word)| {
                json!({
                    "text": word.text,
                    "bbox": {
                        "x": f64::from(word.x),
                        "y": f64::from(word.y),
                        "width": f64::from(word.width),
                        "height": f64::from(word.height),
                    },
                    "confidence": item.confidence,
                })
            })
            .collect::<Vec<_>>();
        let confidence = page
            .text_items
            .iter()
            .filter_map(|item| item.confidence)
            .fold((0.0f64, 0usize), |(sum, count), value| {
                (sum + f64::from(value), count + 1)
            });
        let confidence = if confidence.1 == 0 {
            None
        } else {
            Some(confidence.0 / confidence.1 as f64)
        };
        let status = if page.text.trim().is_empty() {
            "skipped"
        } else {
            pages_ocr += 1;
            "ocr"
        };
        pages_out.push(json!({
            "page": page.page_number,
            "width": page.page_width,
            "height": page.page_height,
            "status": status,
            "text": page.text,
            "lines": lines,
            "words": words,
            "confidence": confidence,
            "manual_review": requires_manual_review(&page.text),
        }));
    }
    let pages_requested = page_count(pages);
    let pages_attempted = result.pages.len();
    let pages_failed = result.page_errors.len();
    Ok(json!({
        "schema_version": OCR_SIDECAR_SCHEMA_VERSION,
        "source_id": source
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or_default(),
        "source": source.display().to_string(),
        "source_digest": source_digest(source)?,
        "guide_content_digest": content_digest,
        "engine": environment["engine"],
        "engine_version": environment["engine_version"],
        "engine_binary": environment["engine_binary"],
        "engine_binary_hash": environment["engine_binary_hash"],
        "language": language,
        "tessdata_path": environment["tessdata_path"],
        "tessdata_hash": environment["tessdata_hash"],
        "dpi": dpi,
        "psm": 6,
        "preprocessing_version": OCR_PREPROCESSING_VERSION,
        "renderer_version": OCR_RENDERER_VERSION,
        "pdfium_version": OCR_PDFIUM_VERSION,
        "pages": pages_out,
        "pages_requested": pages_requested,
        "pages_attempted": pages_attempted,
        "pages_ocr": pages_ocr,
        "pages_skipped": pages_attempted.saturating_sub(pages_ocr),
        "pages_failed": pages_failed,
        "page_errors": result.page_errors,
        "policy": "untrusted OCR evidence; all critical values require human review",
    }))
}

fn page_count(pages: Option<&str>) -> usize {
    let Some(pages) = pages else {
        return 0;
    };
    pages
        .split(',')
        .filter_map(|part| {
            let (start, end) = part.split_once('-').unwrap_or((part, part));
            let start = start.trim().parse::<usize>().ok()?;
            let end = end.trim().parse::<usize>().ok()?;
            Some(end.saturating_sub(start) + 1)
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_tessdata_is_unavailable_without_download() {
        let dir = tempfile::tempdir().expect("tempdir");
        let error = verify_ocr_environment(dir.path(), "tur").expect_err("unavailable");
        assert!(error.to_string().contains("OCR_UNAVAILABLE"));
        assert!(error.to_string().contains("no runtime download"));
    }

    #[test]
    fn bad_language_is_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        let error = verify_ocr_environment(dir.path(), "../tur").expect_err("invalid");
        assert!(error.to_string().contains("invalid OCR language"));
        for value in ["", "tur+", "+eng", "tur+../eng"] {
            assert!(parse_ocr_languages(value).is_err(), "{value:?}");
        }
    }

    #[test]
    fn composite_languages_require_every_traineddata() {
        assert_eq!(
            parse_ocr_languages("tur+eng").expect("valid"),
            vec!["tur", "eng"]
        );
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("tur.traineddata"), b"tur").expect("write tur");
        let error = verify_ocr_environment(dir.path(), "tur+eng").expect_err("missing eng");
        assert!(error.to_string().contains("eng.traineddata"));
        std::fs::write(dir.path().join("eng.traineddata"), b"eng").expect("write eng");
        let value = verify_ocr_environment(dir.path(), "tur+eng").expect("local tessdata");
        assert_eq!(value["available"], true);
        assert_eq!(value["network"], false);
        assert_eq!(value["download"], false);
        assert_eq!(value["languages"], json!(["tur", "eng"]));
    }

    #[test]
    fn page_count_handles_lists_and_ranges() {
        assert_eq!(page_count(Some("1-3,5,8-10")), 7);
        assert_eq!(page_count(None), 0);
    }

    #[test]
    fn numeric_and_legal_text_requires_review() {
        assert!(requires_manual_review("Madde 12, 2026"));
        assert!(requires_manual_review("%% 15 artış"));
        assert!(!requires_manual_review("Sözcükler ve kavramlar."));
    }
}
