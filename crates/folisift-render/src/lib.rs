//! Markdown + directives to Typst PDF.
//!
//! The content format is deliberately small: CommonMark, YAML frontmatter and
//! four block directives. Guides never contain raw Typst.

pub mod assets;
pub mod diagram;
pub mod domains;
pub mod error;
pub mod localization;
pub mod markdown;
pub mod styles;
pub mod world;

use std::path::{Path, PathBuf};

use typst::foundations::Datetime;
use typst::{World, WorldExt, compile};
use typst_layout::PagedDocument;

pub use error::{Error, Result};
pub use markdown::{
    Frontmatter, markdown_to_typst, markdown_to_typst_styled,
    markdown_to_typst_styled_with_diagrams, markdown_to_typst_styled_with_strings,
    markdown_to_typst_styled_with_table, parse_document,
};
pub use styles::{LoadedStyle, StylePack, StyleStrings};

fn frontmatter_line_offset(content: &str) -> usize {
    if !content.starts_with("---\n") {
        return 0;
    }
    content
        .find("\n---\n")
        .map(|index| content[..index + 5].lines().count())
        .unwrap_or(0)
}

/// Stable content hash used for cross-style parity checks.
pub fn content_hash(content: &str) -> String {
    blake3::hash(content.as_bytes()).to_hex().to_string()
}

/// Number of font faces compiled into the renderer.
pub fn embedded_font_count() -> usize {
    world::font_count()
}
use world::TypstWorld;

const PAPER_TEMPLATE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../templates/paper.typ"
));
const CLEAN_TEMPLATE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../templates/clean.typ"
));
const REVISION_TEMPLATE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../templates/revision.typ"
));
const NOTES_TEMPLATE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../templates/notes.typ"
));
const WORKBOOK_TEMPLATE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../templates/workbook.typ"
));
const REFERENCE_TEMPLATE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../templates/reference.typ"
));

pub struct RenderOptions<'a> {
    /// Directory containing `assets/` and the generated Typst source.
    pub guide_root: &'a Path,
    pub title: &'a str,
    pub subtitle: &'a str,
    pub course: &'a str,
    pub language: &'a str,
    pub sources: &'a [String],
    /// Style axes from the guide config; `None` means paper defaults.
    pub style: Option<&'a folisift_core::StyleProfile>,
    /// Workspace root for `styles/` overrides; built-ins work without it.
    pub styles_root: Option<&'a Path>,
    /// Optional build-cache directory. Cache failures never fail a build.
    pub cache_dir: Option<&'a Path>,
    /// Workspace-resolved local font directories; empty uses only the
    /// embedded faces.
    pub font_dirs: &'a [PathBuf],
    /// Explicit document date (`YYYY-MM-DD`); frontmatter wins over this.
    pub date: Option<&'a str>,
    /// PDF metadata author; frontmatter wins over this.
    pub author: Option<&'a str>,
    /// PDF metadata keywords; frontmatter wins over this.
    pub keywords: &'a [String],
    /// Enforce PDF/UA-1 conformance at export.
    pub pdf_ua: bool,
}

#[derive(Debug, Clone)]
pub struct Rendered {
    pub pdf: Vec<u8>,
    pub pages: usize,
    pub content_hash: String,
    pub cache_hit: bool,
    pub warnings: Vec<String>,
}

