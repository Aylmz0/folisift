use std::path::Path;

use folisift_core::StyleProfile;
use folisift_parse::AuditConfig;
use folisift_render::{RenderOptions, render};

const FONT: &str = "../../templates/fonts/Inter-Regular.ttf";

const REPORT: &str = r#"---
title: "Offline Typst report"
language: en
date: "2024-06-01"
author: "Folisift Studio"
keywords: [typst, report, offline]
---

::: toc title="Contents"
:::

::: chapter part="1" title="Summary" toc="Summary"
:::

## Summary

This report demonstrates the general publication pack. It renders a pinned
date, a native math block, a footnote reference,[^1] a two-column callout, a
figure grid and a table without needing `source_scope`.

$$ E = m c^2 $$

[^1]: The footnote is rendered at the reference, not at the definition.

## Introduction

::: note label="Reading note" columns="2"
The left column carries context. The right column carries the consequence:
the audit checks the rendered artifact, not a lecture coverage list.
:::

## Background

| Input | Rule |
|---|---|
| Fonts | Allow-listed local directories only |
| Date | Explicit or deterministic fallback |
| Structure | `report` has no course coverage gate |

## Method

::: figure-grid columns="2"
::: figure src="assets/one.svg" source="PD0, s. 1" alt="A blue panel comparing the first configuration" caption="First panel" width="100%"
:::
::: figure src="assets/two.svg" source="PD0, s. 2" alt="A teal panel comparing the second configuration" caption="Second panel" width="100%"
:::
:::

## Findings

The block below is display math and must survive the Markdown renderer:

$$ sum_(i=1)^n i = (n (n + 1)) / 2 $$

## Discussion

::: critical label="Limit"
A PDF/UA check is opt-in; the default output is still tagged.
:::

## Recommendations

- Keep font files out of git.
- Pin the date in config or frontmatter.
"#;

fn write_assets(root: &Path) {
    let assets = root.join("assets");
    std::fs::create_dir_all(&assets).expect("assets");
    for (name, colour) in [("one.svg", "#1D4ED8"), ("two.svg", "#0F766E")] {
        std::fs::write(
            assets.join(name),
            format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 40"><rect width="100" height="40" fill="{colour}"/></svg>"##
            ),
        )
        .expect("svg");
    }
    let fonts = root.join("styles/fonts/studio");
    std::fs::create_dir_all(&fonts).expect("fonts");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join(FONT),
        fonts.join("Inter-Regular.ttf"),
    )
    .expect("copy font");
    // Typst needs a font with a MATH table for `$...$`. The embedded text
    // faces have none, so the test supplies Typst's own bundled fonts from the
    // dev-dependency; nothing is committed.
    let math = root.join("styles/fonts/math");
    std::fs::create_dir_all(&math).expect("math fonts");
    for (index, data) in typst_assets::fonts().enumerate() {
        let extension = if data.starts_with(b"OTTO") || data.starts_with(b"true") {
            "otf"
        } else if data.starts_with(&[0, 1, 0, 0]) || data.starts_with(b"ttcf") {
            "ttf"
        } else {
            continue;
        };
        std::fs::write(math.join(format!("asset-{index}.{extension}")), data).expect("math font");
    }
    std::fs::write(
        root.join("styles/fonts/report-local.json"),
        r#"{
  "schema_version": 1,
  "id": "report-local",
  "name": "Report local",
  "status": "local",
  "body": "Inter",
  "heading": "Inter",
  "mono": "Noto Sans Mono",
  "use": "Integration fixture."
}"#,
    )
    .expect("pairing");
    let clean_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../styles/clean/style.json");
    let mut clean: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(clean_path).expect("clean style"))
            .expect("clean json");
    clean["supported_fonts"]
        .as_array_mut()
        .expect("supported fonts")
        .push(serde_json::Value::String("report-local".to_string()));
    std::fs::create_dir_all(root.join("styles/clean")).expect("clean dir");
    std::fs::write(
        root.join("styles/clean/style.json"),
        serde_json::to_string_pretty(&clean).expect("clean style json"),
    )
    .expect("clean style");
}

#[test]
fn a_report_renders_with_local_fonts_math_footnotes_and_a_figure_grid() {
    let root = tempfile::tempdir().expect("tempdir");
    write_assets(root.path());
    let profile = StyleProfile {
        aesthetic: "clean".to_string(),
        structure: "report".to_string(),
        fonts: "report-local".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        domain: "general".to_string(),
        ..StyleProfile::default()
    };
    let font_dirs = vec![
        root.path().join("styles/fonts/studio"),
        root.path().join("styles/fonts/math"),
    ];
    let keywords = vec!["typst".to_string(), "report".to_string()];
    let rendered = render(
        REPORT,
        &RenderOptions {
            guide_root: root.path(),
            title: "Fallback",
            subtitle: "",
            course: "",
            language: "en",
            sources: &[],
            style: Some(&profile),
            styles_root: Some(root.path()),
            cache_dir: None,
            font_dirs: &font_dirs,
            date: Some("2024-06-01"),
            author: Some("Folisift Studio"),
            keywords: &keywords,
            pdf_ua: false,
        },
    )
    .expect("report render");
    assert!(rendered.pdf.starts_with(b"%PDF-"));
    assert!(rendered.pages >= 2, "pages: {}", rendered.pages);

    let output = root.path().join("report.pdf");
    std::fs::write(&output, &rendered.pdf).expect("write pdf");
    let audit = folisift_parse::audit_pdf_with_config(&output, None, AuditConfig::default())
        .expect("audit");
    assert!(audit.tagged, "report must be a tagged PDF");
    assert!(audit.bookmarks > 0, "report must have PDF bookmarks");
    assert!(
        audit.internal_links > 0,
        "the report TOC must contain internal links"
    );
    assert_eq!(audit.missing_glyphs, 0, "{:?}", audit.missing_glyph_details);
    assert!(
        audit.overflow_pages.is_empty(),
        "{:?}",
        audit.overflow_pages
    );
    assert!(audit.issues.is_empty(), "{:?}", audit.issues);
    assert!(audit.passed, "{:?}", audit.issues);
}

#[test]
fn a_report_rejects_a_local_pairing_whose_family_is_absent() {
    let root = tempfile::tempdir().expect("tempdir");
    write_assets(root.path());
    std::fs::write(
        root.path().join("styles/fonts/report-local.json"),
        r#"{
  "schema_version": 1,
  "id": "report-local",
  "name": "Report local",
  "status": "local",
  "body": "Missing Display Family",
  "heading": "Missing Display Family",
  "mono": "Noto Sans Mono",
  "use": "Rejection fixture."
}"#,
    )
    .expect("pairing");
    let profile = StyleProfile {
        aesthetic: "clean".to_string(),
        structure: "report".to_string(),
        fonts: "report-local".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        domain: "general".to_string(),
        ..StyleProfile::default()
    };
    let error = render(
        REPORT,
        &RenderOptions {
            guide_root: root.path(),
            title: "Fallback",
            subtitle: "",
            course: "",
            language: "en",
            sources: &[],
            style: Some(&profile),
            styles_root: Some(root.path()),
            cache_dir: None,
            font_dirs: &[],
            date: None,
            author: None,
            keywords: &[],
            pdf_ua: false,
        },
    )
    .expect_err("missing family");
    assert!(
        error.to_string().contains("Missing Display Family"),
        "{error}"
    );
}
