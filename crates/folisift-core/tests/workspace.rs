use std::fs;
use std::path::Path;

use folisift_core::{
    Error, Guide, ScaffoldOptions, Workspace, list_guides, scaffold, validate_slug,
};

fn fixture() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("tempdir");
    fs::create_dir_all(root.path().join("sources")).expect("sources");
    fs::create_dir_all(root.path().join("output")).expect("output");
    fs::create_dir_all(root.path().join("guides/demo")).expect("guide");
    fs::write(root.path().join("sources/PD0.pdf"), b"%PDF-1.7\n").expect("source");
    fs::write(root.path().join("guides/demo/guide.md"), "# Demo").expect("content");
    fs::write(
        root.path().join("guides/demo/config.json"),
        r#"{
          "schema_version": 3,
          "slug": "demo",
          "title": "Demo Guide",
          "language": "tr",
          "content": "guide.md",
          "output": "../../output/demo.pdf",
          "sources": ["../../sources/PD0.pdf"],
          "target_pages": "18-22"
        }"#,
    )
    .expect("config");
    root
}

fn workspace(root: &Path) -> Workspace {
    Workspace::open(root).expect("workspace")
}

#[test]
fn loads_a_valid_guide() {
    let root = fixture();
    let guide = Guide::load(&workspace(root.path()), "demo").expect("guide");

    assert_eq!(guide.slug, "demo");
    assert_eq!(guide.config.title, "Demo Guide");
    assert_eq!(guide.config.schema_version, 3);
    assert_eq!(guide.sources.len(), 1);
    assert!(guide.content.ends_with("guide.md"));
    assert!(guide.output.ends_with("output/demo.pdf"));
}

#[test]
fn lists_guides_with_status() {
    let root = fixture();
    let guides = list_guides(&workspace(root.path())).expect("list");
    assert_eq!(guides.len(), 1);
    assert!(guides[0].valid);
    assert_eq!(guides[0].slug, "demo");
    assert_eq!(guides[0].source_count, 1);
    assert_eq!(guides[0].guide_kind, "a-g");
    assert_eq!(guides[0].case_count, 0);
}

#[test]
fn rejects_paths_above_the_workspace() {
    let root = fixture();
    let workspace = workspace(root.path());

    let error = workspace
        .resolve_write("../outside.pdf")
        .expect_err("must reject");
    assert!(matches!(error, Error::PathEscape { .. }));
}

#[test]
fn rejects_absolute_paths_outside_the_workspace() {
    let root = fixture();
    let workspace = workspace(root.path());
    let outside = tempfile::tempdir().expect("outside");
    let path = outside.path().join("outside.pdf");

    let error = workspace.resolve_write(path).expect_err("must reject");
    assert!(matches!(error, Error::PathEscape { .. }));
}

#[test]
fn path_escape_errors_name_the_root_the_path_and_the_next_step() {
    let root = fixture();
    let workspace = workspace(root.path());
    let outside = tempfile::tempdir().expect("outside");
    let path = outside.path().join("outside.pdf");

    let error = workspace.resolve_write(&path).expect_err("must reject");
    let message = error.to_string();
    let canonical_root = root.path().canonicalize().expect("root");
    assert!(
        message.contains(&canonical_root.display().to_string()),
        "missing accepted root: {message}"
    );
    assert!(message.contains("outside.pdf"), "missing path: {message}");
    assert!(
        message.contains("--root") && message.contains("sources/"),
        "missing next step: {message}"
    );
}

#[test]
fn sources_are_read_only() {
    let root = fixture();
    let workspace = workspace(root.path());

    let error = workspace
        .resolve_write("sources/PD0.pdf")
        .expect_err("sources are read-only");
    assert!(matches!(error, Error::ReadOnly { .. }));
    assert!(error.to_string().contains("guides/"));
}