/// Render one guide Markdown document to PDF bytes.
pub fn render(content: &str, options: &RenderOptions<'_>) -> Result<Rendered> {
    let (frontmatter, body) = parse_document(content)?;
    let profile = options.style.cloned().unwrap_or_default();
    profile.validate().map_err(Error::StyleConfig)?;
    folisift_core::structures::validate(&profile.structure, &profile.language, &body)
        .map_err(Error::Structure)?;
    localization::lint(&body, &profile.language)?;
    let styles_root = options.styles_root.unwrap_or(Path::new(""));
    let loaded = styles::load_with(
        styles_root,
        &profile.aesthetic,
        Some(profile.palette.as_str()),
        Some(profile.fonts.as_str()),
    )?;
    styles::validate_profile(&loaded.pack, &profile)?;
    let strings = styles::strings(styles_root, &loaded.pack.id, &profile.language)?;
    diagram::ensure_no_inline_diagrams(&body)?;
    let diagram_theme = diagram::DiagramTheme::from_tokens(&loaded.tokens, &loaded.fonts.heading);
    let diagram_theme_digest = diagram::theme_digest(&diagram_theme)?;
    let diagram_assets =
        diagram::load_assets_with_theme(options.guide_root, &body, Some(&diagram_theme_digest))?;
    assets::lint_assets(&body, options.guide_root)?;
    let date = frontmatter.date.as_deref().or(options.date);
    let author = frontmatter
        .author
        .as_deref()
        .or(options.author)
        .unwrap_or("Folisift");
    let keywords = if frontmatter.keywords.is_empty() {
        options.keywords
    } else {
        &frontmatter.keywords
    };
    let (year, month, day) =
        folisift_core::date::parse(date.unwrap_or(folisift_core::date::DEFAULT_DATE))
            .map_err(Error::Date)?;
    let font_digest =
        world::font_dir_digest(options.font_dirs).map_err(|message| Error::Style {
            id: "fonts".to_string(),
            message,
        })?;
    let cache_key = build_cache_key(
        content,
        &profile,
        &loaded,
        &strings,
        options.guide_root,
        &diagram_assets,
        CacheMetadata {
            date,
            author,
            keywords,
            font_digest: &font_digest,
            pdf_ua: options.pdf_ua,
        },
    );
    if let Some(cache_dir) = options.cache_dir
        && let Some(cached) = load_cached(cache_dir, &cache_key)
    {
        return Ok(cached);
    }
    let line_offset = frontmatter_line_offset(content);
    let body = markdown_to_typst_styled_with_strings(&body, &strings, diagram_assets).map_err(
        |error| match error {
            Error::Markdown { line, message } => Error::Markdown {
                line: line + line_offset,
                message,
            },
            other => other,
        },
    )?;
    let (template, document_function) = match loaded.pack.layout.as_str() {
        "paper" => (PAPER_TEMPLATE, "paper"),
        "clean" => (CLEAN_TEMPLATE, "paper"),
        "revision" => (
            REVISION_TEMPLATE,
            if profile.structure == "knowledge-organiser" {
                "organiser"
            } else {
                "revision_sheet"
            },
        ),
        "notes" => (NOTES_TEMPLATE, "notes_sheet"),
        "workbook" => (WORKBOOK_TEMPLATE, "workbook_sheet"),
        "reference" => (REFERENCE_TEMPLATE, "reference_sheet"),
        other => {
            return Err(Error::Style {
                id: loaded.pack.id.clone(),
                message: format!("unsupported layout family {other:?}"),
            });
        }
    };
    let template = styles::apply_tokens(template, &loaded.tokens, &loaded.pack.layout)?;

    let title = frontmatter.title.as_deref().unwrap_or(options.title);
    let subtitle = frontmatter.subtitle.as_deref().unwrap_or(options.subtitle);
    let course = frontmatter.course.as_deref().unwrap_or(options.course);
    let language = frontmatter.language.as_deref().unwrap_or(options.language);
    let sources = if frontmatter.sources.is_empty() {
        options.sources
    } else {
        &frontmatter.sources
    };

    let mut source_list = sources
        .iter()
        .map(|source| typst_string(source))
        .collect::<Vec<_>>()
        .join(", ");
    if !source_list.is_empty() {
        source_list.push(',');
    }

    let running = frontmatter.running.as_deref().unwrap_or(title);
    let cover_notes = frontmatter
        .cover_notes
        .iter()
        .map(|note| typst_string(note))
        .collect::<Vec<_>>()
        .join(", ");
    let cover_notes = if cover_notes.is_empty() {
        "()".to_string()
    } else {
        format!("({cover_notes},)")
    };
    let keywords = keywords
        .iter()
        .map(|keyword| typst_string(keyword))
        .collect::<Vec<_>>()
        .join(", ");
    let keywords = if keywords.is_empty() {
        "()".to_string()
    } else {
        format!("({keywords},)")
    };
    let source = format!(
        "{template}\n\n#show: {document_function}.with(\n  title: {},\n  subtitle: {},\n  course: {},\n  language: {},\n  sources: ({}),\n  running: {},\n  pilot: {},\n  deck: {},\n  cover_kicker: {},\n  cover_title: {},\n  cover_motif: {},\n  cover_notes: {},\n  date: datetime(year: {year}, month: {month}, day: {day}),\n  author: {},\n  keywords: {},\n)\n\n{}",
        typst_string(title),
        typst_string(subtitle),
        typst_string(course),
        typst_string(language),
        source_list,
        typst_string(running),
        optional_string(frontmatter.pilot.as_deref()),
        optional_string(frontmatter.deck.as_deref()),
        optional_string(frontmatter.cover_kicker.as_deref()),
        optional_string(frontmatter.cover_title.as_deref()),
        optional_string(frontmatter.cover_motif.as_deref()),
        cover_notes,
        typst_string(author),
        keywords,
        body,
    );

    let world = TypstWorld::new(options.guide_root, source, options.font_dirs, date)
        .map_err(Error::Typst)?;
    let families = world.families();
    for family in [
        &loaded.fonts.body,
        &loaded.fonts.heading,
        &loaded.fonts.mono,
    ] {
        if !families.contains(family.as_str()) {
            return Err(Error::Style {
                id: loaded.pack.id.clone(),
                message: format!(
                    "font family {family:?} is not available; add its .ttf/.otf files under a style.font_dirs directory or choose an embedded pairing"
                ),
            });
        }
    }
    let warned = compile::<PagedDocument>(&world);
    let document = warned
        .output
        .map_err(|errors| Error::Typst(format_diagnostics(&world, &errors)))?;
    let pages = document.pages().len();
    let mut pdf_options = typst_pdf::PdfOptions::default();
    if let Some(datetime) = Datetime::from_ymd(year, month, day) {
        pdf_options.timestamp = Some(typst_pdf::Timestamp::new_utc(datetime));
    }
    if options.pdf_ua {
        pdf_options.standards = typst_pdf::PdfStandards::new(&[typst_pdf::PdfStandard::Ua_1])
            .map_err(|error| Error::Typst(error.message().to_string()))?;
    }
    let pdf = typst_pdf::pdf(&document, &pdf_options)
        .map_err(|errors| Error::Typst(format!("{errors:?}")))?;
    let warnings = warned
        .warnings
        .iter()
        .map(|warning| format!("{warning:?}"))
        .collect();

    let rendered = Rendered {
        pdf,
        pages,
        content_hash: content_hash(content),
        cache_hit: false,
        warnings,
    };
    if let Some(cache_dir) = options.cache_dir {
        store_cached(cache_dir, &cache_key, &rendered);
    }
    Ok(rendered)
}

