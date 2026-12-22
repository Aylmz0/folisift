use std::path::Path;

use folisift_core::StyleProfile;
use folisift_render::{RenderOptions, content_hash, render, styles};

const SAMPLE: &str = include_str!("../../../tests/fixtures/style-sample.md");

fn options(style: &StyleProfile) -> RenderOptions<'_> {
    RenderOptions {
        guide_root: Path::new("."),
        title: "Fallback",
        subtitle: "",
        course: "",
        language: "en",
        sources: &[],
        style: Some(style),
        styles_root: None,
        cache_dir: None,
        font_dirs: &[],
        date: None,
        author: None,
        keywords: &[],
        pdf_ua: false,
    }
}

#[test]
fn paper_and_clean_share_the_content_hash() {
    let paper = StyleProfile {
        aesthetic: "paper".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        ..StyleProfile::default()
    };
    let clean = StyleProfile {
        aesthetic: "clean".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        domain: "cs".to_string(),
        ..StyleProfile::default()
    };
    let paper_pdf = render(SAMPLE, &options(&paper)).expect("paper render");
    let clean_pdf = render(SAMPLE, &options(&clean)).expect("clean render");
    assert!(paper_pdf.pdf.starts_with(b"%PDF-"));
    assert!(clean_pdf.pdf.starts_with(b"%PDF-"));
    assert_eq!(paper_pdf.content_hash, clean_pdf.content_hash);
    assert_eq!(paper_pdf.content_hash, content_hash(SAMPLE));
    assert_ne!(paper_pdf.pdf, clean_pdf.pdf);
    assert!(paper_pdf.pages >= 4);
    assert!(clean_pdf.pages >= 4);
}

#[test]
fn palette_and_font_choices_are_independent_layers() {
    let base = StyleProfile {
        aesthetic: "revision".to_string(),
        structure: "a-g".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        fonts: "technical".to_string(),
        ..StyleProfile::default()
    };
    let warm = render(SAMPLE, &options(&base)).expect("warm render");
    let sage = StyleProfile {
        palette: "forest-sage".to_string(),
        ..base.clone()
    };
    let sage = render(SAMPLE, &options(&sage)).expect("sage render");
    assert!(warm.pdf.starts_with(b"%PDF-"));
    assert!(sage.pdf.starts_with(b"%PDF-"));
    assert_ne!(warm.pdf, sage.pdf);
    assert_eq!(warm.pages, sage.pages);

    let unsupported = StyleProfile {
        aesthetic: "accessible".to_string(),
        palette: "berry".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        ..StyleProfile::default()
    };
    assert!(render(SAMPLE, &options(&unsupported)).is_err());
}

#[test]
fn renders_a_captioned_table() {
    let root = tempfile::tempdir().expect("tempdir");
    let content = r#"---
title: "Table test"
language: en
sources: [PD0]
---

::: chapter part="B" title="Tables" toc="Tables"
:::

::: table caption="Compilation vs interpretation" source="PD0, s. 106" widths="35,65" id="tab-compilation"
| Criterion | Meaning |
|---|---|
| Compilation | Code is generated once. |
| Interpretation | Each statement is translated at run time. |
:::
"#;
    for aesthetic in ["paper", "clean"] {
        let profile = StyleProfile {
            aesthetic: aesthetic.to_string(),
            language: "en".to_string(),
            source_language: "en".to_string(),
            ..StyleProfile::default()
        };
        let mut options = options(&profile);
        options.guide_root = root.path();
        options.cache_dir = None;
        let rendered = render(content, &options).expect("table render");
        assert!(rendered.pdf.starts_with(b"%PDF-"), "{aesthetic}");
        assert!(rendered.pages >= 1, "{aesthetic}");
    }
}