#[test]
fn resolves_all_accepted_source_forms() {
    let root = fixture();
    let workspace = workspace(root.path());
    let expected = root
        .path()
        .canonicalize()
        .expect("root")
        .join("sources/PD0.pdf");
    for value in ["sources/PD0.pdf", "PD0.pdf", "PD0", "sources/PD0"] {
        assert_eq!(
            workspace.resolve_source(value).expect(value),
            expected,
            "{value}"
        );
    }
    let error = workspace
        .resolve_source("missing")
        .expect_err("missing source");
    assert!(error.to_string().contains("sources/<name>.pdf"));
}

#[test]
fn source_resolution_reports_a_root_escape_instead_of_not_found() {
    let root = fixture();
    let workspace = workspace(root.path());
    let outside = tempfile::tempdir().expect("outside");
    let path = outside.path().join("outside.pdf");
    fs::write(&path, b"%PDF-1.7\n").expect("outside pdf");

    let error = workspace
        .resolve_source(path.to_str().expect("path"))
        .expect_err("must reject");
    assert!(matches!(error, Error::PathEscape { .. }), "{error}");
    let message = error.to_string();
    assert!(
        message.contains(
            &root
                .path()
                .canonicalize()
                .expect("root")
                .display()
                .to_string()
        ),
        "missing accepted root: {message}"
    );
    assert!(message.contains("--root"), "missing next step: {message}");
}

#[test]
fn guides_and_output_are_writable() {
    let root = fixture();
    let workspace = workspace(root.path());

    assert!(workspace.resolve_write("guides/demo/data/new.json").is_ok());
    assert!(workspace.resolve_write("output/new.pdf").is_ok());
}

#[test]
fn rejects_traversal_inside_a_config_path() {
    let root = fixture();
    fs::write(
        root.path().join("guides/demo/config.json"),
        r#"{
          "schema_version": 3,
          "slug": "demo",
          "title": "Demo",
          "content": "../../sources/PD0.pdf",
          "output": "../../output/demo.pdf",
          "sources": ["../../sources/PD0.pdf"]
        }"#,
    )
    .expect("config");

    let error = Guide::load(&workspace(root.path()), "demo").expect_err("must reject");
    assert!(matches!(error, Error::Config { .. }));
}

#[test]
fn loads_a_schema_two_markdown_guide() {
    let root = fixture();
    fs::create_dir_all(root.path().join("guides/markdown")).expect("guide");
    fs::write(root.path().join("guides/markdown/guide.md"), "# Demo").expect("content");
    fs::write(
        root.path().join("guides/markdown/config.json"),
        r#"{
          "schema_version": 2,
          "slug": "markdown",
          "title": "Markdown Guide",
          "content": "guide.md",
          "output": "../../output/markdown.pdf",
          "sources": ["../../sources/PD0.pdf"]
        }"#,
    )
    .expect("config");

    let guide = Guide::load(&workspace(root.path()), "markdown").expect("guide");
    assert_eq!(guide.config.schema_version, 2);
    assert!(guide.content.ends_with("guide.md"));
}

#[test]
fn rejects_an_unsupported_schema_version() {
    let root = fixture();
    fs::write(
        root.path().join("guides/demo/config.json"),
        r#"{
          "schema_version": 4,
          "slug": "demo",
          "title": "Demo",
          "content": "guide.md",
          "output": "../../output/demo.pdf",
          "sources": ["../../sources/PD0.pdf"]
        }"#,
    )
    .expect("config");

    let error = Guide::load(&workspace(root.path()), "demo").expect_err("must reject");
    assert!(matches!(error, Error::UnsupportedSchema { version: 4 }));
}

#[cfg(unix)]
#[test]
fn rejects_a_symlink_that_escapes_the_workspace() {
    let root = fixture();
    let outside = tempfile::tempdir().expect("outside");
    fs::write(outside.path().join("secret.pdf"), b"secret").expect("outside file");
    std::os::unix::fs::symlink(outside.path(), root.path().join("linked")).expect("symlink");

    let workspace = workspace(root.path());
    let error = workspace
        .resolve_read("linked/secret.pdf")
        .expect_err("must reject");
    assert!(matches!(error, Error::PathEscape { .. }));
}

