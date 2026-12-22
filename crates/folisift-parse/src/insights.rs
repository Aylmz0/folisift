//! Opt-in LiteParse depth report.
//!
//! Annotations, AcroForm fields, tagged structure, vector graphics, image
//! references and per-page complexity are expensive and deliberately excluded
//! from the normal inventory. This module exposes them as a separate,
//! read-only diagnostics surface.

use std::path::Path;

use liteparse::{LiteParse, LiteParseConfig, OutputFormat};
use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::pdfium;

pub fn visual_evidence_report(pages: &[Value], total_pages: usize) -> Value {
    let mut items = Vec::new();
    let mut figure_pages = Vec::new();
    let mut table_pages = Vec::new();
    let mut chart_pages = Vec::new();
    for page in pages {
        let page_number = page["page"].as_u64().unwrap_or(0) as usize;
        let figures = page["figures"].as_u64().map_or_else(
            || page["figures"].as_array().map_or(0, Vec::len),
            |value| value as usize,
        );
        let image_refs = page["image_refs"].as_u64().map_or_else(
            || page["image_refs"].as_array().map_or(0, Vec::len),
            |value| value as usize,
        );
        let vectors = page["vector_graphics"].as_u64().unwrap_or(0) as usize;
        let complexity = &page["complexity"];
        let layout = &complexity["layout"];
        let ruled_tables = layout["ruled_table_count"].as_u64().unwrap_or(0) as usize;
        let text_tables = layout["text_table_run_count"].as_u64().unwrap_or(0) as usize;
        let table_likely = ruled_tables > 0 || text_tables > 0;
        let chart_likely = (figures > 0 || image_refs > 0)
            && (vectors > 0
                || complexity["reasons"].as_array().is_some_and(|reasons| {
                    reasons.iter().any(|reason| {
                        matches!(reason.as_str(), Some("dense-graphics" | "embedded-images"))
                    })
                }));
        if figures > 0 {
            figure_pages.push(page_number);
        }
        if table_likely {
            table_pages.push(page_number);
        }
        if chart_likely {
            chart_pages.push(page_number);
        }
        if figures > 0 || image_refs > 0 || vectors > 0 || table_likely || chart_likely {
            items.push(json!({
                "page": page_number,
                "chars": page["chars"],
                "figures": figures,
                "image_refs": image_refs,
                "vector_graphics": vectors,
                "ruled_table_count": ruled_tables,
                "text_table_run_count": text_tables,
                "table_likely": table_likely,
                "chart_likely": chart_likely,
                "needs_ocr": complexity["needs_ocr"],
                "reasons": complexity["reasons"],
            }));
        }
    }
    json!({
        "total_pages": total_pages,
        "parsed_pages": pages.len(),
        "figure_pages": figure_pages,
        "table_pages": table_pages,
        "chart_pages": chart_pages,
        "summary": {
            "figure_pages": figure_pages.len(),
            "table_pages": table_pages.len(),
            "chart_pages": chart_pages.len(),
            "items": items.len(),
        },
        "items": items,
        "policy": "advisory evidence; decide with visual-audit",
    })
}

/// Folisift-owned summary of LiteParse's document metadata. It never carries
/// the raw XMP packet; consumers that need it read the source with the CLI.
fn document_metadata_summary(meta: Option<&liteparse::types::DocumentMetadata>) -> Value {
    let Some(meta) = meta else {
        return Value::Null;
    };
    json!({
        "creation_date": meta.creation_date.as_deref(),
        "mod_date": meta.mod_date.as_deref(),
        "file_version": meta.file_version,
        "is_encrypted": meta.is_encrypted,
        "security_handler_revision": meta.security_handler_revision,
        "permissions": meta.permissions,
        "eof_section_count": meta.eof_section_count,
        "startxref_count": meta.startxref_count,
        "trailer_id_pair_differs": meta.trailer_id_pair_differs,
        "raw_file_size": meta.raw_file_size,
        "xmp_bytes": meta.xmp.as_ref().map(String::len),
        "xmp_truncated": meta.xmp_truncated,
        "signature_count": meta.signature_count,
        "signature_byte_range_reaches_eof": meta.signature_byte_range_reaches_eof,
    })
}