#[test]
fn embeds_a_prebuilt_diagram_and_rejects_inline_blocks() {
    use folisift_render::diagram::{
        D2_VERSION, DiagramManifest, DiagramSpec, Edge, Node, POSTPROCESS_VERSION,
        SPEC_SCHEMA_VERSION,
    };

    let root = tempfile::tempdir().expect("tempdir");
    let spec = DiagramSpec {
        schema_version: SPEC_SCHEMA_VERSION,
        id: "pipeline".to_string(),
        kind: "flow".to_string(),
        title: "Compiler pipeline".to_string(),
        caption: "Source program flows through analysis to generated code.".to_string(),
        alt: "Source program flows through lexical, syntax and code generation stages.".to_string(),
        source: "PD0, s. 35".to_string(),
        direction: Some("right".to_string()),
        layout: "tala".to_string(),
        aspect_ratio: None,
        allow_page_span: false,
        width: None,
        height: None,
        max_width: None,
        max_height: None,
        fit: None,
        grid: None,
        vars: std::collections::BTreeMap::new(),
        imports: Vec::new(),
        class_styles: std::collections::BTreeMap::new(),
        sketch: false,
        label_format: None,
        spacing: None,
        nodes: vec![
            Node {
                id: "src".to_string(),
                label: "Source program".to_string(),
                label_lines: Vec::new(),
                group: None,
                shape: None,
            },
            Node {
                id: "lex".to_string(),
                label: "Lexical analysis".to_string(),
                label_lines: Vec::new(),
                group: None,
                shape: None,
            },
            Node {
                id: "code".to_string(),
                label: "Code generation".to_string(),
                label_lines: Vec::new(),
                group: None,
                shape: None,
            },
        ],
        edges: vec![Edge {
            from: "src".to_string(),
            to: "lex".to_string(),
            label: Some("characters".to_string()),
            arrowhead: None,
            line: None,
        }],
        groups: Vec::new(),
        actors: Vec::new(),
        messages: Vec::new(),
        notes: Vec::new(),
        classes: Vec::new(),
        tables: Vec::new(),
        node_meta: std::collections::BTreeMap::new(),
    };
    folisift_render::diagram::write_spec(root.path(), &spec).expect("spec");
    folisift_render::diagram::write_d2_source(
        root.path(),
        &spec,
        &folisift_render::diagram::DiagramTheme::default(),
    )
    .expect("d2 source");
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 20"><title>Compiler pipeline</title><desc>Source program flows through stages.</desc><text>Lexical analysis</text></svg>"#;
    let svg_hash = blake3::hash(svg.as_bytes()).to_hex().to_string();
    folisift_render::diagram::write_asset(root.path(), &svg_hash, svg).expect("asset");
    let spec_sha = folisift_render::diagram::spec_hash(&spec).expect("spec hash");
    let manifest = DiagramManifest {
        schema_version: SPEC_SCHEMA_VERSION,
        id: spec.id.clone(),
        kind: spec.kind.clone(),
        title: spec.title.clone(),
        caption: spec.caption.clone(),
        alt: spec.alt.clone(),
        source: spec.source.clone(),
        spec_sha256: spec_sha.clone(),
        svg_sha256: svg_hash.clone(),
        svg: format!("assets/generated/{svg_hash}.svg"),
        d2_version: D2_VERSION.to_string(),
        layout: "tala".to_string(),
        direction: spec.direction.clone(),
        aspect_ratio: spec.aspect_ratio,
        allow_page_span: spec.allow_page_span,
        sketch: false,
        tala_seeds: folisift_render::diagram::TALA_SEEDS.to_string(),
        salt: folisift_render::diagram::salt(&spec_sha),
        fonts: vec!["Inter-Regular.ttf".to_string()],
        font_digest: "test".to_string(),
        theme_digest: folisift_render::diagram::theme_digest(
            &folisift_render::diagram::DiagramTheme::default(),
        )
        .expect("theme"),
        postprocess_version: POSTPROCESS_VERSION,
    };
    folisift_render::diagram::write_manifest(root.path(), &manifest).expect("manifest");
    let content = r#"---
title: "Diagram test"
language: en
sources: [PD0]
---

::: chapter part="B" title="Flow" toc="Flow"
:::

::: diagram id="pipeline"
:::
"#;
    let profile = StyleProfile {
        aesthetic: "paper".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        ..StyleProfile::default()
    };
    let mut diagram_options = options(&profile);
    diagram_options.guide_root = root.path();
    diagram_options.cache_dir = None;
    let rendered = render(content, &diagram_options).expect("diagram render");
    assert!(rendered.pdf.starts_with(b"%PDF-"));
    assert!(rendered.pages >= 1);
    let profile = StyleProfile {
        aesthetic: "paper".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        ..StyleProfile::default()
    };
    let mut options = options(&profile);
    options.guide_root = root.path();
    options.cache_dir = None;
    let inline = "```diagram\n{}\n```\n";
    assert!(render(inline, &options).is_err());
}
#[test]
fn new_genre_previews_pass_structure_and_grammar_gates() {
    let root = tempfile::tempdir().expect("tempdir");
    for id in ["notes", "workbook", "reference"] {
        let loaded = styles::load(Path::new(""), id).expect("pack");
        let structure = loaded
            .pack
            .supported_structures
            .first()
            .cloned()
            .expect("structure");
        let content = styles::preview(Path::new(""), id, "en").expect("preview");
        folisift_core::structures::validate(&structure, "en", &content).expect("structure");
        let issues = folisift_core::gates::genre_issues(&structure, &content);
        assert!(issues.is_empty(), "{id}: {issues:?}");
        let profile = StyleProfile {
            aesthetic: loaded.pack.aesthetic.clone(),
            palette: loaded.palette.id.clone(),
            fonts: loaded.fonts.id.clone(),
            structure,
            language: "en".to_string(),
            source_language: "en".to_string(),
            domain: "cs".to_string(),
            ..StyleProfile::default()
        };
        let mut options = options(&profile);
        options.guide_root = root.path();
        options.cache_dir = None;
        let rendered = render(&content, &options).unwrap_or_else(|error| panic!("{id}: {error}"));
        assert!(rendered.pdf.starts_with(b"%PDF-"), "{id}");
        assert!(rendered.pages >= 1, "{id}");
    }
}