#[cfg(unix)]
#[test]
fn rejects_a_font_directory_symlink_that_escapes_the_workspace() {
    let root = fixture();
    let outside = tempfile::tempdir().expect("outside");
    std::os::unix::fs::symlink(outside.path(), root.path().join("linked-fonts")).expect("symlink");
    fs::write(
        root.path().join("guides/demo/config.json"),
        r#"{
          "schema_version": 3,
          "slug": "demo",
          "title": "Demo Guide",
          "language": "en",
          "theme": "clean",
          "content": "guide.md",
          "output": "../../output/demo.pdf",
          "sources": ["../../sources/PD0.pdf"],
          "style": {
            "aesthetic": "clean",
            "structure": "report",
            "language": "en",
            "source_language": "en",
            "font_dirs": ["linked-fonts"]
          },
          "style_rationale": "Font sandbox fixture."
        }"#,
    )
    .expect("config");
    let error = Guide::load(&workspace(root.path()), "demo").expect_err("must reject");
    assert!(
        error.to_string().contains("escapes the workspace"),
        "{error}"
    );
}

#[test]
fn scaffolds_a_schema_two_guide() {
    let root = fixture();
    let guide = scaffold(
        &workspace(root.path()),
        &ScaffoldOptions {
            slug: "pd2".to_string(),
            title: "Bölüm 2".to_string(),
            course: "BMÜ325".to_string(),
            sources: vec![root.path().join("sources/PD0.pdf")],
            style: folisift_core::StyleProfile::default(),
            output_intent: None,
            target_pages: None,
        },
    )
    .expect("scaffold");

    assert_eq!(guide.config.schema_version, 3);
    assert!(guide.content.ends_with("guide.md"));
    assert!(root.path().join("guides/pd2/guide.md").is_file());
    assert!(root.path().join("guides/pd2/data").is_dir());
    let content = fs::read_to_string(guide.content).expect("content");
    assert!(!content.contains("::: front"));
    assert!(content.contains("::: toc"));
    assert!(content.contains("::: chapter"));
}

#[test]
fn scaffolds_structure_sections_in_the_requested_language() {
    let root = fixture();
    let style = folisift_core::StyleProfile {
        aesthetic: "clean".to_string(),
        structure: "imrad".to_string(),
        language: "en".to_string(),
        source_language: "en".to_string(),
        ..folisift_core::StyleProfile::default()
    };
    let guide = scaffold(
        &workspace(root.path()),
        &ScaffoldOptions {
            slug: "imrad".to_string(),
            title: "Research report".to_string(),
            course: String::new(),
            sources: vec![root.path().join("sources/PD0.pdf")],
            style,
            output_intent: None,
            target_pages: None,
        },
    )
    .expect("scaffold");
    let content = fs::read_to_string(guide.content).expect("content");
    for heading in ["Introduction", "Methods", "Results", "Discussion"] {
        assert!(
            content
                .lines()
                .any(|line| line.starts_with("## ") && line.ends_with(heading)),
            "missing {heading}:\n{content}"
        );
    }
    assert!(content.contains("::: toc"));
    assert!(!content.contains("Bu kitapçık"));
}

#[test]
fn scaffolds_ten_irac_cases_before_source_headings() {
    let root = fixture();
    let style = folisift_core::StyleProfile {
        aesthetic: "accessible".to_string(),
        structure: "irac".to_string(),
        domain: "law".to_string(),
        ..folisift_core::StyleProfile::default()
    };
    let guide = scaffold(
        &workspace(root.path()),
        &ScaffoldOptions {
            slug: "irac".to_string(),
            title: "Legal cases".to_string(),
            course: String::new(),
            sources: vec![root.path().join("sources/PD0.pdf")],
            style,
            output_intent: None,
            target_pages: None,
        },
    )
    .expect("scaffold");
    let content = fs::read_to_string(&guide.content).expect("content");
    assert!(content.contains("## Dava 1"));
    assert!(content.contains("### Sorun"));
    assert!(content.contains("### Sonuç"));
    assert!(!content.contains("## PD0"));
    let headings = fs::read_to_string(root.path().join("guides/irac/source-headings.md"))
        .expect("source headings");
    assert!(headings.contains("PD0"));
    assert!(folisift_core::structures::validate("irac", "tr", &content).is_ok());
}

