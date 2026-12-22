use std::path::Path;

use folisift_render::{RenderOptions, render};

#[test]
fn renders_a_minimal_paper_document() {
    let root = tempfile::tempdir().expect("tempdir");
    let content = r#"---
title: "Test Kılavuzu"
subtitle: "Faz 3"
course: "BMÜ325"
sources: [PD0]
language: tr
---

# Bölüm 0

## 0.1 Giriş

Türkçe karakter: ğüşıöç.

::: definition
**Tanım:** deneme.
:::

| A | B |
|---|---|
| 1 | 2 |
"#;
    let rendered = render(
        content,
        &RenderOptions {
            guide_root: Path::new(root.path()),
            title: "Fallback",
            subtitle: "",
            course: "",
            language: "tr",
            sources: &["PD0".to_string()],
            style: None,
            styles_root: None,
            cache_dir: None,
            font_dirs: &[],
            date: None,
            author: None,
            keywords: &[],
            pdf_ua: false,
        },
    )
    .expect("render");
    assert!(rendered.pages >= 2);
    assert!(rendered.pdf.starts_with(b"%PDF-"));
    assert!(rendered.warnings.is_empty());
}

#[test]
fn an_explicit_date_is_deterministic_and_changes_the_pdf() {
    let root = tempfile::tempdir().expect("tempdir");
    let content =
        "---\ntitle: \"Date\"\nlanguage: en\nsources: [PD0]\n---\n\n# Bölüm\n\n## Giriş\n\nText.\n";
    let render_with = |date: Option<&str>| {
        render(
            content,
            &RenderOptions {
                guide_root: Path::new(root.path()),
                title: "Fallback",
                subtitle: "",
                course: "",
                language: "en",
                sources: &[],
                style: None,
                styles_root: None,
                cache_dir: None,
                font_dirs: &[],
                date,
                author: None,
                keywords: &[],
                pdf_ua: false,
            },
        )
        .expect("render")
    };
    let pinned = render_with(Some("2024-01-01"));
    let same = render_with(Some("2024-01-01"));
    let other = render_with(Some("2025-01-01"));
    let fallback = render_with(None);
    let fallback_again = render_with(None);
    assert_eq!(pinned.pdf, same.pdf);
    assert_ne!(pinned.pdf, other.pdf);
    assert_eq!(fallback.pdf, fallback_again.pdf);
}

#[test]
fn pdf_ua_is_opt_in() {
    let root = tempfile::tempdir().expect("tempdir");
    let content = "---\ntitle: \"UA\"\nlanguage: en\nsources: [PD0]\n---\n\n# Chapter\n\n## Introduction\n\nPlain text.\n";
    let profile = folisift_core::StyleProfile {
        aesthetic: "clean".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        ..folisift_core::StyleProfile::default()
    };
    let rendered = render(
        content,
        &RenderOptions {
            guide_root: Path::new(root.path()),
            title: "Fallback",
            subtitle: "",
            course: "",
            language: "en",
            sources: &[],
            style: Some(&profile),
            styles_root: None,
            cache_dir: None,
            font_dirs: &[],
            date: None,
            author: None,
            keywords: &[],
            pdf_ua: true,
        },
    )
    .expect("PDF/UA render");
    assert!(rendered.pdf.starts_with(b"%PDF-"));
}

#[test]
fn frontmatter_date_wins_over_the_config_date() {
    let root = tempfile::tempdir().expect("tempdir");
    let base = "---\ntitle: \"Date\"\nlanguage: en\nsources: [PD0]\n---\n\n## Giriş\n\nText.\n";
    let with_frontmatter = "---\ntitle: \"Date\"\nlanguage: en\nsources: [PD0]\ndate: 2023-03-03\n---\n\n## Giriş\n\nText.\n";
    let render_with = |content: &str, date: Option<&str>| {
        render(
            content,
            &RenderOptions {
                guide_root: Path::new(root.path()),
                title: "Fallback",
                subtitle: "",
                course: "",
                language: "en",
                sources: &[],
                style: None,
                styles_root: None,
                cache_dir: None,
                font_dirs: &[],
                date,
                author: None,
                keywords: &[],
                pdf_ua: false,
            },
        )
        .expect("render")
    };
    let config_date = render_with(base, Some("2024-01-01"));
    let frontmatter_date = render_with(with_frontmatter, Some("2024-01-01"));
    assert_ne!(config_date.pdf, frontmatter_date.pdf);
}