#[test]
fn every_structure_pack_renders_in_both_languages() {
    for pack in folisift_core::structures::packs() {
        for language in ["en", "tr"] {
            let headings = pack
                .sections
                .iter()
                .map(|section| {
                    let marker = "#".repeat(usize::from(section.level));
                    if language == "en" {
                        format!("{marker} {}\n\nText.\n", section.en)
                    } else {
                        format!("{marker} {}\n\nMetin.\n", section.tr)
                    }
                })
                .collect::<String>();
            let content = format!(
                "---\ntitle: \"Structure\"\nlanguage: {language}\nsources: [PD0]\n---\n\n::: chapter part=\"B\" title=\"Body\" toc=\"Body\"\n:::\n\n{headings}\n<!-- audit -->\n"
            );
            let aesthetic = match pack.id.as_str() {
                "revision-sheet" | "knowledge-organiser" => "revision",
                "lecture-notes" => "notes",
                "workbook" => "workbook",
                "formula-sheet" => "reference",
                "concept-summary" => "reader",
                "report" => "clean",
                _ => "paper",
            };
            let profile = StyleProfile {
                aesthetic: aesthetic.to_string(),
                structure: pack.id.clone(),
                language: language.to_string(),
                source_language: language.to_string(),
                ..StyleProfile::default()
            };
            let rendered = render(&content, &options(&profile))
                .unwrap_or_else(|error| panic!("{} {language}: {error}", pack.id));
            assert!(rendered.pdf.starts_with(b"%PDF-"), "{}", pack.id);
        }
    }
}