#[test]
fn rejects_schema_three_style_without_rationale() {
    let root = fixture();
    fs::create_dir_all(root.path().join("guides/unrationaled")).expect("guide");
    fs::write(
        root.path().join("guides/unrationaled/config.json"),
        r#"{
          "schema_version": 3,
          "slug": "unrationaled",
          "title": "No rationale",
          "language": "en",
          "theme": "reader",
          "content": "guide.md",
          "output": "../../output/no.pdf",
          "sources": ["../../sources/PD0.pdf"],
          "style": {
            "aesthetic": "reader",
            "structure": "a-g",
            "language": "en",
            "source_language": "en",
            "voice": "academic",
            "study_mode": "exam",
            "domain": "cs",
            "citation": "page-ref"
          }
        }"#,
    )
    .expect("config");
    fs::write(root.path().join("guides/unrationaled/guide.md"), "# Demo").expect("content");
    let error = Guide::load(&workspace(root.path()), "unrationaled").expect_err("rationale");
    assert!(error.to_string().contains("style_rationale"), "{error}");
}

#[test]
fn loads_a_schema_three_style_profile() {
    let root = fixture();
    fs::create_dir_all(root.path().join("guides/styled")).expect("guide");
    fs::write(
        root.path().join("guides/styled/config.json"),
        r#"{
          "schema_version": 3,
          "slug": "styled",
          "title": "Styled",
          "language": "en",
          "theme": "clean",
          "content": "guide.md",
          "output": "../../output/styled.pdf",
          "sources": ["../../sources/PD0.pdf"],
          "style": {
            "aesthetic": "clean",
            "palette": "cobalt",
            "fonts": "technical",
            "structure": "imrad",
            "language": "en",
            "source_language": "tr",
            "voice": "technical",
            "study_mode": "exam",
            "domain": "cs",
            "citation": "page-ref"
          },
          "style_rationale": "Technical layout for an IMRAD report."
        }"#,
    )
    .expect("config");
    fs::write(root.path().join("guides/styled/guide.md"), "# Demo").expect("content");

    let guide = Guide::load(&workspace(root.path()), "styled").expect("guide");
    assert_eq!(guide.config.schema_version, 3);
    assert_eq!(guide.style().aesthetic, "clean");
    assert_eq!(guide.style().palette, "cobalt");
    assert_eq!(guide.style().fonts, "technical");
    assert_eq!(guide.style().structure, "imrad");
}

#[test]
fn resolves_a_pinned_date_and_allow_listed_font_directories() {
    let root = fixture();
    fs::create_dir_all(root.path().join("styles/fonts/studio")).expect("font dir");
    fs::write(
        root.path().join("guides/demo/config.json"),
        r#"{
          "schema_version": 3,
          "slug": "demo",
          "title": "Demo Guide",
          "language": "en",
          "theme": "clean",
          "date": "2024-02-29",
          "author": "Folisift Studio",
          "keywords": ["report", "typst"],
          "pdf_ua": true,
          "content": "guide.md",
          "output": "../../output/demo.pdf",
          "sources": ["../../sources/PD0.pdf"],
          "style": {
            "aesthetic": "clean",
            "structure": "report",
            "language": "en",
            "source_language": "en",
            "font_dirs": ["styles/fonts/studio"]
          },
          "style_rationale": "Report layout with a local OFL pairing."
        }"#,
    )
    .expect("config");
    let guide = Guide::load(&workspace(root.path()), "demo").expect("guide");
    assert_eq!(guide.config.date.as_deref(), Some("2024-02-29"));
    assert!(guide.config.pdf_ua);
    assert_eq!(guide.font_dirs.len(), 1);
    assert!(guide.font_dirs[0].ends_with("styles/fonts/studio"));
}