struct CacheMetadata<'a> {
    date: Option<&'a str>,
    author: &'a str,
    keywords: &'a [String],
    font_digest: &'a str,
    pdf_ua: bool,
}

fn build_cache_key(
    content: &str,
    profile: &folisift_core::StyleProfile,
    loaded: &LoadedStyle,
    strings: &StyleStrings,
    guide_root: &Path,
    diagrams: &std::collections::HashMap<String, diagram::DiagramAsset>,
    meta: CacheMetadata<'_>,
) -> String {
    let profile = serde_json::to_string(profile).unwrap_or_default();
    let tokens = serde_json::to_string(&loaded.tokens).unwrap_or_default();
    let strings = serde_json::to_string(strings).unwrap_or_default();
    let template_hash = match loaded.pack.layout.as_str() {
        "paper" => blake3::hash(PAPER_TEMPLATE.as_bytes()).to_hex().to_string(),
        "clean" => blake3::hash(CLEAN_TEMPLATE.as_bytes()).to_hex().to_string(),
        "revision" => blake3::hash(REVISION_TEMPLATE.as_bytes())
            .to_hex()
            .to_string(),
        "notes" => blake3::hash(NOTES_TEMPLATE.as_bytes()).to_hex().to_string(),
        "workbook" => blake3::hash(WORKBOOK_TEMPLATE.as_bytes())
            .to_hex()
            .to_string(),
        "reference" => blake3::hash(REFERENCE_TEMPLATE.as_bytes())
            .to_hex()
            .to_string(),
        _ => String::new(),
    };
    let assets = asset_digest(content, guide_root);
    let diagrams = diagram_digest(diagrams);
    let keywords = meta.keywords.join(",");
    blake3::hash(
        format!(
            "{}\n{content}\n{profile}\n{}\n{tokens}\n{strings}\n{template_hash}\n{assets}\n{diagrams}\n{:?}\n{}\n{keywords}\n{}\n{}\n{}",
            env!("CARGO_PKG_VERSION"),
            loaded.pack.id,
            meta.date,
            meta.author,
            meta.font_digest,
            meta.pdf_ua,
            env!("CARGO_PKG_VERSION"),
        )
        .as_bytes(),
    )
    .to_hex()
    .to_string()
}

