//! Deterministic PDF layout checks that do not need an LLM.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Serialize;

use crate::error::{Error, Result};
use crate::pdfium;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PageRole {
    FrontMatter,
    Toc,
    ChapterOpener,
    FigurePage,
    TablePage,
    Body,
    IntentionalBlank,
}

impl PageRole {
    fn is_intentional(self) -> bool {
        !matches!(self, Self::Body)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ImageBox {
    pub page: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PageRoleEntry {
    pub page: usize,
    pub role: PageRole,
    pub chars: usize,
    pub visual: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct OutlinePage {
    pub level: u8,
    pub title: String,
    pub page: usize,
}

/// A resolved PDF outline destination. `y` is normalized to the same
/// top-left-origin point space used by the layout audit.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct OutlineAnchor {
    pub level: u8,
    pub title: String,
    pub page: usize,
    pub y: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutViolationKind {
    BodyFrame,
    FooterCollision,
    TableOverflow,
    ImageOverflow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ViolationSource {
    Text,
    Image,
    Table,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LayoutViolation {
    pub page: usize,
    pub kind: LayoutViolationKind,
    pub bbox: crate::layout::Rect,
    pub text: Option<String>,
    pub source: ViolationSource,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MissingGlyphDetail {
    pub page: usize,
    pub codepoint: u32,
    pub font: Option<String>,
    pub snippet: String,
    pub bbox: Option<crate::layout::Rect>,
    /// Required when `bbox` is `null`; explains why PDFium supplied no box.
    pub reason: Option<String>,
}

/// Maximum number of per-occurrence glyph details retained in one report.
pub const MISSING_GLYPH_DETAIL_LIMIT: usize = 100;
/// Maximum number of layout violations retained in one report.
pub const LAYOUT_VIOLATION_LIMIT: usize = 200;

/// Read embedded image boxes for one page (1-based).
pub fn image_boxes(path: &Path, page_number: usize) -> Result<Vec<ImageBox>> {
    pdfium::init(None)?;
    let path_text = path.to_str().ok_or_else(|| Error::Parse {
        path: path.to_path_buf(),
        message: "PDF path is not valid UTF-8".to_string(),
    })?;
    let library = liteparse_pdfium::Library::try_init().map_err(|error| Error::Pdfium {
        message: error.to_string(),
    })?;
    let document = library
        .load_document(path_text, None)
        .map_err(|error| Error::Parse {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
    if page_number == 0 || page_number as i32 > document.page_count() {
        return Ok(Vec::new());
    }
    let page = document
        .page((page_number - 1) as i32)
        .map_err(|error| Error::Parse {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
    Ok(page
        .image_bounds(5.0, 1.0)
        .into_iter()
        .map(|image| ImageBox {
            page: page_number,
            x: f64::from(image.x),
            y: f64::from(image.y),
            width: f64::from(image.width),
            height: f64::from(image.height),
        })
        .collect())
}

/// Read PDF bookmarks as 1-based page anchors.
pub fn outline_pages(path: &Path) -> Result<Vec<OutlinePage>> {
    Ok(outline_anchors(path)?
        .into_iter()
        .map(|anchor| OutlinePage {
            level: anchor.level,
            title: anchor.title,
            page: anchor.page,
        })
        .collect())
}

/// Read resolved PDF bookmarks, including destination Y in top-left-origin
/// points. Entries without a page destination remain the responsibility of the
/// full audit's bookmark diagnostics.
pub fn outline_anchors(path: &Path) -> Result<Vec<OutlineAnchor>> {
    pdfium::init(None)?;
    let path_text = path.to_str().ok_or_else(|| Error::Parse {
        path: path.to_path_buf(),
        message: "PDF path is not valid UTF-8".to_string(),
    })?;
    let library = liteparse_pdfium::Library::try_init().map_err(|error| Error::Pdfium {
        message: error.to_string(),
    })?;
    let document = library
        .load_document(path_text, None)
        .map_err(|error| Error::Parse {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
    let outline = document.outline();
    Ok(resolved_outline_anchors(&document, &outline))
}

#[derive(Debug, Clone, Serialize)]
pub struct PageAudit {
    pub page: usize,
    pub chars: usize,
    pub empty: bool,
    pub overflow: bool,
    pub visual: bool,
    pub role: PageRole,
    /// Fraction of page height for the first detected heading line.
    pub first_heading_fraction: f64,
    /// Fraction of page height for the last detected heading line.
    pub last_heading_fraction: f64,
    /// Fraction of page height for the largest detected heading line.
    pub title_heading_fraction: f64,
    pub text_left: f64,
    pub text_top: f64,
    pub text_right: f64,
    pub text_bottom: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct UnderfilledPage {
    pub page: usize,
    pub chars: usize,
    pub median_chars: usize,
    pub ratio: f64,
}

const DEFAULT_MARGIN_SIDE_MM: f64 = 16.5;
const DEFAULT_MARGIN_TOP_MM: f64 = 16.0;
const DEFAULT_MARGIN_BOTTOM_MM: f64 = 14.0;

const fn mm_to_pt(mm: f64) -> f64 {
    mm * 72.0 / 25.4
}

#[derive(Debug, Clone)]
pub struct AuditOptions {
    pub margin_x_pt: f64,
    pub margin_top_pt: f64,
    pub margin_bottom_pt: f64,
    pub min_font_pt: f64,
    pub max_line_chars: usize,
    /// 1-based pages that are deliberately sparse.
    pub intentional_pages: Vec<usize>,
}

impl Default for AuditOptions {
    fn default() -> Self {
        Self {
            margin_x_pt: mm_to_pt(DEFAULT_MARGIN_SIDE_MM),
            margin_top_pt: mm_to_pt(DEFAULT_MARGIN_TOP_MM),
            margin_bottom_pt: mm_to_pt(DEFAULT_MARGIN_BOTTOM_MM),
            min_font_pt: 6.0,
            max_line_chars: 0,
            intentional_pages: Vec::new(),
        }
    }
}

impl AuditOptions {
    /// Derive the content box from a style pack's resolved tokens. The
    /// absolute 6 pt floor remains until the table/label migration lands.
    pub fn from_tokens(tokens: &serde_json::Value) -> Self {
        let mm = |key: &str, default: f64| {
            tokens
                .get("layout")
                .and_then(|value| value.get(key))
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(default)
                * 72.0
                / 25.4
        };
        let audit = tokens.get("audit");
        let min_font_pt = audit
            .and_then(|value| value.get("min_font_pt"))
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(6.0);
        let max_line_chars = audit
            .and_then(|value| value.get("max_line_chars"))
            .and_then(serde_json::Value::as_u64)
            .map_or(0, |value| value as usize);
        let intentional_pages = audit
            .and_then(|value| value.get("intentional_pages"))
            .and_then(serde_json::Value::as_array)
            .map(|pages| {
                pages
                    .iter()
                    .filter_map(serde_json::Value::as_u64)
                    .map(|page| page as usize)
                    .filter(|page| *page > 0)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            margin_x_pt: mm("margin_side_mm", DEFAULT_MARGIN_SIDE_MM),
            margin_top_pt: mm("margin_top_mm", DEFAULT_MARGIN_TOP_MM),
            margin_bottom_pt: mm("margin_bottom_mm", DEFAULT_MARGIN_BOTTOM_MM),
            min_font_pt,
            max_line_chars,
            intentional_pages,
        }
    }
}

/// Additive audit configuration for style geometry and render-plan
/// expectations. Existing callers can continue using [`audit_pdf`] or
/// [`audit_pdf_with`] unchanged.
#[derive(Debug, Clone)]
pub struct AuditConfig {
    pub options: AuditOptions,
    /// Header artifact band height in PDF points.
    pub header_height_pt: f64,
    /// Footer artifact band height in PDF points.
    pub footer_height_pt: f64,
    /// Expected level-1 bookmark titles from the guide/render plan. `None`
    /// keeps standalone audit behavior; `Some` validates the complete set.
    pub expected_h1: Option<Vec<String>>,
    /// Eligible TOC titles from the render plan. `None` means standalone audit.
    pub expected_toc: Option<Vec<String>>,
    pub missing_glyph_detail_limit: usize,
    pub layout_violation_limit: usize,
}

impl Default for AuditConfig {
    fn default() -> Self {
        Self::new(AuditOptions::default())
    }
}

impl AuditConfig {
    pub fn new(options: AuditOptions) -> Self {
        Self {
            header_height_pt: options.margin_top_pt,
            footer_height_pt: options.margin_bottom_pt,
            options,
            expected_h1: None,
            expected_toc: None,
            missing_glyph_detail_limit: MISSING_GLYPH_DETAIL_LIMIT,
            layout_violation_limit: LAYOUT_VIOLATION_LIMIT,
        }
    }

    /// Resolve the same margin/font policy as [`AuditOptions::from_tokens`]
    /// plus explicit header/footer artifact bands.
    pub fn from_tokens(tokens: &serde_json::Value) -> Self {
        let options = AuditOptions::from_tokens(tokens);
        let mm = |key: &str, default: f64| {
            tokens
                .get("layout")
                .and_then(|value| value.get(key))
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(default)
                .max(0.0)
                * 72.0
                / 25.4
        };
        Self {
            header_height_pt: mm("header_height_mm", options.margin_top_pt * 25.4 / 72.0),
            footer_height_pt: mm("footer_height_mm", options.margin_bottom_pt * 25.4 / 72.0),
            options,
            ..Self::default()
        }
    }

    pub fn with_expected_h1(mut self, titles: impl IntoIterator<Item = String>) -> Self {
        self.expected_h1 = Some(titles.into_iter().collect());
        self
    }

    pub fn with_expected_toc(mut self, titles: impl IntoIterator<Item = String>) -> Self {
        self.expected_toc = Some(titles.into_iter().collect());
        self
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FontSizeCount {
    pub size: f64,
    pub chars: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct LayoutAudit {
    pub pdf: String,
    pub pages: usize,
    pub expected_pages: Option<usize>,
    pub page_count_ok: bool,
    pub empty_pages: Vec<usize>,
    pub overflow_pages: Vec<usize>,
    pub content_box_pages: Vec<usize>,
    pub underfilled_pages: Vec<UnderfilledPage>,
    pub page_roles: Vec<PageRoleEntry>,
    pub intentional_pages: Vec<usize>,
    pub figure_only_pages: Vec<usize>,
    pub table_only_pages: Vec<usize>,
    pub chapter_split_pages: Vec<usize>,
    pub orphan_heading_pages: Vec<usize>,
    pub bookmark_mismatches: Vec<String>,
    pub image_pages: usize,
    pub figure_captions: usize,
    pub figure_caption_pages: Vec<usize>,
    pub image_overflow_pages: Vec<usize>,
    pub layout_violations: Vec<LayoutViolation>,
    pub layout_violations_truncated: bool,
    pub footer_collision_pages: Vec<usize>,
    pub table_overflow_pages: Vec<usize>,
    pub missing_glyphs: usize,
    pub missing_glyph_details: Vec<MissingGlyphDetail>,
    pub missing_glyph_details_truncated: bool,
    pub tagged: bool,
    pub bookmarks: usize,
    /// Actual level-1 outline anchors used by chapter-split detection.
    pub h1_bookmarks: Vec<OutlineAnchor>,
    pub expected_h1: Option<Vec<String>>,
    pub h1_bookmark_set_ok: Option<bool>,
    pub internal_links: usize,
    pub internal_link_pages: Vec<usize>,
    /// `full` only when a render-plan expectation was supplied.
    pub toc_link_coverage: String,
    pub toc_link_issues: Vec<String>,
    pub min_font_size: f64,
    pub body_font_size: f64,
    pub code_font_size: Option<f64>,
    pub code_body_ratio: Option<f64>,
    pub font_sizes: Vec<FontSizeCount>,
    pub font_size_notes: Vec<String>,
    pub line_chars_p50: usize,
    pub line_chars_p90: usize,
    pub line_chars_plain_p50: usize,
    pub line_chars_plain_p90: usize,
    pub long_line_pages: Vec<usize>,
    pub passed: bool,
    pub issues: Vec<String>,
}

/// Audit a rendered PDF for empty pages, outside-page text and missing glyphs.
pub fn audit_pdf(path: &Path, expected_pages: Option<usize>) -> Result<LayoutAudit> {
    audit_pdf_with(path, expected_pages, AuditOptions::default())
}

pub fn audit_pdf_with(
    path: &Path,
    expected_pages: Option<usize>,
    options: AuditOptions,
) -> Result<LayoutAudit> {
    audit_pdf_with_config(path, expected_pages, AuditConfig::new(options))
}

/// Audit with explicit style artifact bands and an optional expected H1 set.
/// This is the additive integration point for build/render orchestration.
pub fn audit_pdf_with_config(
    path: &Path,
    expected_pages: Option<usize>,
    config: AuditConfig,
) -> Result<LayoutAudit> {
    let options = config.options.clone();
    pdfium::init(None)?;
    let path_text = path.to_str().ok_or_else(|| Error::Parse {
        path: path.to_path_buf(),
        message: "PDF path is not valid UTF-8".to_string(),
    })?;
    let library = liteparse_pdfium::Library::try_init().map_err(|error| Error::Pdfium {
        message: error.to_string(),
    })?;
    let document = library
        .load_document(path_text, None)
        .map_err(|error| Error::Parse {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;

    let pages = document.page_count().max(0) as usize;
    let tagged = document.is_tagged();
    let outline = document.outline();
    let bookmarks = outline.len();
    let mut page_evidence = Vec::with_capacity(pages);
    let mut empty_pages = Vec::new();
    let mut overflow_pages = Vec::new();
    let mut content_box_pages = BTreeSet::new();
    let mut orphan_heading_pages = Vec::new();
    let mut bookmark_mismatches = Vec::new();
    let mut image_pages = 0usize;
    let mut figure_captions = 0usize;
    let mut figure_caption_pages = Vec::new();
    let mut image_overflow_pages = BTreeSet::new();
    let mut footer_collision_pages = BTreeSet::new();
    let mut table_overflow_pages = BTreeSet::new();
    let mut layout_violations = ViolationCollector::new(config.layout_violation_limit);
    let mut missing_glyphs = 0usize;
    let mut missing_glyph_details = Vec::new();
    let mut missing_glyph_details_truncated = false;
    let mut min_font_size = f64::MAX;
    let mut page_texts: Vec<String> = Vec::with_capacity(pages);

    // Body text is the font size with the most characters in the document.
    // This keeps heading/orphan detection style-aware: revision bodies are
    // 11 pt, accessible bodies 12 pt, paper bodies 9.5 pt.
    let mut font_counts: BTreeMap<u32, usize> = BTreeMap::new();
    let mut code_font_counts: BTreeMap<u32, usize> = BTreeMap::new();
    let mut line_lengths: Vec<usize> = Vec::new();
    let mut plain_line_lengths: Vec<usize> = Vec::new();
    let mut long_line_pages = Vec::new();
    for index in 0..pages {
        let page = document.page(index as i32).map_err(|error| Error::Parse {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
        let text = page.text().map_err(|error| Error::Parse {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
        for char_index in 0..text.char_count() {
            if let Some(character) = text.char_at(char_index) {
                let size = character.font_size();
                if size > 0.0 {
                    let key = (size * 10.0).round() as u32;
                    *font_counts.entry(key).or_default() += 1;
                    if character
                        .font_name()
                        .is_some_and(|name| name.to_lowercase().contains("mono"))
                    {
                        *code_font_counts.entry(key).or_default() += 1;
                    }
                }
            }
        }
    }
    let body_font_size = if font_counts.len() < 2 {
        // A single-size fixture is usually a heading-only seed; use the
        // paper body default so a large bottom line is still checked.
        9.5
    } else {
        font_counts
            .iter()
            .max_by_key(|(_, count)| *count)
            .map(|(size, _)| f64::from(*size) / 10.0)
            .unwrap_or(9.5)
    };

    for index in 0..pages {
        let page = document.page(index as i32).map_err(|error| Error::Parse {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
        let width = f64::from(page.width());
        let height = f64::from(page.height());
        let view_box = page.view_box().unwrap_or(liteparse_pdfium::RectF {
            left: 0.0,
            top: height as f32,
            right: width as f32,
            bottom: 0.0,
        });
        let tags = content_tags(&page, &view_box, tagged);
        let text = page.text().map_err(|error| Error::Parse {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;

        let page_number = index + 1;
        let images = audit_images(
            &page,
            &view_box,
            tagged,
            &tags,
            config.header_height_pt,
            config.footer_height_pt,
        );
        let body_images = images
            .iter()
            .filter(|image| !image.artifact)
            .cloned()
            .collect::<Vec<_>>();
        let tables = audit_table_rects(&page, &view_box, tagged, &tags);
        if !body_images.is_empty() {
            image_pages += 1;
        }

        let mut chars;
        let mut page_text = String::new();
        let mut heading_lines: Vec<TextLine> = Vec::new();
        let mut body_line_ys: Vec<f64> = Vec::new();
        let mut lines: Vec<TextLine> = Vec::new();
        let mut current_line: Option<TextLine> = None;
        let mut page_line_lengths: Vec<usize> = Vec::new();
        let mut glyph_context: Vec<char> = Vec::new();
        let (mut left, mut top, mut right, mut bottom) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);

        let mut finish_line = |line: TextLine| {
            lines.push(line);
        };

        for char_index in 0..text.char_count() {
            let Some(character) = text.char_at(char_index) else {
                continue;
            };
            let code = character.unicode();
            let rect = character_rect(&character, height);
            let mcid = character.marked_content_id();
            let artifact = if tagged {
                mcid.is_none_or(|id| tags.artifact_mcids.contains(&id))
            } else {
                // Untagged lines are classified after their complete text is
                // known, so a body line entering the footer band is not
                // mistaken for a running footer merely by its position.
                false
            };
            if code == 0 || code == u32::from('\u{FFFD}') {
                missing_glyphs += 1;
                glyph_context.push(if code == 0 { '\0' } else { '\u{FFFD}' });
                if missing_glyph_details.len() < config.missing_glyph_detail_limit {
                    missing_glyph_details.push(missing_glyph_detail(
                        page_number,
                        code,
                        character.font_name(),
                        glyph_snippet(&glyph_context, code),
                        rect,
                    ));
                } else {
                    missing_glyph_details_truncated = true;
                }
                continue;
            }
            let Some(value) = char::from_u32(code) else {
                glyph_context.push('\u{FFFD}');
                continue;
            };
            glyph_context.push(value);
            if value.is_whitespace() {
                continue;
            }
            let size = character.font_size();
            if size > 0.0 {
                min_font_size = min_font_size.min(size);
            }
            let Some(rect) = rect else {
                continue;
            };
            left = left.min(rect.left);
            top = top.min(rect.top);
            right = right.max(rect.right);
            bottom = bottom.max(rect.bottom);
            match &mut current_line {
                Some(line) if (rect.top - line.bbox.top).abs() <= (line.size * 0.45).max(3.0) => {
                    if rect.left - line.bbox.right > size * 1.8 {
                        line.gaps += 1;
                    }
                    line.bbox.right = line.bbox.right.max(rect.right);
                    line.bbox.bottom = line.bbox.bottom.max(rect.bottom);
                    line.text.push(value);
                    line.size = line.size.max(size);
                    line.artifact &= artifact;
                }
                _ => {
                    if let Some(line) = current_line.take() {
                        finish_line(line);
                    }
                    current_line = Some(TextLine {
                        bbox: rect,
                        size,
                        text: value.to_string(),
                        gaps: 0,
                        artifact,
                    });
                }
            }
        }
        if let Some(line) = current_line.take() {
            finish_line(line);
        }
        for line in &mut lines {
            if in_header_or_footer_band(
                line.bbox,
                height,
                config.header_height_pt,
                config.footer_height_pt,
            ) && is_running_or_footer_pattern(&line.text)
            {
                line.artifact = true;
            }
        }
        page_text.clear();
        chars = 0;
        for line in &lines {
            if line.artifact {
                continue;
            }
            if !page_text.is_empty() {
                page_text.push(' ');
            }
            page_text.push_str(&line.text);
            chars += line
                .text
                .chars()
                .filter(|value| !value.is_whitespace())
                .count();
            let line_chars = line.text.trim().chars().count();
            if (line.size - body_font_size).abs() <= 0.6 && line_chars >= 20 {
                plain_line_lengths.push(line_chars);
                if line.gaps <= 1 {
                    page_line_lengths.push(line_chars);
                }
            }
            if line.size > body_font_size + 1.0 && line_chars > 2 {
                heading_lines.push(line.clone());
            } else {
                body_line_ys.push(line.bbox.top);
            }
        }

        let captions = count_figure_captions(&page_text);
        if captions > 0 {
            figure_captions += captions;
            figure_caption_pages.push(page_number);
        }
        page_texts.push(compact(&page_text));

        let footer_top = height - config.footer_height_pt;
        let mut footer_boxes = lines
            .iter()
            .filter(|line| line.artifact && line.bbox.bottom > footer_top - FRAME_TOLERANCE_PT)
            .map(|line| line.bbox)
            .collect::<Vec<_>>();
        footer_boxes.extend(
            images
                .iter()
                .filter(|image| {
                    image.artifact && image.bbox.bottom > footer_top - FRAME_TOLERANCE_PT
                })
                .map(|image| image.bbox),
        );

        let mut overflow = false;
        for line in &lines {
            if line.artifact {
                continue;
            }
            if line.bbox.outside_page(width, height) {
                overflow = true;
            }
            if line.bbox.outside_frame(width, height, &options) {
                content_box_pages.insert(page_number);
                layout_violations.push(LayoutViolation {
                    page: page_number,
                    kind: LayoutViolationKind::BodyFrame,
                    bbox: line.bbox.to_layout_rect(),
                    text: Some(bounded_text(&line.text, 240)),
                    source: ViolationSource::Text,
                });
            }
            if footer_boxes
                .iter()
                .any(|footer| line.bbox.intersects(*footer))
            {
                footer_collision_pages.insert(page_number);
                layout_violations.push(LayoutViolation {
                    page: page_number,
                    kind: LayoutViolationKind::FooterCollision,
                    bbox: line.bbox.to_layout_rect(),
                    text: Some(bounded_text(&line.text, 240)),
                    source: ViolationSource::Text,
                });
            }
        }
        for image in &body_images {
            if image.bbox.outside_page(width, height) {
                image_overflow_pages.insert(page_number);
            }
            if image.bbox.outside_frame(width, height, &options) {
                content_box_pages.insert(page_number);
                layout_violations.push(LayoutViolation {
                    page: page_number,
                    kind: LayoutViolationKind::ImageOverflow,
                    bbox: image.bbox.to_layout_rect(),
                    text: None,
                    source: ViolationSource::Image,
                });
            }
            if footer_boxes
                .iter()
                .any(|footer| image.bbox.intersects(*footer))
            {
                footer_collision_pages.insert(page_number);
                layout_violations.push(LayoutViolation {
                    page: page_number,
                    kind: LayoutViolationKind::FooterCollision,
                    bbox: image.bbox.to_layout_rect(),
                    text: None,
                    source: ViolationSource::Image,
                });
            }
        }
        for table in &tables {
            if table.outside_frame(width, height, &options) {
                content_box_pages.insert(page_number);
                table_overflow_pages.insert(page_number);
                layout_violations.push(LayoutViolation {
                    page: page_number,
                    kind: LayoutViolationKind::TableOverflow,
                    bbox: table.to_layout_rect(),
                    text: None,
                    source: ViolationSource::Table,
                });
            }
            if footer_boxes.iter().any(|footer| table.intersects(*footer)) {
                footer_collision_pages.insert(page_number);
                layout_violations.push(LayoutViolation {
                    page: page_number,
                    kind: LayoutViolationKind::FooterCollision,
                    bbox: table.to_layout_rect(),
                    text: None,
                    source: ViolationSource::Table,
                });
            }
        }

        if overflow {
            overflow_pages.push(page_number);
        }
        if chars < 5 {
            empty_pages.push(page_number);
        }
        let orphan_headings = heading_lines
            .iter()
            .filter(|line| line.bbox.top >= options.margin_top_pt)
            .cloned()
            .collect::<Vec<_>>();
        if has_orphan_heading(&orphan_headings, &body_line_ys, height) {
            orphan_heading_pages.push(page_number);
        }
        let visual = !body_images.is_empty() || captions > 0;
        let mut role = classify_page(
            page_number,
            chars,
            visual,
            &page_text,
            heading_lines
                .iter()
                .map(|line| line.size)
                .fold(0.0, f64::max),
            body_font_size,
        );
        if options.intentional_pages.contains(&page_number) {
            role = PageRole::IntentionalBlank;
        }
        let first_heading_fraction = heading_lines
            .iter()
            .map(|line| (line.bbox.top / height).clamp(0.0, 1.0))
            .reduce(f64::min)
            .unwrap_or(0.0);
        let last_heading_fraction = heading_lines
            .iter()
            .map(|line| (line.bbox.top / height).clamp(0.0, 1.0))
            .reduce(f64::max)
            .unwrap_or(0.0);
        let title_heading_fraction = heading_lines
            .iter()
            .max_by(|left, right| left.size.total_cmp(&right.size))
            .map(|line| (line.bbox.top / height).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        let touched = !lines.is_empty();
        let report = PageAudit {
            page: page_number,
            chars,
            empty: chars < 5,
            overflow,
            visual,
            role,
            first_heading_fraction,
            last_heading_fraction,
            title_heading_fraction,
            text_left: if touched { left } else { 0.0 },
            text_top: if touched { top } else { 0.0 },
            text_right: if touched { right } else { 0.0 },
            text_bottom: if touched { bottom } else { 0.0 },
        };
        if page_line_lengths
            .iter()
            .any(|count| options.max_line_chars > 0 && *count > options.max_line_chars)
        {
            long_line_pages.push(page_number);
        }
        line_lengths.extend(page_line_lengths);
        page_evidence.push(PageEvidence {
            report,
            heading_lines,
            body_line_ys,
            body_images,
            tables,
            height,
        });
    }

    let page_reports = page_evidence
        .iter()
        .map(|evidence| evidence.report.clone())
        .collect::<Vec<_>>();
    let underfilled_pages = detect_underfilled(&page_reports);
    let page_roles = page_reports
        .iter()
        .map(|page| PageRoleEntry {
            page: page.page,
            role: page.role,
            chars: page.chars,
            visual: page.visual,
        })
        .collect::<Vec<_>>();
    let figure_only_pages = page_roles
        .iter()
        .filter(|entry| entry.role == PageRole::FigurePage)
        .map(|entry| entry.page)
        .collect::<Vec<_>>();
    let table_only_pages = page_roles
        .iter()
        .filter(|entry| entry.role == PageRole::TablePage)
        .map(|entry| entry.page)
        .collect::<Vec<_>>();
    let h1_bookmarks = resolved_outline_anchors(&document, &outline)
        .into_iter()
        .filter(|anchor| anchor.level == 1)
        .collect::<Vec<_>>();
    let chapter_split_pages = detect_chapter_splits(&page_evidence, &h1_bookmarks);
    let expected_h1 = config.expected_h1.clone();
    let h1_bookmark_set_ok = expected_h1
        .as_ref()
        .map(|expected| validate_expected_h1(expected, &h1_bookmarks, &mut bookmark_mismatches));
    let content_box_pages = content_box_pages.into_iter().collect::<Vec<_>>();
    let image_overflow_pages = image_overflow_pages.into_iter().collect::<Vec<_>>();
    let footer_collision_pages = footer_collision_pages.into_iter().collect::<Vec<_>>();
    let table_overflow_pages = table_overflow_pages.into_iter().collect::<Vec<_>>();
    let page_count_ok = expected_pages.is_none_or(|expected| expected == pages);
    let mut sorted_lines = line_lengths;
    sorted_lines.sort_unstable();
    let line_chars_p50 = percentile(&sorted_lines, 0.50);
    let line_chars_p90 = percentile(&sorted_lines, 0.90);
    plain_line_lengths.sort_unstable();
    let line_chars_plain_p50 = percentile(&plain_line_lengths, 0.50);
    let line_chars_plain_p90 = percentile(&plain_line_lengths, 0.90);
    let font_sizes = font_counts
        .iter()
        .map(|(size, chars)| FontSizeCount {
            size: f64::from(*size) / 10.0,
            chars: *chars,
        })
        .collect::<Vec<_>>();
    let code_font_size = code_font_counts
        .iter()
        .max_by_key(|(_, chars)| *chars)
        .map(|(size, _)| f64::from(*size) / 10.0);
    let code_body_ratio = code_font_size.map(|size| size / body_font_size);
    let mut issues = Vec::new();
    if !page_count_ok {
        issues.push(format!(
            "page count is {pages}, expected {}",
            expected_pages.unwrap_or_default()
        ));
    }
    if !empty_pages.is_empty() {
        issues.push(format!("empty pages: {empty_pages:?}"));
    }
    if !overflow_pages.is_empty() {
        issues.push(format!("text outside page: {overflow_pages:?}"));
    }
    if !content_box_pages.is_empty() {
        issues.push(format!(
            "body content outside the content box: {content_box_pages:?}"
        ));
    }
    if !footer_collision_pages.is_empty() {
        issues.push(format!(
            "body/footer collisions: {footer_collision_pages:?}"
        ));
    }
    if !table_overflow_pages.is_empty() {
        issues.push(format!("table overflow: {table_overflow_pages:?}"));
    }
    if !orphan_heading_pages.is_empty() {
        issues.push(format!(
            "possible orphan headings at page bottom: {orphan_heading_pages:?}"
        ));
    }
    if !chapter_split_pages.is_empty() {
        issues.push(format!(
            "possible chapter opener split across pages: {chapter_split_pages:?}"
        ));
    }

    for entry in &outline {
        let Some(page_index) = entry.page_index else {
            bookmark_mismatches.push(format!(
                "bookmark {:?} has no page destination",
                entry.title
            ));
            continue;
        };
        let Some(text) = page_texts.get(page_index as usize) else {
            bookmark_mismatches.push(format!(
                "bookmark {:?} points to missing page {}",
                entry.title,
                page_index + 1
            ));
            continue;
        };
        let title = compact(&entry.title);
        if !title.is_empty() && !text.contains(&title) {
            bookmark_mismatches.push(format!(
                "bookmark {:?} does not appear on page {}",
                entry.title,
                page_index + 1
            ));
        }
    }
    if !bookmark_mismatches.is_empty() {
        let shown = bookmark_mismatches
            .iter()
            .take(5)
            .cloned()
            .collect::<Vec<_>>()
            .join("; ");
        issues.push(format!(
            "{} bookmark destination mismatch(es): {shown}",
            bookmark_mismatches.len()
        ));
    }
    if !image_overflow_pages.is_empty() {
        issues.push(format!(
            "image/figure outside the page: {image_overflow_pages:?}"
        ));
    }
    if missing_glyphs > 0 {
        issues.push(format!("missing glyphs: {missing_glyphs}"));
    }
    if !tagged {
        issues.push("PDF is not tagged".to_string());
    }
    if bookmarks == 0 {
        issues.push("PDF has no bookmarks".to_string());
    }
    if min_font_size != f64::MAX && min_font_size < options.min_font_pt {
        issues.push(format!(
            "text below {:.1} pt: {min_font_size:.1} pt",
            options.min_font_pt
        ));
    }
    if !long_line_pages.is_empty() {
        issues.push(format!(
            "lines above {} characters: {long_line_pages:?}",
            options.max_line_chars
        ));
    }
    let mut toc_link_issues = Vec::new();
    let links = crate::internal_links::internal_links(path).unwrap_or_default();
    let mut internal_link_pages = links.iter().map(|link| link.page).collect::<Vec<_>>();
    internal_link_pages.sort_unstable();
    internal_link_pages.dedup();
    let toc_link_coverage = if let Some(expected) = &config.expected_toc {
        if links.len() < expected.len() {
            toc_link_issues.push(format!(
                "TOC links: {} internal destinations for {} eligible entries",
                links.len(),
                expected.len()
            ));
        }
        if let Some(page) = links
            .iter()
            .find(|link| link.dest_page == 0 || link.dest_page > pages)
        {
            toc_link_issues.push(format!(
                "TOC link on page {} has invalid destination page {}",
                page.page, page.dest_page
            ));
        }
        let mut per_page = std::collections::BTreeMap::<usize, usize>::new();
        for link in &links {
            *per_page.entry(link.page).or_default() += 1;
        }
        let toc_page = per_page
            .into_iter()
            .max_by_key(|(page, count)| (*count, usize::MAX - *page))
            .map(|(page, _)| page);
        for title in expected {
            let wanted = compact(title);
            if wanted.is_empty() {
                continue;
            }
            let anchor = outline.iter().find(|entry| {
                let have = compact(&entry.title);
                have.contains(&wanted) || wanted.contains(&have)
            });
            let Some(anchor) = anchor else {
                toc_link_issues.push(format!("TOC entry {title:?} has no destination bookmark"));
                continue;
            };
            let Some(toc_page) = toc_page else {
                continue;
            };
            let destination = anchor
                .page_index
                .map_or(1, |index| (index + 1).max(0) as usize);
            if !links
                .iter()
                .any(|link| link.page == toc_page && link.dest_page == destination)
            {
                toc_link_issues.push(format!(
                    "TOC entry {title:?} has no internal link to destination page {destination}"
                ));
            }
        }
        toc_link_issues.truncate(10);
        "full".to_string()
    } else {
        "partial".to_string()
    };
    for issue in &toc_link_issues {
        issues.push(issue.clone());
    }
    let passed = issues.is_empty();
    let (layout_violations, layout_violations_truncated) = layout_violations.into_parts();

    Ok(LayoutAudit {
        pdf: path.display().to_string(),
        pages,
        expected_pages,
        page_count_ok,
        empty_pages,
        overflow_pages,
        content_box_pages,
        underfilled_pages,
        page_roles,
        intentional_pages: options.intentional_pages.clone(),
        figure_only_pages,
        table_only_pages,
        chapter_split_pages,
        orphan_heading_pages,
        bookmark_mismatches,
        image_pages,
        figure_captions,
        figure_caption_pages,
        image_overflow_pages,
        layout_violations,
        layout_violations_truncated,
        footer_collision_pages,
        table_overflow_pages,
        missing_glyphs,
        missing_glyph_details,
        missing_glyph_details_truncated,
        tagged,
        bookmarks,
        h1_bookmarks,
        expected_h1,
        h1_bookmark_set_ok,
        internal_links: links.len(),
        internal_link_pages,
        toc_link_coverage,
        toc_link_issues,
        min_font_size: if min_font_size == f64::MAX {
            0.0
        } else {
            min_font_size
        },
        body_font_size,
        code_font_size,
        code_body_ratio,
        font_sizes,
        font_size_notes: font_size_notes(&font_counts, body_font_size),
        line_chars_p50,
        line_chars_p90,
        line_chars_plain_p50,
        line_chars_plain_p90,
        long_line_pages,
        passed,
        issues,
    })
}

fn font_size_notes(font_counts: &BTreeMap<u32, usize>, body_font_size: f64) -> Vec<String> {
    let mut notes = Vec::new();
    for (size, chars) in font_counts {
        let size = f64::from(*size) / 10.0;
        if size < 2.0 {
            notes.push(format!(
                "{size:.1} pt: {chars} char(s), treated as PDF metadata/artifact; verify only if visible"
            ));
        } else if size < body_font_size - 2.0 && *chars < 20 {
            notes.push(format!(
                "{size:.1} pt: {chars} char(s), likely a label/footnote or extraction artifact"
            ));
        }
    }
    notes
}

fn percentile(sorted: &[usize], fraction: f64) -> usize {
    if sorted.is_empty() {
        return 0;
    }
    let index = ((sorted.len() - 1) as f64 * fraction).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

const FRAME_TOLERANCE_PT: f64 = 4.0;
const STRANDED_H1_FRACTION: f64 = 0.78;

#[derive(Debug, Clone, Copy, PartialEq)]
struct AuditRect {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl AuditRect {
    fn from_edges(left: f64, top: f64, right: f64, bottom: f64) -> Option<Self> {
        if ![left, top, right, bottom].into_iter().all(f64::is_finite) {
            return None;
        }
        Some(Self {
            left: left.min(right),
            top: top.min(bottom),
            right: left.max(right),
            bottom: top.max(bottom),
        })
    }

    fn to_layout_rect(self) -> crate::layout::Rect {
        crate::layout::Rect {
            x: self.left as f32,
            y: self.top as f32,
            width: (self.right - self.left) as f32,
            height: (self.bottom - self.top) as f32,
        }
    }

    fn intersects(self, other: Self) -> bool {
        self.left < other.right
            && self.right > other.left
            && self.top < other.bottom
            && self.bottom > other.top
    }

    fn outside_page(self, width: f64, height: f64) -> bool {
        self.left < -1.0
            || self.top < -1.0
            || self.right > width + 1.0
            || self.bottom > height + 1.0
    }

    fn outside_frame(self, width: f64, height: f64, options: &AuditOptions) -> bool {
        self.left < options.margin_x_pt - FRAME_TOLERANCE_PT
            || self.top < options.margin_top_pt - FRAME_TOLERANCE_PT
            || self.right > width - options.margin_x_pt + FRAME_TOLERANCE_PT
            || self.bottom > height - options.margin_bottom_pt + FRAME_TOLERANCE_PT
    }
}

#[derive(Debug, Clone)]
struct TextLine {
    bbox: AuditRect,
    size: f64,
    text: String,
    gaps: usize,
    artifact: bool,
}

#[derive(Debug, Clone)]
struct AuditImage {
    bbox: AuditRect,
    artifact: bool,
}

#[derive(Debug, Clone)]
struct PageEvidence {
    report: PageAudit,
    heading_lines: Vec<TextLine>,
    body_line_ys: Vec<f64>,
    body_images: Vec<AuditImage>,
    tables: Vec<AuditRect>,
    height: f64,
}

#[derive(Debug, Default)]
struct ContentTags {
    artifact_mcids: BTreeSet<i32>,
    table_mcids: BTreeSet<i32>,
}

struct ViolationCollector {
    items: Vec<LayoutViolation>,
    limit: usize,
    truncated: bool,
}

impl ViolationCollector {
    fn new(limit: usize) -> Self {
        Self {
            items: Vec::new(),
            limit,
            truncated: false,
        }
    }

    fn push(&mut self, violation: LayoutViolation) {
        if self.items.len() < self.limit {
            self.items.push(violation);
        } else {
            self.truncated = true;
        }
    }

    fn into_parts(self) -> (Vec<LayoutViolation>, bool) {
        (self.items, self.truncated)
    }
}

fn character_rect(character: &liteparse_pdfium::TextChar<'_>, height: f64) -> Option<AuditRect> {
    character
        .char_box()
        .and_then(|bbox| {
            AuditRect::from_edges(
                bbox.left,
                height - bbox.top,
                bbox.right,
                height - bbox.bottom,
            )
        })
        .or_else(|| {
            character.origin().and_then(|(x, y)| {
                let size = character.font_size();
                AuditRect::from_edges(x, height - y - size, x + size * 0.6, height - y)
            })
        })
}

fn content_tags(
    page: &liteparse_pdfium::Page<'_, '_>,
    view_box: &liteparse_pdfium::RectF,
    tagged: bool,
) -> ContentTags {
    let mut tags = ContentTags::default();
    if !tagged {
        return tags;
    }
    for node in page.struct_tree(view_box) {
        let role = node.role.to_ascii_lowercase();
        let target = if matches!(role.as_str(), "artifact" | "header" | "footer") {
            Some(&mut tags.artifact_mcids)
        } else if role == "table" {
            Some(&mut tags.table_mcids)
        } else {
            None
        };
        if let Some(target) = target {
            target.extend(node.mcids);
        }
    }
    tags
}

fn audit_images(
    page: &liteparse_pdfium::Page<'_, '_>,
    view_box: &liteparse_pdfium::RectF,
    tagged: bool,
    tags: &ContentTags,
    header_height: f64,
    footer_height: f64,
) -> Vec<AuditImage> {
    let width = f64::from(page.width());
    let height = f64::from(page.height());
    let mut images = Vec::new();
    for index in 0..page.object_count() {
        let Some(object) = page.object(index) else {
            continue;
        };
        if object.kind() != liteparse_pdfium::PageObjectKind::Image {
            continue;
        }
        let Some(bounds) = object.bounds() else {
            continue;
        };
        let image_width = f64::from(bounds.right - bounds.left);
        let image_height = f64::from(bounds.top - bounds.bottom);
        if image_width < 5.0 || image_height < 5.0 || (image_width > width && image_height > height)
        {
            continue;
        }
        let viewport = page.bounds_to_viewport(view_box, &bounds);
        let Some(bbox) = AuditRect::from_edges(
            f64::from(viewport.left),
            f64::from(viewport.top),
            f64::from(viewport.right),
            f64::from(viewport.bottom),
        ) else {
            continue;
        };
        let mcid = object.image_metadata().and_then(|metadata| {
            (metadata.marked_content_id >= 0).then_some(metadata.marked_content_id)
        });
        let artifact = if tagged {
            mcid.is_none_or(|id| tags.artifact_mcids.contains(&id))
        } else {
            // Untagged image artifacts can only be identified by complete band
            // containment; an image entering the band remains body content.
            let header_bottom = header_height + FRAME_TOLERANCE_PT;
            let footer_top = height - footer_height - FRAME_TOLERANCE_PT;
            bbox.bottom <= header_bottom || bbox.top >= footer_top
        };
        images.push(AuditImage { bbox, artifact });
    }
    images
}

fn audit_table_rects(
    page: &liteparse_pdfium::Page<'_, '_>,
    view_box: &liteparse_pdfium::RectF,
    tagged: bool,
    tags: &ContentTags,
) -> Vec<AuditRect> {
    if tagged {
        return page
            .struct_tree(view_box)
            .into_iter()
            .filter(|node| {
                node.role.eq_ignore_ascii_case("Table")
                    && node.mcids.iter().any(|id| tags.table_mcids.contains(id))
            })
            .filter_map(|node| node.bbox)
            .filter_map(|rect| {
                AuditRect::from_edges(
                    f64::from(rect.left),
                    f64::from(rect.top),
                    f64::from(rect.right),
                    f64::from(rect.bottom),
                )
            })
            .collect();
    }

    // Conservative untagged fallback: two long horizontal and two long
    // vertical rules are sufficient table evidence to retain a table bbox.
    let paths = page.path_objects(view_box);
    let horizontal = paths
        .iter()
        .filter(|path| {
            path.bbox.right - path.bbox.left >= 80.0 && path.bbox.top - path.bbox.bottom <= 4.0
        })
        .count();
    let vertical = paths
        .iter()
        .filter(|path| {
            path.bbox.top - path.bbox.bottom >= 30.0 && path.bbox.right - path.bbox.left <= 4.0
        })
        .count();
    if horizontal < 2 || vertical < 2 {
        return Vec::new();
    }
    let mut left = f64::MAX;
    let mut top = f64::MAX;
    let mut right = f64::MIN;
    let mut bottom = f64::MIN;
    for path in paths {
        left = left.min(f64::from(path.bbox.left));
        top = top.min(f64::from(path.bbox.top));
        right = right.max(f64::from(path.bbox.right));
        bottom = bottom.max(f64::from(path.bbox.bottom));
    }
    AuditRect::from_edges(left, top, right, bottom)
        .into_iter()
        .collect()
}

fn in_header_or_footer_band(
    rect: AuditRect,
    height: f64,
    header_height: f64,
    footer_height: f64,
) -> bool {
    let center = (rect.top + rect.bottom) / 2.0;
    center <= header_height + FRAME_TOLERANCE_PT
        || center >= height - footer_height - FRAME_TOLERANCE_PT
}

fn is_running_or_footer_pattern(text: &str) -> bool {
    let value = compact(text);
    if value.is_empty() {
        return false;
    }
    value.contains("folisift")
        || value.contains("github.com/aylmz0/folisift")
        || value.contains("okumanotu")
        || (value.contains('·') && value.chars().count() <= 160)
        || value.starts_with("sayfa")
        || value.starts_with("page")
        || (value.chars().any(|character| character.is_ascii_digit())
            && value.chars().all(|character| {
                character.is_ascii_digit() || matches!(character, '/' | '-' | '–' | '.')
            }))
}

fn bounded_text(text: &str, limit: usize) -> String {
    let mut shown = text.chars().take(limit).collect::<String>();
    if text.chars().count() > limit {
        shown.push('…');
    }
    shown
}

fn missing_glyph_detail(
    page: usize,
    codepoint: u32,
    font: Option<String>,
    snippet: String,
    bbox: Option<AuditRect>,
) -> MissingGlyphDetail {
    MissingGlyphDetail {
        page,
        codepoint,
        font,
        snippet,
        bbox: bbox.map(AuditRect::to_layout_rect),
        reason: bbox
            .is_none()
            .then(|| "PDFium did not expose a glyph bounding box".to_string()),
    }
}

fn glyph_snippet(context: &[char], codepoint: u32) -> String {
    let start = context.len().saturating_sub(81);
    let mut snippet = String::new();
    if start > 0 {
        snippet.push('…');
    }
    for &character in &context[start..] {
        match character {
            '\0' => snippet.push_str("[U+0000]"),
            '\u{FFFD}' => snippet.push_str("[U+FFFD]"),
            character if character.is_control() => {
                snippet.push_str(&format!("[U+{:04X}]", character as u32));
            }
            character => snippet.push(character),
        }
    }
    if snippet.is_empty() {
        snippet.push_str(&format!("U+{codepoint:04X}"));
    }
    bounded_text(&snippet, 160)
}

fn resolved_outline_anchors(
    document: &liteparse_pdfium::Document<'_>,
    outline: &[liteparse_pdfium::OutlineEntry],
) -> Vec<OutlineAnchor> {
    outline
        .iter()
        .filter_map(|entry| {
            let page_index = usize::try_from(entry.page_index?).ok()?;
            let page = document.page(page_index as i32).ok()?;
            let y = entry.y.and_then(|y| {
                page.view_box().map(|view_box| {
                    let (_, y) = page.page_to_viewport(&view_box, 0.0, y);
                    f64::from(y)
                })
            });
            Some(OutlineAnchor {
                level: entry.level,
                title: entry.title.clone(),
                page: page_index + 1,
                y,
            })
        })
        .collect()
}

fn validate_expected_h1(
    expected: &[String],
    actual: &[OutlineAnchor],
    mismatches: &mut Vec<String>,
) -> bool {
    let expected = expected
        .iter()
        .map(|title| (compact(title), title.clone()))
        .collect::<BTreeMap<_, _>>();
    let actual = actual
        .iter()
        .map(|anchor| (compact(&anchor.title), anchor.title.clone()))
        .collect::<BTreeMap<_, _>>();
    let expected_keys = expected.keys().collect::<BTreeSet<_>>();
    let actual_keys = actual.keys().collect::<BTreeSet<_>>();
    for title in expected_keys.difference(&actual_keys) {
        mismatches.push(format!(
            "missing expected H1 bookmark {:?}",
            expected.get(*title).expect("expected title")
        ));
    }
    for title in actual_keys.difference(&expected_keys) {
        mismatches.push(format!(
            "unexpected H1 bookmark {:?}",
            actual.get(*title).expect("actual title")
        ));
    }
    expected_keys == actual_keys
}

static FIGURE_CAPTION_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r#"(?i)(şekil|figure)[”"\x27]?\s*\d+"#).expect("valid figure caption regex")
});

fn count_figure_captions(page_text: &str) -> usize {
    FIGURE_CAPTION_RE.find_iter(page_text).count()
}

/// Flag pages whose body text is far below the normal body density.
///
/// Page roles carry the intent: front matter, TOC, chapter openers, figure and
/// table pages, and explicit intentional pages are exempt. The threshold is
/// intentionally conservative: a page must be below 35% of the median body
/// page to be reported. This is a review gate, not a claim that every short
/// page is bad.
fn classify_page(
    page: usize,
    chars: usize,
    visual: bool,
    text: &str,
    max_heading_size: f64,
    body_font_size: f64,
) -> PageRole {
    if page == 1 {
        return PageRole::FrontMatter;
    }
    let lower = text.to_lowercase().replace('\u{0307}', "");
    let head = lower.chars().take(240).collect::<String>();
    let compact_head = head.split_whitespace().collect::<String>();
    if chars >= 80
        && (compact_head.contains("içindekiler") || compact_head.contains("contents"))
        && (lower.contains("....") || lower.matches(char::is_numeric).count() > 7)
    {
        return PageRole::Toc;
    }
    if chars < 5 {
        return PageRole::Body;
    }
    if visual && chars < 250 {
        return PageRole::FigurePage;
    }
    if chars < 1500 && max_heading_size >= body_font_size * 1.9 {
        return PageRole::ChapterOpener;
    }
    if lower.contains("tablo") && chars < 500 {
        return PageRole::TablePage;
    }
    PageRole::Body
}

fn detect_chapter_splits(pages: &[PageEvidence], anchors: &[OutlineAnchor]) -> Vec<usize> {
    let mut splits = BTreeSet::new();
    for anchor in anchors.iter().filter(|anchor| anchor.level == 1) {
        let Some(page) = pages.get(anchor.page.saturating_sub(1)) else {
            continue;
        };
        let Some(anchor_y) = anchor.y else {
            continue;
        };
        let title = compact(&anchor.title);
        let Some(heading) = page.heading_lines.iter().find(|line| {
            compact(&line.text) == title
                && (line.bbox.top - anchor_y).abs() <= (line.size * 2.0).max(24.0)
        }) else {
            continue;
        };
        if heading.bbox.top / page.height <= STRANDED_H1_FRACTION {
            continue;
        }
        let body_below = page
            .body_line_ys
            .iter()
            .any(|y| *y > heading.bbox.bottom + 2.0)
            || page
                .body_images
                .iter()
                .any(|image| image.bbox.bottom > heading.bbox.bottom + 2.0)
            || page
                .tables
                .iter()
                .any(|table| table.bottom > heading.bbox.bottom + 2.0);
        if std::env::var("FOLISIFT_AUDIT_DEBUG").is_ok() {
            eprintln!(
                "chapter anchor page {} title {:?}: heading {:.1}..{:.1}, body_below={body_below}, body_ys={:?}",
                page.report.page,
                anchor.title,
                heading.bbox.top,
                heading.bbox.bottom,
                page.body_line_ys
            );
        }
        if !body_below {
            splits.insert(page.report.page);
        }
    }
    splits.into_iter().collect()
}

fn detect_underfilled(pages: &[PageAudit]) -> Vec<UnderfilledPage> {
    let mut counts = pages
        .iter()
        .filter(|page| !page.visual && page.chars >= 100)
        .map(|page| page.chars)
        .collect::<Vec<_>>();
    counts.sort_unstable();
    let Some(median) = counts.get(counts.len() / 2).copied() else {
        return Vec::new();
    };
    let threshold = (median as f64 * 0.35).max(100.0);
    pages
        .iter()
        .filter(|page| {
            !page.visual
                && !page.role.is_intentional()
                && page.chars >= 5
                && (page.chars as f64) < threshold
        })
        .map(|page| UnderfilledPage {
            page: page.page,
            chars: page.chars,
            median_chars: median,
            ratio: if median == 0 {
                0.0
            } else {
                page.chars as f64 / median as f64
            },
        })
        .collect()
}

/// Case- and spacing-insensitive form used for bookmark destination checks.
///
/// Headings in the paper layout are letter-spaced, so “D.1 Derleme” may extract
/// as `D.1 D E R L E M E`. Removing all whitespace makes both forms comparable.
/// Turkish dotted/dotless i is folded to a plain `i`.
fn compact(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_whitespace())
        .flat_map(|character| match character {
            'İ' | 'I' | 'ı' => "i".chars().collect::<Vec<_>>(),
            '\u{0307}' => Vec::new(),
            other => other.to_lowercase().collect::<Vec<_>>(),
        })
        .collect()
}

fn has_orphan_heading(heading_lines: &[TextLine], body_line_ys: &[f64], height: f64) -> bool {
    heading_lines.iter().any(|line| {
        line.bbox.top / height > STRANDED_H1_FRACTION
            && line.text.trim().chars().count() > 2
            && !body_line_ys
                .iter()
                .any(|body_y| *body_y > line.bbox.bottom + 2.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_style_aware_audit_margins() {
        let tokens = serde_json::json!({
            "layout": {
                "margin_top_mm": 18,
                "margin_bottom_mm": 16,
                "margin_side_mm": 32,
                "header_height_mm": 12,
                "footer_height_mm": 10
            },
            "audit": {"min_font_pt": 7.0}
        });
        let options = AuditOptions::from_tokens(&tokens);
        assert!((options.margin_x_pt - 90.7).abs() < 0.2);
        assert!((options.margin_top_pt - 51.0).abs() < 0.2);
        assert!((options.margin_bottom_pt - 45.4).abs() < 0.2);
        assert!((options.min_font_pt - 7.0).abs() < 0.01);
        let config = AuditConfig::from_tokens(&tokens);
        assert!((config.header_height_pt - 34.0).abs() < 0.2);
        assert!((config.footer_height_pt - 28.3).abs() < 0.2);
    }

    fn text_line(top: f64, size: f64, text: &str) -> TextLine {
        TextLine {
            bbox: AuditRect {
                left: 60.0,
                top,
                right: 400.0,
                bottom: top + size,
            },
            size,
            text: text.to_string(),
            gaps: 0,
            artifact: false,
        }
    }

    #[test]
    fn detects_a_heading_with_no_body_below_it() {
        let headings = vec![text_line(760.0, 14.0, "D.1 Derleme")];
        assert!(has_orphan_heading(&headings, &[], 842.0));
        assert!(!has_orphan_heading(&headings, &[800.0], 842.0));
        assert!(has_orphan_heading(&headings, &[400.0], 842.0));
    }

    #[test]
    fn ignores_a_large_line_near_the_top() {
        let headings = vec![text_line(100.0, 14.0, "D.1 Derleme")];
        assert!(!has_orphan_heading(&headings, &[], 842.0));
    }

    #[test]
    fn compacts_letter_spaced_headings_and_turkish_i() {
        assert_eq!(compact("D.1 D E R L E M E"), compact("d.1derleme"));
        assert_eq!(compact("KISALTMALAR"), compact("Kısaltmalar"));
        assert_eq!(compact("İÇİNDEKİLER"), compact("içindekiler"));
    }

    #[test]
    fn counts_figure_captions() {
        assert_eq!(count_figure_captions("“Şekil” 1 Açıklama"), 1);
        assert_eq!(count_figure_captions("Figure 2.1 Example and Figure 3"), 2);
        assert_eq!(count_figure_captions("no caption"), 0);
    }

    #[test]
    fn missing_glyph_without_bbox_has_an_explicit_reason() {
        let detail = missing_glyph_detail(
            3,
            0,
            Some("FixtureFont".to_string()),
            "before [U+0000] after".to_string(),
            None,
        );
        assert_eq!(detail.page, 3);
        assert_eq!(detail.codepoint, 0);
        assert!(detail.bbox.is_none());
        assert!(
            detail
                .reason
                .as_deref()
                .is_some_and(|reason| !reason.is_empty())
        );
    }

    #[test]
    fn expected_h1_validation_detects_partial_bookmark_loss() {
        let actual = vec![OutlineAnchor {
            level: 1,
            title: "Alpha".to_string(),
            page: 1,
            y: Some(100.0),
        }];
        let mut mismatches = Vec::new();
        assert!(!validate_expected_h1(
            &["Alpha".to_string(), "Beta".to_string()],
            &actual,
            &mut mismatches,
        ));
        assert!(mismatches.iter().any(|value| value.contains("Beta")));
        mismatches.clear();
        assert!(validate_expected_h1(
            &["Alpha".to_string()],
            &actual,
            &mut mismatches
        ));
        assert!(mismatches.is_empty());
    }

    #[test]
    fn layout_violation_details_are_bounded() {
        let mut collector = ViolationCollector::new(1);
        for page in 1..=2 {
            collector.push(LayoutViolation {
                page,
                kind: LayoutViolationKind::BodyFrame,
                bbox: crate::layout::Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0,
                },
                text: None,
                source: ViolationSource::Text,
            });
        }
        let (items, truncated) = collector.into_parts();
        assert_eq!(items.len(), 1);
        assert!(truncated);
    }

    #[test]
    fn detects_only_a_real_stranded_h1_anchor() {
        let page = |page: usize, heading_top: f64, body_below: bool, visual: bool| PageEvidence {
            heading_lines: if heading_top > 0.0 {
                vec![text_line(heading_top, 20.0, "Bölüm 1")]
            } else {
                Vec::new()
            },
            body_line_ys: if body_below {
                vec![heading_top + 40.0]
            } else {
                Vec::new()
            },
            body_images: if visual {
                vec![AuditImage {
                    bbox: AuditRect {
                        left: 60.0,
                        top: heading_top + 30.0,
                        right: 500.0,
                        bottom: heading_top + 100.0,
                    },
                    artifact: false,
                }]
            } else {
                Vec::new()
            },
            tables: Vec::new(),
            height: 842.0,
            report: PageAudit {
                page,
                chars: 500,
                empty: false,
                overflow: false,
                visual,
                role: PageRole::ChapterOpener,
                first_heading_fraction: 0.1,
                last_heading_fraction: heading_top / 842.0,
                title_heading_fraction: heading_top / 842.0,
                text_left: 0.0,
                text_top: 0.0,
                text_right: 0.0,
                text_bottom: 0.0,
            },
        };
        let anchor = |y: Option<f64>| OutlineAnchor {
            level: 1,
            title: "Bölüm 1".to_string(),
            page: 1,
            y,
        };
        assert_eq!(
            detect_chapter_splits(&[page(1, 760.0, false, false)], &[anchor(Some(760.0))]),
            vec![1]
        );
        assert!(
            detect_chapter_splits(&[page(1, 400.0, false, false)], &[anchor(Some(400.0))])
                .is_empty()
        );
        assert!(
            detect_chapter_splits(&[page(1, 760.0, true, false)], &[anchor(Some(760.0))])
                .is_empty()
        );
        assert!(
            detect_chapter_splits(&[page(1, 760.0, false, true)], &[anchor(Some(760.0))])
                .is_empty()
        );
        assert!(detect_chapter_splits(&[page(1, 760.0, false, false)], &[anchor(None)]).is_empty());
        assert!(
            detect_chapter_splits(
                &[page(1, 0.0, false, false), page(2, 0.0, false, false)],
                &[]
            )
            .is_empty()
        );
    }

    #[test]
    fn detects_underfilled_body_pages_but_not_front_matter() {
        let page = |page: usize, chars: usize| PageAudit {
            page,
            chars,
            empty: chars < 5,
            overflow: false,
            visual: false,
            role: if page == 1 {
                PageRole::FrontMatter
            } else if page == 3 {
                PageRole::Toc
            } else {
                PageRole::Body
            },
            first_heading_fraction: 0.0,
            last_heading_fraction: 0.0,
            title_heading_fraction: 0.0,
            text_left: 0.0,
            text_top: 0.0,
            text_right: 0.0,
            text_bottom: 0.0,
        };
        let pages = vec![
            page(1, 300),
            page(2, 1800),
            page(3, 1000),
            page(4, 3000),
            page(5, 2900),
            page(6, 300),
            page(7, 2800),
        ];
        let underfilled = detect_underfilled(&pages);
        assert_eq!(underfilled.len(), 1, "{underfilled:?}");
        assert_eq!(underfilled[0].page, 6);
        assert!(underfilled[0].ratio < 0.35);
    }

    #[test]
    fn intentional_pages_are_exempt_from_underfilled() {
        let page = |page: usize, chars: usize, role: PageRole| PageAudit {
            page,
            chars,
            empty: false,
            overflow: false,
            visual: false,
            role,
            first_heading_fraction: 0.0,
            last_heading_fraction: 0.0,
            title_heading_fraction: 0.0,
            text_left: 0.0,
            text_top: 0.0,
            text_right: 0.0,
            text_bottom: 0.0,
        };
        let pages = vec![
            page(1, 1800, PageRole::Body),
            page(2, 1800, PageRole::Body),
            page(3, 120, PageRole::IntentionalBlank),
        ];
        assert!(detect_underfilled(&pages).is_empty());
    }

    #[test]
    fn explains_tiny_font_buckets() {
        let mut counts = BTreeMap::new();
        counts.insert(10, 5000);
        counts.insert(35, 4);
        counts.insert(10, 10);
        let notes = font_size_notes(&counts, 10.0);
        assert!(
            notes.iter().any(|note| note.contains("3.5 pt")),
            "{notes:?}"
        );
        assert!(
            notes.iter().any(|note| note.contains("1.0 pt")),
            "{notes:?}"
        );
    }

    #[test]
    fn page_roles_explain_toc_and_figure_pages() {
        assert_eq!(
            classify_page(1, 300, false, "Kapak", 0.0, 9.5),
            PageRole::FrontMatter
        );
        assert_eq!(
            classify_page(2, 900, false, "İÇİNDEKİLER 1 .... 2 .... 3 ....", 0.0, 9.5),
            PageRole::Toc
        );
        assert_eq!(
            classify_page(3, 200, true, "Şekil 1", 0.0, 9.5),
            PageRole::FigurePage
        );
        assert_eq!(
            classify_page(4, 500, false, "BÖLÜM 1 Giriş", 24.0, 10.0),
            PageRole::ChapterOpener
        );
        assert_eq!(
            classify_page(5, 3000, false, "gövde", 10.0, 10.0),
            PageRole::Body
        );
    }

    #[test]
    fn visual_pages_are_not_underfilled() {
        let page = |page: usize, chars: usize, visual: bool| PageAudit {
            page,
            chars,
            empty: chars < 5,
            overflow: false,
            visual,
            role: if visual {
                PageRole::FigurePage
            } else if page == 1 {
                PageRole::FrontMatter
            } else if page == 3 {
                PageRole::Toc
            } else {
                PageRole::Body
            },
            first_heading_fraction: 0.0,
            last_heading_fraction: 0.0,
            title_heading_fraction: 0.0,
            text_left: 0.0,
            text_top: 0.0,
            text_right: 0.0,
            text_bottom: 0.0,
        };
        let pages = vec![
            page(1, 300, false),
            page(2, 1800, false),
            page(3, 1000, false),
            page(4, 3000, false),
            page(5, 2900, false),
            page(6, 200, true),
            page(7, 2800, false),
        ];
        assert!(detect_underfilled(&pages).is_empty());
    }

    #[test]
    fn visual_body_pages_are_excluded_independently_of_role() {
        let page = |page: usize, chars: usize, visual: bool| PageAudit {
            page,
            chars,
            empty: false,
            overflow: false,
            visual,
            role: PageRole::Body,
            first_heading_fraction: 0.0,
            last_heading_fraction: 0.0,
            title_heading_fraction: 0.0,
            text_left: 0.0,
            text_top: 0.0,
            text_right: 0.0,
            text_bottom: 0.0,
        };
        let pages = vec![
            page(1, 1800, false),
            page(2, 1800, false),
            page(3, 300, true),
            page(4, 1800, false),
        ];
        assert!(detect_underfilled(&pages).is_empty());
    }
}