#[test]
fn every_style_pack_renders_the_sample() {
    for id in styles::builtin_ids() {
        let pack = styles::load(Path::new(""), id).expect("style pack");
        let profile = StyleProfile {
            aesthetic: pack.pack.aesthetic.clone(),
            structure: "a-g".to_string(),
            language: "en".to_string(),
            source_language: "en".to_string(),
            domain: pack
                .pack
                .supported_domains
                .first()
                .cloned()
                .unwrap_or_else(|| "general".to_string()),
            voice: pack
                .pack
                .supported_voices
                .first()
                .cloned()
                .unwrap_or_else(|| "academic".to_string()),
            ..StyleProfile::default()
        };
        let rendered =
            render(SAMPLE, &options(&profile)).unwrap_or_else(|error| panic!("{id}: {error}"));
        assert!(rendered.pdf.starts_with(b"%PDF-"), "{id}");
        assert!(rendered.pages >= 1, "{id}");
    }
}

#[test]
fn revision_sheet_renders_all_components() {
    let content = r#"---
title: "Revision"
language: en
sources: [PD0]
---

::: front kicker="SAMPLE" title="Revision" lead="Short blocks."
:::

## Scope and map

::: definition label="MUST KNOW"
A short definition. [PD0, p. 1]
:::

## Must-know

::: must-know
- **Term:** A short definition. [PD0, p. 1]
- **Term:** Another short definition. [PD0, p. 2]
:::

## Comparisons

::: table caption="Comparison" source="PD0, p. 2"
| A | B |
|---|---|
| one | two |
:::

## Exam traps

::: critical label="EXAM TRAP"
If you see X, do Y, not Z. [PD0, p. 3]
:::

## Recall

::: recall
What is X?
:::

::: answer label="ANSWER"
X is Y. [PD0, p. 3]
:::

## One-page synthesis

::: synthesis title="Synthesis"
- One
- Two
- Three
:::

## Review plan

::: review-plan
24 hours: recall; 3 days: redo; 7 days: mixed set.
:::
"#;
    let profile = StyleProfile {
        aesthetic: "revision".to_string(),
        structure: "revision-sheet".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        domain: "cs".to_string(),
        voice: "plain".to_string(),
        ..StyleProfile::default()
    };
    let rendered = render(content, &options(&profile)).expect("revision render");
    assert!(rendered.pdf.starts_with(b"%PDF-"));
    assert!(rendered.pages >= 2);
}

#[test]
fn knowledge_organiser_renders_one_page() {
    let content = r#"---
title: "Organiser"
language: en
sources: [PD0]
---

::: organiser title="Unit 1" source="PD0, p. 1"
## Big questions
- What is X?
- Why does Y happen?

## Key terms
- **X:** short definition.
- **Y:** short definition.

## Timeline
- 1950: event.

## Map or diagram
- X → Y.

## Critical distinctions
- X vs Y → consequence.
:::
"#;
    let profile = StyleProfile {
        aesthetic: "revision".to_string(),
        structure: "knowledge-organiser".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        domain: "cs".to_string(),
        voice: "plain".to_string(),
        ..StyleProfile::default()
    };
    let rendered = render(content, &options(&profile)).expect("organiser render");
    assert!(rendered.pdf.starts_with(b"%PDF-"));
    assert_eq!(rendered.pages, 1);
}

#[test]
fn rejects_a_missing_structure_section() {
    let profile = StyleProfile {
        aesthetic: "clean".to_string(),
        structure: "imrad".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        ..StyleProfile::default()
    };
    let content = "---\ntitle: \"Structure\"\nlanguage: en\nsources: [PD0]\n---\n\n## Introduction\n\nText.\n";
    let error = render(content, &options(&profile)).expect_err("missing sections");
    assert!(error.to_string().contains("Methods"));
}