#[test]
fn rejects_invalid_dates_and_unsafe_font_directories() {
    let root = fixture();
    for (date, font_dir) in [
        ("2026-02-30", "styles/fonts/studio"),
        ("2026-01-01", "https://example.com/fonts"),
        ("2026-01-01", "../outside"),
        ("2026-01-01", "/absolute/fonts"),
    ] {
        fs::write(
            root.path().join("guides/demo/config.json"),
            format!(
                r#"{{
                  "schema_version": 3,
                  "slug": "demo",
                  "title": "Demo Guide",
                  "language": "en",
                  "theme": "clean",
                  "date": "{date}",
                  "content": "guide.md",
                  "output": "../../output/demo.pdf",
                  "sources": ["../../sources/PD0.pdf"],
                  "style": {{
                    "aesthetic": "clean",
                    "structure": "report",
                    "language": "en",
                    "source_language": "en",
                    "font_dirs": ["{font_dir}"]
                  }},
                  "style_rationale": "Rejection fixture."
                }}"#
            ),
        )
        .expect("config");
        let error = Guide::load(&workspace(root.path()), "demo")
            .expect_err(&format!("{date} / {font_dir} must be rejected"));
        assert!(
            error.to_string().contains("date") || error.to_string().contains("font_dirs"),
            "{error}"
        );
    }
}

#[test]
fn rejects_an_incompatible_style_profile() {
    let root = fixture();
    fs::create_dir_all(root.path().join("guides/bad")).expect("guide");
    fs::write(
        root.path().join("guides/bad/config.json"),
        r#"{
          "schema_version": 3,
          "slug": "bad",
          "title": "Bad",
          "language": "en",
          "content": "guide.md",
          "output": "../../output/bad.pdf",
          "sources": ["../../sources/PD0.pdf"],
          "style": {
            "aesthetic": "paper",
            "structure": "soap",
            "language": "en",
            "source_language": "en",
            "voice": "clinical",
            "study_mode": "exam",
            "domain": "humanities",
            "citation": "page-ref"
          }
        }"#,
    )
    .expect("config");
    fs::write(root.path().join("guides/bad/guide.md"), "# Demo").expect("content");

    let error = Guide::load(&workspace(root.path()), "bad").expect_err("must reject");
    assert!(error.to_string().contains("soap"));
}

#[test]
fn rejects_invalid_slugs() {
    for slug in ["", "Demo", "demo_guide", "-demo", "demo-", "demo--guide"] {
        assert!(validate_slug(slug).is_err(), "{slug:?} should be invalid");
    }
    assert!(validate_slug("pd0-pd1").is_ok());
}

#[test]
fn rejects_invalid_review_intervals() {
    let root = fixture();
    for intervals in ["[]", "[0]", "[366]", "[1,2,3,4,5,6,7,8,9,10,11]"] {
        fs::write(
            root.path().join("guides/demo/config.json"),
            format!(
                r#"{{
                  "schema_version": 3,
                  "slug": "demo",
                  "title": "Demo",
                  "content": "guide.md",
                  "output": "../../output/demo.pdf",
                  "sources": ["../../sources/PD0.pdf"],
                  "review_intervals": {intervals}
                }}"#
            ),
        )
        .expect("config");
        let error = Guide::load(&workspace(root.path()), "demo").expect_err("must reject");
        assert!(error.to_string().contains("review_intervals"), "{error}");
    }
}

#[test]
fn rejects_invalid_target_pages() {
    let root = fixture();
    fs::write(
        root.path().join("guides/demo/config.json"),
        r#"{
          "schema_version": 3,
          "slug": "demo",
          "title": "Demo",
          "content": "guide.md",
          "output": "../../output/demo.pdf",
          "sources": ["../../sources/PD0.pdf"],
          "target_pages": "22-18"
        }"#,
    )
    .expect("config");

    let error = Guide::load(&workspace(root.path()), "demo").expect_err("must reject");
    assert!(matches!(error, Error::InvalidTargetPages { .. }));
}