pub async fn extract_insights(
    path: &Path,
    ocr: bool,
    target_pages: Option<&str>,
    continue_on_page_error: bool,
) -> Result<Value> {
    extract_insights_with(path, ocr, None, "tur", target_pages, continue_on_page_error).await
}

pub async fn extract_insights_with(
    path: &Path,
    ocr: bool,
    ocr_server_url: Option<&str>,
    ocr_language: &str,
    target_pages: Option<&str>,
    continue_on_page_error: bool,
) -> Result<Value> {
    if ocr && !cfg!(feature = "ocr-tesseract") && ocr_server_url.is_none() {
        return Err(Error::OcrUnavailable {
            message: "build with `--features ocr-tesseract` or pass `--ocr-server-url` in the CLI; the MCP server stays network-free".to_string(),
        });
    }
    // LiteParse's Tesseract engine downloads missing traineddata. Resolve and
    // verify a local directory first so an explicit OCR request can never
    // trigger a runtime download.
    let local_tessdata = if ocr && ocr_server_url.is_none() {
        let tessdata = crate::ocr::default_tessdata_dir(Path::new(".")).ok_or_else(|| {
            Error::OcrUnavailable {
                message: "no local tessdata directory; set FOLISIFT_TESSDATA_DIR".to_string(),
            }
        })?;
        crate::ocr::verify_ocr_environment(&tessdata, ocr_language)?;
        Some(tessdata)
    } else {
        None
    };
    pdfium::init(None)?;
    let path_text = path.to_str().ok_or_else(|| Error::Parse {
        path: path.to_path_buf(),
        message: "source path is not valid UTF-8".to_string(),
    })?;
    let result = LiteParse::new(LiteParseConfig {
        ocr_enabled: ocr,
        ocr_language: ocr_language.to_string(),
        ocr_backend: Some(liteparse::config::OcrBackend::Tesseract),
        ocr_server_url: ocr_server_url.map(ToString::to_string),
        tessdata_path: local_tessdata.map(|path| path.display().to_string()),
        target_pages: target_pages.map(ToString::to_string),
        continue_on_page_error,
        output_format: OutputFormat::Json,
        extract_annotations: true,
        extract_form_fields: true,
        extract_structure_tree: true,
        extract_vector_graphics: true,
        extract_content_bounds: true,
        extract_document_metadata: true,
        extract_xfa_packets: true,
        preserve_very_small_text: true,
        extract_text_metadata: true,
        include_complexity: true,
        quiet: true,
        max_pages: 10_000,
        ..Default::default()
    })
    .parse(path_text)
    .await
    .map_err(|error| Error::Parse {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;

    let mut annotations_total = 0usize;
    let mut form_fields_total = 0usize;
    let pages = result
        .pages
        .iter()
        .map(|page| {
            let annotations = page.annotations.as_deref().unwrap_or_default();
            let form_fields = page.form_fields.as_deref().unwrap_or_default();
            annotations_total += annotations.len();
            form_fields_total += form_fields.len();
            json!({
                "page": page.page_number,
                "label": page.page_label,
                "chars": page.text.chars().count(),
                "content_bounds": page.content_bounds,
                "annotations": annotations,
                "form_fields": form_fields,
                "complexity": page.complexity,
                "structure_nodes": page.struct_nodes.len(),
                "structure_roles": page.struct_nodes.iter().map(|node| node.role.as_str()).collect::<Vec<_>>(),
                "image_refs": page.image_refs.len(),
                "image_refs_detail": page.image_refs.iter().map(|image| json!({
                    "id": image.id,
                    "bbox": {
                        "x": image.bbox.x,
                        "y": image.bbox.y,
                        "width": image.bbox.width,
                        "height": image.bbox.height,
                    },
                    "format": image.format,
                    "pixel_width": image.pixel_width,
                    "pixel_height": image.pixel_height,
                    "rotation": image.rotation,
                    "bits_per_pixel": image.bits_per_pixel,
                    "colorspace": image.colorspace,
                })).collect::<Vec<_>>(),
                "figures": page.figures.len(),
                "vector_graphics": page.vector_graphics.as_ref().map_or(0, |graphics| graphics.shapes.len() + graphics.lines.len()),
                "vector_shapes": page.vector_graphics.as_ref().map_or(0, |graphics| graphics.shapes.len()),
                "vector_lines": page.vector_graphics.as_ref().map_or(0, |graphics| graphics.lines.len()),
            })
        })
        .collect::<Vec<_>>();

    let visual_evidence = visual_evidence_report(&pages, result.total_pages as usize);
    let mut ocr_reasons = std::collections::BTreeMap::<String, usize>::new();
    let mut ocr_candidates = Vec::new();
    for page in &pages {
        let complexity = &page["complexity"];
        if complexity["needs_ocr"].as_bool() == Some(true) {
            let page_number = page["page"].as_u64().unwrap_or(0);
            let reasons = complexity["reasons"]
                .as_array()
                .map(|values| {
                    values
                        .iter()
                        .filter_map(|value| value.as_str().map(ToString::to_string))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            for reason in &reasons {
                *ocr_reasons.entry(reason.clone()).or_default() += 1;
            }
            ocr_candidates.push(json!({
                "page": page_number,
                "reasons": reasons,
                "needs_ocr": true,
            }));
        }
    }
    Ok(json!({
        "source": path.display().to_string(),
        "total_pages": result.total_pages,
        "parsed_pages": pages.len(),
        "annotations_total": annotations_total,
        "form_fields_total": form_fields_total,
        "form_type": result.form_type,
        "doc_meta": document_metadata_summary(result.doc_meta.as_ref()),
        "xfa_packets": result.xfa_packets.as_ref().map(|packets| packets.iter().map(|packet| json!({
            "index": packet.index,
            "name": packet.name,
            "content_length": packet.content_length,
        })).collect::<Vec<_>>()),
        "page_errors": result.page_errors,
        "pages": pages,
        "visual_evidence": visual_evidence,
        "ocr_evidence": {
            "policy": if ocr { "explicit-on" } else { "off; auto is explicit opt-in" },
            "pages_ocr": if ocr { pages.len() } else { 0 },
            "pages_skipped": if ocr { 0 } else { pages.len() },
            "candidates": ocr_candidates,
            "reasons": ocr_reasons,
            "manual_review": true,
            "note": "OCR is advisory; text-layer pages are skipped unless explicitly enabled.",
        },
        "policy": {
            "read_only": true,
            "ocr": ocr,
            "target_pages": target_pages,
            "continue_on_page_error": continue_on_page_error,
            "writes_files": false,
            "note": "Annotations/forms/structure/vector/complexity are diagnostics, not coverage inputs."
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_summary_is_absent_without_liteparse_metadata() {
        assert_eq!(document_metadata_summary(None), Value::Null);
    }

    #[tokio::test]
    async fn reports_structural_depth_for_the_fixture() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/pdf/blocks.pdf");
        let value = extract_insights(&path, false, None, false)
            .await
            .expect("insights");
        assert!(value["doc_meta"].is_object());
        assert!(value["xfa_packets"].is_array());
        let page = &value["pages"][0];
        assert!(page.get("content_bounds").is_some());
        assert!(page["structure_roles"].is_array());
        assert!(page.get("vector_shapes").is_some());
        assert!(page.get("vector_lines").is_some());
    }

    #[cfg(not(feature = "ocr-tesseract"))]
    #[tokio::test]
    async fn ocr_without_feature_or_server_is_structured() {
        let error = extract_insights(Path::new("missing.pdf"), true, None, false)
            .await
            .expect_err("OCR must be unavailable");
        assert!(error.to_string().starts_with("OCR_UNAVAILABLE:"));
        assert!(error.to_string().contains("ocr-tesseract"));
    }
}