#[test]
fn build_cache_invalidates_when_an_asset_changes() {
    let root = tempfile::tempdir().expect("tempdir");
    let assets = root.path().join("assets");
    std::fs::create_dir_all(&assets).expect("assets");
    let svg = assets.join("figure.svg");
    std::fs::write(
        &svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="#fff"/></svg>"##,
    )
    .expect("svg");
    let content = "---\ntitle: \"Asset\"\nlanguage: en\nsources: [PD0]\n---\n\n## Introduction\n\n![A labeled mechanism with three stages [PD0, s. 4]](assets/figure.svg)\n";
    let cache = root.path().join("cache");
    let profile = StyleProfile {
        aesthetic: "paper".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        ..StyleProfile::default()
    };
    let mut render_options = options(&profile);
    render_options.guide_root = root.path();
    render_options.cache_dir = Some(&cache);
    let first = render(content, &render_options).expect("first render");
    let second = render(content, &render_options).expect("second render");
    assert!(!first.cache_hit);
    assert!(second.cache_hit);
    std::fs::write(
        &svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="#000"/></svg>"##,
    )
    .expect("svg");
    let third = render(content, &render_options).expect("third render");
    assert!(!third.cache_hit);
}

#[test]
fn reuses_the_build_cache() {
    let root = tempfile::tempdir().expect("tempdir");
    let cache = root.path().join("cache");
    let profile = StyleProfile {
        aesthetic: "paper".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        ..StyleProfile::default()
    };
    let mut render_options = options(&profile);
    render_options.guide_root = Path::new(".");
    render_options.cache_dir = Some(&cache);
    let first = render(SAMPLE, &render_options).expect("first render");
    let second = render(SAMPLE, &render_options).expect("second render");
    assert!(!first.cache_hit);
    assert!(second.cache_hit);
    assert_eq!(first.pdf, second.pdf);
    assert_eq!(first.content_hash, second.content_hash);
}

#[test]
fn english_strings_have_no_turkish_ui_labels() {
    let strings = styles::strings(Path::new(""), "paper", "en").expect("en strings");
    assert_eq!(strings.toc, "CONTENTS");
    assert_eq!(strings.figure, "Figure");
    let clean = styles::load(Path::new(""), "clean").expect("clean pack");
    assert_eq!(clean.pack.id, "clean");
}

#[test]
fn rejects_incompatible_structure_and_domain() {
    let profile = StyleProfile {
        structure: "soap".to_string(),
        domain: "humanities".to_string(),
        ..StyleProfile::default()
    };
    let error = render(SAMPLE, &options(&profile)).expect_err("must reject");
    assert!(error.to_string().contains("soap"));
}

#[test]
fn reader_concept_summary_supports_self_check_answers() {
    let content = r#"---
title: "Concept"
language: en
sources: [PD0]
---

## Big picture

Retrieval practice improves delayed recall when the learner produces an answer before checking the source. [PD0, p. 1]

## Key concepts

A recall prompt is a cue; an answer key is checked only after the attempt. [PD0, p. 1]

## Mechanisms

The attempt reactivates the route to the target and exposes gaps that rereading hides. [PD0, p. 1]

## Examples and comparisons

A learner closes the page and writes the definition before checking the source. [PD0, p. 1]

## Connections

Retrieval supports later spaced review; the PDF carries the prompts, not the schedule state. [PD0, p. 1]

## Self-check

::: recall
Why does retrieval need a delay before the answer?
:::

::: answer label="ANSWER"
The delay makes the attempt effortful and exposes gaps. [PD0, p. 1]
:::
"#;
    let profile = StyleProfile {
        aesthetic: "reader".to_string(),
        structure: "concept-summary".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        domain: "cs".to_string(),
        voice: "academic".to_string(),
        ..StyleProfile::default()
    };
    let rendered = render(content, &options(&profile)).expect("concept summary render");
    assert!(rendered.pdf.starts_with(b"%PDF-"));
    assert!(rendered.pages >= 1);
}