fn diagram_digest(diagrams: &std::collections::HashMap<String, diagram::DiagramAsset>) -> String {
    let mut entries = diagrams
        .iter()
        .map(|(id, asset)| format!("{id}:{}:{}:{}", asset.path, asset.caption, asset.alt))
        .collect::<Vec<_>>();
    entries.sort();
    entries.join("\n")
}

fn asset_digest(body: &str, guide_root: &Path) -> String {
    let mut entries = Vec::new();
    for line in body.lines() {
        let mut rest = line;
        while let Some(start) = rest.find("![") {
            let after = &rest[start + 2..];
            let Some(close) = after.find("](") else {
                break;
            };
            let after_dest = &after[close + 2..];
            let Some(end) = after_dest.find(')') else {
                break;
            };
            let dest = after_dest[..end].trim();
            if !dest.starts_with("http://") && !dest.starts_with("https://") {
                let path = guide_root.join(dest);
                let digest = std::fs::read(&path)
                    .map(|bytes| blake3::hash(&bytes).to_hex().to_string())
                    .unwrap_or_else(|_| "missing".to_string());
                entries.push(format!("{dest}:{digest}"));
            }
            rest = &after_dest[end + 1..];
        }
    }
    for (_, attrs) in assets::figure_attrs(body) {
        let Some(dest) = attrs.get("src") else {
            continue;
        };
        if dest.starts_with("http://") || dest.starts_with("https://") {
            continue;
        }
        let path = guide_root.join(dest);
        let digest = std::fs::read(&path)
            .map(|bytes| blake3::hash(&bytes).to_hex().to_string())
            .unwrap_or_else(|_| "missing".to_string());
        entries.push(format!("figure:{dest}:{digest}"));
    }
    entries.sort();
    entries.dedup();
    entries.join("\n")
}

fn cache_paths(cache_dir: &Path, key: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    (
        cache_dir.join(format!("{key}.pdf")),
        cache_dir.join(format!("{key}.json")),
    )
}

fn load_cached(cache_dir: &Path, key: &str) -> Option<Rendered> {
    let (pdf_path, meta_path) = cache_paths(cache_dir, key);
    let pdf = std::fs::read(pdf_path).ok()?;
    let meta: serde_json::Value = serde_json::from_slice(&std::fs::read(meta_path).ok()?).ok()?;
    let pages = meta.get("pages")?.as_u64()? as usize;
    let content_hash = meta.get("content_hash")?.as_str()?.to_string();
    let warnings = meta
        .get("warnings")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    Some(Rendered {
        pdf,
        pages,
        content_hash,
        cache_hit: true,
        warnings,
    })
}

fn store_cached(cache_dir: &Path, key: &str, rendered: &Rendered) {
    if std::fs::create_dir_all(cache_dir).is_err() {
        return;
    }
    let (pdf_path, meta_path) = cache_paths(cache_dir, key);
    let _ = std::fs::write(pdf_path.with_extension("pdf.tmp"), &rendered.pdf)
        .and_then(|_| std::fs::rename(pdf_path.with_extension("pdf.tmp"), &pdf_path));
    let meta = serde_json::json!({
        "pages": rendered.pages,
        "content_hash": rendered.content_hash,
        "warnings": rendered.warnings,
    });
    let _ = std::fs::write(meta_path.with_extension("json.tmp"), meta.to_string())
        .and_then(|_| std::fs::rename(meta_path.with_extension("json.tmp"), &meta_path));
}

fn format_diagnostics(world: &TypstWorld, errors: &[typst::diag::SourceDiagnostic]) -> String {
    errors
        .iter()
        .map(|error| {
            let location = world.range(error.span).map(|range| {
                let line = world
                    .source(world.main())
                    .map(|source| source.text()[..range.start].lines().count() + 1)
                    .unwrap_or(0);
                format!("line {line}: ")
            });
            format!("{}{}", location.unwrap_or_default(), error.message)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn typst_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn optional_string(value: Option<&str>) -> String {
    value.map_or_else(|| "none".to_string(), typst_string)
}
