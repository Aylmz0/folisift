//! Embedded font-program identity and PDFium/source-glyph correlation.
//!
//! LiteParse exposes raw character codes but not the PDF font resource or the
//! original embedded font stream. This module builds that missing correlation:
//! lopdf reads the page/form content and embedded program bytes, while PDFium
//! supplies glyph order, Unicode evidence and viewport geometry. Program hashes
//! are SHA-256 over the decoded embedded bytes, matching the reviewed corpus.
//! A base font name is never used as an identity fallback.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use liteparse::stages;
use liteparse::{LiteParse, ParseResult};
use liteparse_pdfium::{Font, Library};
use lopdf::content::Content;
use lopdf::{Dictionary, Document as PdfDocument, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::text_normalize::{
    FONT_MAPPING_CORPUS_VERSION, FontCodeResolution, GlyphIdentity, TEXT_NORMALIZATION_VERSION,
    is_pua, is_unwanted_control, mapping_for, normalize_text_with,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawPageText {
    pub page: usize,
    /// Raw LiteParse text-item text before normalization and projection.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontProgramRecord {
    pub page: usize,
    pub font_resource: String,
    pub font_program_hash: Option<String>,
    pub base_name: Option<String>,
    pub font_file_object: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FontCodeEvidence {
    pub page: usize,
    pub font_resource: Option<String>,
    pub char_code: u32,
    pub unicode: u32,
    pub font_program_hash: Option<String>,
    pub has_to_unicode: bool,
    pub glyph_name: Option<String>,
    pub resolution: FontCodeResolution,
    pub bbox: Option<liteparse::types::Rect>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NormalizationReport {
    pub text_normalization_version: u32,
    pub font_mapping_version: u32,
    pub raw_pages: Vec<RawPageText>,
    pub font_programs: Vec<FontProgramRecord>,
    pub font_code_evidence: Vec<FontCodeEvidence>,
    pub warnings: Vec<String>,
}

impl NormalizationReport {
    fn new() -> Self {
        Self {
            text_normalization_version: TEXT_NORMALIZATION_VERSION,
            font_mapping_version: FONT_MAPPING_CORPUS_VERSION,
            ..Self::default()
        }
    }
}

pub struct NormalizedParse {
    pub result: ParseResult,
    pub report: NormalizationReport,
}

#[derive(Debug, Clone)]
struct RawFontResource {
    base_name: Option<String>,
    program_hash: Option<String>,
    font_file_object: Option<String>,
    has_to_unicode: bool,
    code_width: usize,
}

#[derive(Debug, Clone)]
struct RawGlyphUse {
    char_code: u32,
    font_resource: Option<String>,
    program_hash: Option<String>,
    has_to_unicode: bool,
}

#[derive(Debug, Clone)]
struct PdfGlyph {
    char_code: u32,
    unicode: u32,
    generated: bool,
    bbox: Option<liteparse_pdfium::RectF>,
    glyph_name: Option<String>,
    identity: Option<GlyphIdentity>,
}

#[derive(Debug, Clone, Default)]
struct RawResources {
    fonts: BTreeMap<String, RawFontResource>,
    xobjects: BTreeMap<String, ObjectId>,
}

#[derive(Debug, Default)]
struct RawPageMap {
    glyphs: Vec<RawGlyphUse>,
    fonts: BTreeMap<String, RawFontResource>,
}

/// Parse through LiteParse's extraction stage, correlate suspicious glyphs,
/// normalize them, and only then run projection/block classification.
pub fn parse_with_font_programs(
    parser: &LiteParse,
    path: &std::path::Path,
) -> Result<NormalizedParse> {
    if !parser.config().extract_text_metadata {
        return Err(Error::Parse {
            path: path.to_path_buf(),
            message: "font-program normalization requires extract_text_metadata:true".to_string(),
        });
    }
    crate::pdfium::init(None)?;
    let path_text = path.to_str().ok_or_else(|| Error::Parse {
        path: path.to_path_buf(),
        message: "source path is not valid UTF-8".to_string(),
    })?;
    let library = Library::try_init().map_err(|error| Error::Pdfium {
        message: error.to_string(),
    })?;
    let input = liteparse::types::PdfInput::Path(path_text.to_string());
    let document = stages::open(
        &library,
        &input,
        parser.config().password.as_deref(),
        &parser.config().page_orientation_corrections,
    )
    .map_err(|error| Error::Parse {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;
    let outline = stages::outline(&document);
    let extracted = stages::extract(
        &document,
        &parser.extract_request(None, parser.config().max_pages),
    )
    .map_err(|error| Error::Parse {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;
    if let Some(error) = extracted.page_errors.first() {
        return Err(Error::Parse {
            path: path.to_path_buf(),
            message: error.message.clone(),
        });
    }

    let mut report = NormalizationReport::new();
    let raw_document = match PdfDocument::load(path) {
        Ok(document) => Some(document),
        Err(error) => {
            report
                .warnings
                .push(format!("embedded font resources unavailable: {error}"));
            None
        }
    };

    let mut pages = extracted.pages;
    for page in &mut pages {
        report.raw_pages.push(RawPageText {
            page: page.page_number,
            text: page
                .text_items
                .iter()
                .map(|item| item.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        });
        if !page_has_suspicious_text(page) {
            continue;
        }
        normalize_page(page, &document, raw_document.as_ref(), &mut report);
    }
    drop(document);
    let result = parser.parse_from_pages(pages, outline);
    Ok(NormalizedParse { result, report })
}

fn page_has_suspicious_text(page: &liteparse::types::Page) -> bool {
    page.text_items.iter().any(|item| {
        item.text
            .chars()
            .any(|character| is_pua(character) || is_unwanted_control(character))
            || item.words.iter().any(|word| {
                word.text
                    .chars()
                    .any(|character| is_pua(character) || is_unwanted_control(character))
            })
    })
}

fn normalize_page(
    page: &mut liteparse::types::Page,
    document: &liteparse_pdfium::Document<'_>,
    raw_document: Option<&PdfDocument>,
    report: &mut NormalizationReport,
) {
    let page_number = page.page_number;
    let raw_map = raw_document
        .and_then(|document| raw_page_map(document, page_number))
        .unwrap_or_default();
    let mut glyphs = match document.page(page_number.saturating_sub(1) as i32) {
        Ok(pdfium_page) => match pdfium_page.text() {
            Ok(text_page) => pdf_glyphs(&pdfium_page, &text_page),
            Err(error) => {
                report.warnings.push(format!(
                    "PDFium text correlation unavailable for page {page_number}: {error}"
                ));
                Vec::new()
            }
        },
        Err(error) => {
            report.warnings.push(format!(
                "PDFium page correlation unavailable for page {page_number}: {error}"
            ));
            Vec::new()
        }
    };
    if let Some(warning) = correlate_glyphs(&raw_map.glyphs, &mut glyphs) {
        report
            .warnings
            .push(format!("page {page_number}: {warning}"));
    }

    let mut records = BTreeSet::new();
    for glyph in &glyphs {
        if !is_pua_unicode(glyph.unicode) && !is_unwanted_control_unicode(glyph.unicode) {
            continue;
        }
        let (resolution, _) = code_resolution(glyph.identity.as_ref());
        if let Some(identity) = &glyph.identity
            && let Some(resource) = &identity.font_resource
            && let Some(font) = raw_map.fonts.get(resource)
        {
            records.insert((
                resource.clone(),
                font.program_hash.clone(),
                font.base_name.clone(),
                font.font_file_object.clone(),
            ));
        }
        report.font_code_evidence.push(FontCodeEvidence {
            page: page_number,
            font_resource: glyph
                .identity
                .as_ref()
                .and_then(|identity| identity.font_resource.clone()),
            char_code: glyph.char_code,
            unicode: glyph.unicode,
            font_program_hash: glyph
                .identity
                .as_ref()
                .and_then(|identity| identity.font_program_hash.clone()),
            has_to_unicode: glyph
                .identity
                .as_ref()
                .is_some_and(|identity| identity.has_to_unicode),
            glyph_name: glyph.glyph_name.clone(),
            resolution,
            bbox: glyph.bbox.map(rect_to_liteparse),
        });
    }
    for (resource, hash, base_name, font_file_object) in records {
        report.font_programs.push(FontProgramRecord {
            page: page_number,
            font_resource: resource,
            font_program_hash: hash,
            base_name,
            font_file_object,
        });
    }

    normalize_text_items(page, &glyphs);
}

fn code_resolution(identity: Option<&GlyphIdentity>) -> (FontCodeResolution, Option<&'static str>) {
    let Some(identity) = identity else {
        return (FontCodeResolution::Uncorrelated, None);
    };
    if !identity.code_verified {
        return (FontCodeResolution::Unknown, None);
    }
    mapping_for(
        identity.font_program_hash.as_deref(),
        identity.char_code,
        identity.unicode,
    )
}

fn normalize_text_items(page: &mut liteparse::types::Page, glyphs: &[PdfGlyph]) {
    for item in &mut page.text_items {
        let codes = item.char_codes.clone();
        let item_box = item_rect(item);
        let text = normalize_text_with(&item.text, Some(&codes), |_, code, unicode| {
            resolve_identity(glyphs, item_box.clone(), code, unicode)
        });
        let words = item
            .words
            .iter()
            .map(|word| {
                let box_rect = liteparse::types::Rect {
                    x: word.x,
                    y: word.y,
                    width: word.width,
                    height: word.height,
                };
                normalize_text_with(&word.text, None, |_, code, unicode| {
                    resolve_identity(glyphs, Some(box_rect.clone()), code, unicode)
                })
            })
            .collect::<Vec<_>>();
        item.text = text;
        for (word, text) in item.words.iter_mut().zip(words) {
            word.text = text;
        }
    }
}

fn resolve_identity(
    glyphs: &[PdfGlyph],
    item_box: Option<liteparse::types::Rect>,
    code_hint: Option<u32>,
    unicode: u32,
) -> Option<GlyphIdentity> {
    let item_box = item_box?;
    let mut candidates = glyphs
        .iter()
        .filter(|glyph| {
            !glyph.generated
                && glyph.identity.is_some()
                && code_hint.is_none_or(|code| glyph.char_code == code)
                && (code_hint.is_some() || glyph.unicode == unicode)
                && glyph.bbox.is_some_and(|bbox| {
                    rects_overlap(rect_to_liteparse(bbox), item_box.clone(), 2.0)
                })
        })
        .filter_map(|glyph| glyph.identity.clone())
        .collect::<Vec<_>>();
    candidates.sort_by(|left, right| {
        (&left.font_program_hash, left.char_code).cmp(&(&right.font_program_hash, right.char_code))
    });
    candidates.dedup_by(|left, right| {
        left.font_program_hash == right.font_program_hash && left.char_code == right.char_code
    });
    if candidates.len() == 1 {
        candidates.pop()
    } else {
        None
    }
}

fn item_rect(item: &liteparse::TextItem) -> Option<liteparse::types::Rect> {
    Some(liteparse::types::Rect {
        x: item.x,
        y: item.y,
        width: item.width,
        height: item.height,
    })
}

fn rect_to_liteparse(rect: liteparse_pdfium::RectF) -> liteparse::types::Rect {
    liteparse::types::Rect {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    }
}

fn rects_overlap(
    left: liteparse::types::Rect,
    right: liteparse::types::Rect,
    tolerance: f32,
) -> bool {
    left.x < right.x + right.width + tolerance
        && left.x + left.width + tolerance > right.x
        && left.y < right.y + right.height + tolerance
        && left.y + left.height + tolerance > right.y
}

fn pdf_glyphs(
    page: &liteparse_pdfium::Page<'_, '_>,
    text_page: &liteparse_pdfium::TextPage<'_, '_>,
) -> Vec<PdfGlyph> {
    let view_box = page.view_box();
    text_page
        .chars()
        .map(|character| {
            let bbox = character.loose_char_box().and_then(|rect| {
                view_box
                    .as_ref()
                    .map(|view| page.bounds_to_viewport(view, &rect))
            });
            let glyph_name = character
                .text_object()
                .and_then(|object| unsafe { Font::from_text_object(object) })
                .and_then(|font| font.char_glyph_name(character.char_code()));
            PdfGlyph {
                char_code: character.char_code(),
                unicode: character.unicode(),
                generated: character.is_generated(),
                bbox,
                glyph_name,
                identity: None,
            }
        })
        .collect()
}

fn correlate_glyphs(raw: &[RawGlyphUse], glyphs: &mut [PdfGlyph]) -> Option<String> {
    let source_indices = glyphs
        .iter()
        .enumerate()
        .filter_map(|(index, glyph)| (!glyph.generated).then_some(index))
        .collect::<Vec<_>>();
    let pdf_codes = source_indices
        .iter()
        .map(|index| glyphs[*index].char_code)
        .collect::<Vec<_>>();
    let raw_codes = raw.iter().map(|glyph| glyph.char_code).collect::<Vec<_>>();
    let forward = edit_distance(&raw_codes, &pdf_codes);
    let mut reversed_raw = raw_codes.clone();
    reversed_raw.reverse();
    let mut reversed_pdf = pdf_codes.clone();
    reversed_pdf.reverse();
    let reversed_backward = edit_distance(&reversed_raw, &reversed_pdf);
    let raw_len = raw_codes.len();
    let pdf_len = pdf_codes.len();
    let optimal = forward[raw_len][pdf_len];
    let mut backward = vec![vec![0u32; pdf_len + 1]; raw_len + 1];
    for raw_index in 0..=raw_len {
        for pdf_index in 0..=pdf_len {
            backward[raw_index][pdf_index] =
                reversed_backward[raw_len - raw_index][pdf_len - pdf_index];
        }
    }

    let mut raw_index = raw_len;
    let mut pdf_index = pdf_len;
    let mut matched = 0usize;
    let mut ambiguous = 0usize;
    let mut mandatory = Vec::new();
    while raw_index > 0 && pdf_index > 0 {
        let diagonal = forward[raw_index - 1][pdf_index - 1]
            + u32::from(raw_codes[raw_index - 1] != pdf_codes[pdf_index - 1]);
        if raw_codes[raw_index - 1] == pdf_codes[pdf_index - 1]
            && forward[raw_index][pdf_index] == diagonal
        {
            // A match that can be bypassed by an equally cheap skip is not
            // unique evidence. Leave it uncorrelated instead of guessing.
            let avoidable = forward[raw_index - 1][pdf_index - 1]
                + 1
                + backward[raw_index][pdf_index - 1]
                == optimal
                || forward[raw_index - 1][pdf_index - 1] + 1 + backward[raw_index - 1][pdf_index]
                    == optimal;
            let glyph_index = source_indices[pdf_index - 1];
            if avoidable {
                ambiguous += 1;
            } else {
                mandatory.push((raw_index - 1, glyph_index));
                matched += 1;
            }
            raw_index -= 1;
            pdf_index -= 1;
        } else if forward[raw_index][pdf_index] == forward[raw_index - 1][pdf_index] + 1 {
            raw_index -= 1;
        } else {
            pdf_index -= 1;
        }
    }
    mandatory.sort_unstable();
    for &(raw_index, glyph_index) in &mandatory {
        let source = &raw[raw_index];
        glyphs[glyph_index].identity = Some(GlyphIdentity {
            char_code: source.char_code,
            unicode: glyphs[glyph_index].unicode,
            font_program_hash: source.program_hash.clone(),
            font_resource: source.font_resource.clone(),
            has_to_unicode: source.has_to_unicode,
            code_verified: true,
        });
    }

    // PDFium omits some source glyphs (clipped/zero-height/decorative runs)
    // and may report a different character code for a glyph than the content
    // stream used. Inside a gap bounded by mandatory matches, a single
    // embedded font program is sufficient evidence to attribute the program
    // itself; the code is kept from PDFium and no Unicode replacement is
    // claimed unless the reviewed corpus knows it. Different programs in the
    // same gap remain unresolved.
    let mut next_anchor = 0usize;
    for &glyph_index in source_indices.iter() {
        while next_anchor < mandatory.len() && mandatory[next_anchor].1 < glyph_index {
            next_anchor += 1;
        }
        if glyphs[glyph_index].identity.is_some() {
            continue;
        }
        let raw_start = next_anchor
            .checked_sub(1)
            .and_then(|index| mandatory.get(index))
            .map_or(0, |(raw_index, _)| raw_index + 1);
        let raw_end = mandatory
            .get(next_anchor)
            .map_or(raw_len, |(raw_index, _)| *raw_index);
        let Some(gap) = raw.get(raw_start..raw_end).filter(|gap| !gap.is_empty()) else {
            continue;
        };
        let first = &gap[0];
        let same_resource = gap.iter().all(|source| {
            source.program_hash == first.program_hash && source.font_resource == first.font_resource
        });
        if same_resource {
            let code_verified = gap
                .iter()
                .any(|source| source.char_code == glyphs[glyph_index].char_code);
            glyphs[glyph_index].identity = Some(GlyphIdentity {
                char_code: glyphs[glyph_index].char_code,
                unicode: glyphs[glyph_index].unicode,
                font_program_hash: first.program_hash.clone(),
                font_resource: first.font_resource.clone(),
                has_to_unicode: first.has_to_unicode,
                code_verified,
            });
        }
    }

    (matched == 0).then(|| {
        format!(
            "font correlation unresolved: {raw_len} source glyphs, {pdf_len} PDFium glyphs, {ambiguous} ambiguous matches"
        )
    })
}

fn edit_distance(left: &[u32], right: &[u32]) -> Vec<Vec<u32>> {
    let mut distance = vec![vec![0u32; right.len() + 1]; left.len() + 1];
    for (index, row) in distance.iter_mut().enumerate() {
        row[0] = index as u32;
    }
    for (index, value) in distance[0].iter_mut().enumerate() {
        *value = index as u32;
    }
    for left_index in 1..=left.len() {
        for right_index in 1..=right.len() {
            let substitution = distance[left_index - 1][right_index - 1]
                + u32::from(left[left_index - 1] != right[right_index - 1]);
            let deletion = distance[left_index - 1][right_index] + 1;
            let insertion = distance[left_index][right_index - 1] + 1;
            distance[left_index][right_index] = substitution.min(deletion).min(insertion);
        }
    }
    distance
}

fn raw_page_map(document: &PdfDocument, page_number: usize) -> Option<RawPageMap> {
    let pages = document.get_pages();
    let page_id = *pages.get(&(page_number as u32))?;
    let (direct_resources, inherited_resources) = document.get_page_resources(page_id).ok()?;
    let mut resources = RawResources::default();
    for resource_id in inherited_resources {
        if let Ok(dictionary) = document.get_dictionary(resource_id) {
            collect_resources(document, Some(dictionary), &mut resources);
        }
    }
    collect_resources(document, direct_resources, &mut resources);
    let content = document.get_and_decode_page_content(page_id).ok()?;
    let mut glyphs = Vec::new();
    walk_content(
        document,
        &content,
        &resources,
        None,
        0,
        &mut HashSet::new(),
        &mut glyphs,
    );
    Some(RawPageMap {
        glyphs,
        fonts: resources.fonts,
    })
}

fn raw_font_resource(document: &PdfDocument, font: &Dictionary) -> RawFontResource {
    let code_width = if font
        .get(b"Subtype")
        .and_then(Object::as_name)
        .is_ok_and(|subtype| subtype == b"Type0")
    {
        2
    } else {
        1
    };
    let program_font = descendant_font(document, font).unwrap_or(font);
    let base_name = program_font
        .get(b"BaseFont")
        .ok()
        .and_then(|object| object.as_name().ok())
        .map(|name| String::from_utf8_lossy(name).to_string());
    let (program_hash, font_file_object) = embedded_program(document, font);
    RawFontResource {
        base_name,
        program_hash,
        font_file_object,
        has_to_unicode: font
            .get_deref(b"ToUnicode", document)
            .is_ok_and(|object| object.as_stream().is_ok()),
        code_width,
    }
}

fn descendant_font<'a>(document: &'a PdfDocument, font: &'a Dictionary) -> Option<&'a Dictionary> {
    let descendants = document
        .dereference(font.get(b"DescendantFonts").ok()?)
        .ok()?
        .1
        .as_array()
        .ok()?;
    let first = descendants.first()?;
    document.dereference(first).ok()?.1.as_dict().ok()
}

fn embedded_program(document: &PdfDocument, font: &Dictionary) -> (Option<String>, Option<String>) {
    if font
        .get(b"Subtype")
        .and_then(Object::as_name)
        .is_ok_and(|subtype| subtype == b"Type3")
    {
        return type3_program(document, font);
    }
    let descriptor_font = descendant_font(document, font).unwrap_or(font);
    let Ok(descriptor_object) = descriptor_font.get(b"FontDescriptor") else {
        return (None, None);
    };
    let Ok((_, descriptor_object)) = document.dereference(descriptor_object) else {
        return (None, None);
    };
    let Ok(descriptor) = descriptor_object.as_dict() else {
        return (None, None);
    };
    for key in [b"FontFile".as_slice(), b"FontFile2", b"FontFile3"] {
        let Ok(file_object) = descriptor.get(key) else {
            continue;
        };
        let Ok((id, object)) = document.dereference(file_object) else {
            continue;
        };
        let Ok(stream) = object.as_stream() else {
            continue;
        };
        if let Ok(bytes) = stream.decompressed_content() {
            return (
                Some(format!("{:x}", Sha256::digest(&bytes))),
                id.map(format_object_id),
            );
        }
    }
    (None, None)
}

fn type3_program(document: &PdfDocument, font: &Dictionary) -> (Option<String>, Option<String>) {
    let Ok(char_procs_object) = font.get(b"CharProcs") else {
        return (None, None);
    };
    let Ok((_, char_procs_object)) = document.dereference(char_procs_object) else {
        return (None, None);
    };
    let Ok(char_procs) = char_procs_object.as_dict() else {
        return (None, None);
    };
    let mut programs = char_procs
        .iter()
        .filter_map(|(name, object)| {
            let (_, object) = document.dereference(object).ok()?;
            let stream = object.as_stream().ok()?;
            let bytes = stream.decompressed_content().ok()?;
            Some((name.clone(), bytes))
        })
        .collect::<Vec<_>>();
    programs.sort_by(|left, right| left.0.cmp(&right.0));
    if programs.is_empty() {
        return (None, None);
    }
    let mut hasher = Sha256::new();
    hasher.update(b"folisift-type3-program-v1\0");
    for (name, bytes) in programs {
        hasher.update((name.len() as u64).to_le_bytes());
        hasher.update(&name);
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    (Some(format!("{:x}", hasher.finalize())), None)
}

fn format_object_id(id: ObjectId) -> String {
    format!("{} {} R", id.0, id.1)
}

#[allow(clippy::too_many_arguments)]
fn walk_content(
    document: &PdfDocument,
    content: &Content,
    resources: &RawResources,
    inherited_font: Option<&str>,
    depth: usize,
    visiting: &mut HashSet<ObjectId>,
    glyphs: &mut Vec<RawGlyphUse>,
) {
    if depth > 16 {
        return;
    }
    let mut current_font = inherited_font.map(str::to_string);
    let mut graphics_state = Vec::new();
    let mut in_text = false;
    for operation in &content.operations {
        match operation.operator.as_str() {
            "q" => graphics_state.push(current_font.clone()),
            "Q" => current_font = graphics_state.pop().flatten(),
            "BT" => in_text = true,
            "ET" => in_text = false,
            "Tf" if in_text => {
                current_font = operation
                    .operands
                    .first()
                    .and_then(|object| object.as_name().ok())
                    .map(|name| String::from_utf8_lossy(name).to_string());
            }
            "Tj" if in_text => {
                if let Some(bytes) = operation
                    .operands
                    .first()
                    .and_then(|object| object.as_str().ok())
                {
                    push_string_glyphs(bytes, current_font.as_deref(), &resources.fonts, glyphs);
                }
            }
            "TJ" if in_text => {
                if let Some(array) = operation
                    .operands
                    .first()
                    .and_then(|object| object.as_array().ok())
                {
                    for object in array {
                        if let Ok(bytes) = object.as_str() {
                            push_string_glyphs(
                                bytes,
                                current_font.as_deref(),
                                &resources.fonts,
                                glyphs,
                            );
                        }
                    }
                }
            }
            "'" if in_text => {
                if let Some(bytes) = operation
                    .operands
                    .last()
                    .and_then(|object| object.as_str().ok())
                {
                    push_string_glyphs(bytes, current_font.as_deref(), &resources.fonts, glyphs);
                }
            }
            "\"" if in_text => {
                if let Some(bytes) = operation
                    .operands
                    .last()
                    .and_then(|object| object.as_str().ok())
                {
                    push_string_glyphs(bytes, current_font.as_deref(), &resources.fonts, glyphs);
                }
            }
            "Do" => {
                let Some(name) = operation
                    .operands
                    .first()
                    .and_then(|object| object.as_name().ok())
                else {
                    continue;
                };
                let Some((id, stream)) = xobject(document, resources, name) else {
                    continue;
                };
                if !visiting.insert(id) {
                    continue;
                }
                let mut form_resources = resources.clone();
                if let Ok(form_resource_object) = stream.dict.get(b"Resources")
                    && let Ok((_, object)) = document.dereference(form_resource_object)
                    && let Ok(dictionary) = object.as_dict()
                {
                    collect_resources(document, Some(dictionary), &mut form_resources);
                }
                if let Ok(bytes) = stream.decompressed_content()
                    && let Ok(form_content) = Content::decode(&bytes)
                {
                    walk_content(
                        document,
                        &form_content,
                        &form_resources,
                        current_font.as_deref(),
                        depth + 1,
                        visiting,
                        glyphs,
                    );
                }
                visiting.remove(&id);
            }
            _ => {}
        }
    }
}

fn xobject<'a>(
    document: &'a PdfDocument,
    resources: &RawResources,
    name: &[u8],
) -> Option<(ObjectId, &'a Stream)> {
    let name = String::from_utf8_lossy(name).to_string();
    let id = *resources.xobjects.get(&name)?;
    let stream = document.get_object(id).ok()?.as_stream().ok()?;
    Some((id, stream))
}

fn collect_resources(
    document: &PdfDocument,
    resources: Option<&Dictionary>,
    out: &mut RawResources,
) {
    let Some(resources) = resources else {
        return;
    };
    if let Ok(font_object) = resources.get(b"Font")
        && let Ok((_, object)) = document.dereference(font_object)
        && let Ok(font_dict) = object.as_dict()
    {
        for (name, object) in font_dict.iter() {
            let Some(font) = document
                .dereference(object)
                .ok()
                .and_then(|(_, object)| object.as_dict().ok())
            else {
                continue;
            };
            let name = String::from_utf8_lossy(name).to_string();
            out.fonts.insert(name, raw_font_resource(document, font));
        }
    }
    if let Ok(xobject_object) = resources.get(b"XObject")
        && let Ok((_, object)) = document.dereference(xobject_object)
        && let Ok(xobject_dict) = object.as_dict()
    {
        for (name, object) in xobject_dict.iter() {
            if let Ok(id) = object.as_reference() {
                out.xobjects
                    .insert(String::from_utf8_lossy(name).to_string(), id);
            }
        }
    }
}

fn push_string_glyphs(
    bytes: &[u8],
    current_font: Option<&str>,
    fonts: &BTreeMap<String, RawFontResource>,
    glyphs: &mut Vec<RawGlyphUse>,
) {
    let font = current_font.and_then(|name| fonts.get(name));
    let width = font.map_or(1, |font| font.code_width);
    for chunk in bytes.chunks(width) {
        if chunk.len() != width {
            continue;
        }
        let char_code = chunk.iter().enumerate().fold(0u32, |value, (index, byte)| {
            value | ((*byte as u32) << ((width - index - 1) * 8))
        });
        glyphs.push(RawGlyphUse {
            char_code,
            font_resource: current_font.map(str::to_string),
            program_hash: font.and_then(|font| font.program_hash.clone()),
            has_to_unicode: font.is_some_and(|font| font.has_to_unicode),
        });
    }
}

fn is_pua_unicode(unicode: u32) -> bool {
    char::from_u32(unicode).is_some_and(is_pua)
}

fn is_unwanted_control_unicode(unicode: u32) -> bool {
    char::from_u32(unicode).is_some_and(is_unwanted_control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    fn font_dictionary(document: &mut PdfDocument, program: &[u8]) -> ObjectId {
        let file = document.add_object(Stream::new(dictionary! {}, program.to_vec()));
        let descriptor = document.add_object(dictionary! {
            "Type" => "FontDescriptor",
            "FontName" => "SameBaseName",
            "FontFile2" => file,
        });
        document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "TrueType",
            "BaseFont" => "SameBaseName",
            "FontDescriptor" => descriptor,
            "ToUnicode" => Object::Null,
        })
    }

    #[test]
    fn embedded_bytes_not_base_name_define_program_identity() {
        let mut document = PdfDocument::new();
        let font = font_dictionary(&mut document, b"program-one");
        let second_font = font_dictionary(&mut document, b"program-two");
        let first_dict = document.get_dictionary(font).unwrap();
        let second_dict = document.get_dictionary(second_font).unwrap();
        let first_hash = embedded_program(&document, first_dict).0.unwrap();
        let second_hash = embedded_program(&document, second_dict).0.unwrap();
        assert_ne!(first_hash, second_hash);
        assert_eq!(
            first_dict.get(b"BaseFont").unwrap().as_name().unwrap(),
            b"SameBaseName"
        );
        assert_eq!(
            second_dict.get(b"BaseFont").unwrap().as_name().unwrap(),
            b"SameBaseName"
        );
        assert!(document.has_object(font));
        assert!(document.has_object(second_font));
    }

    #[test]
    fn content_stream_correlates_same_code_to_different_programs() {
        let mut document = PdfDocument::new();
        let first = font_dictionary(&mut document, b"program-one");
        let second = font_dictionary(&mut document, b"program-two");
        let resources = RawResources {
            fonts: BTreeMap::from([
                (
                    "F1".to_string(),
                    raw_font_resource(&document, document.get_dictionary(first).unwrap()),
                ),
                (
                    "F2".to_string(),
                    raw_font_resource(&document, document.get_dictionary(second).unwrap()),
                ),
            ]),
            ..RawResources::default()
        };
        let content = Content::decode(b"BT /F1 12 Tf <01> Tj /F2 12 Tf <01> Tj ET").unwrap();
        let mut glyphs = Vec::new();
        walk_content(
            &document,
            &content,
            &resources,
            None,
            0,
            &mut HashSet::new(),
            &mut glyphs,
        );
        assert_eq!(glyphs.len(), 2);
        assert_eq!(glyphs[0].char_code, 1);
        assert_eq!(glyphs[1].char_code, 1);
        assert_ne!(glyphs[0].program_hash, glyphs[1].program_hash);
        assert_eq!(glyphs[0].font_resource.as_deref(), Some("F1"));
        assert_eq!(glyphs[1].font_resource.as_deref(), Some("F2"));
    }

    #[test]
    fn mismatched_code_attributes_program_but_not_code_mapping() {
        let raw = vec![RawGlyphUse {
            char_code: 2,
            font_resource: Some("F1".to_string()),
            program_hash: Some("hash".to_string()),
            has_to_unicode: true,
        }];
        let mut glyphs = vec![PdfGlyph {
            char_code: 1,
            unicode: 0xF06C,
            generated: false,
            bbox: None,
            glyph_name: None,
            identity: None,
        }];
        assert!(correlate_glyphs(&raw, &mut glyphs).is_some());
        let identity = glyphs[0].identity.clone().expect("program attributed");
        assert_eq!(identity.font_program_hash.as_deref(), Some("hash"));
        assert_eq!(identity.char_code, 1);
        assert!(!identity.code_verified);
    }

    #[test]
    fn uniform_gap_attributes_every_program_glyph() {
        let raw = (5..8)
            .map(|char_code| RawGlyphUse {
                char_code,
                font_resource: Some("F1".to_string()),
                program_hash: Some("hash-a".to_string()),
                has_to_unicode: true,
            })
            .collect::<Vec<_>>();
        let mut glyphs = (9..12)
            .map(|char_code| PdfGlyph {
                char_code,
                unicode: 0xF0AE,
                generated: false,
                bbox: None,
                glyph_name: None,
                identity: None,
            })
            .collect::<Vec<_>>();
        assert!(correlate_glyphs(&raw, &mut glyphs).is_some());
        for glyph in &glyphs {
            let identity = glyph.identity.clone().expect("program attributed");
            assert_eq!(identity.font_program_hash.as_deref(), Some("hash-a"));
            assert_eq!(identity.font_resource.as_deref(), Some("F1"));
            assert!(!identity.code_verified);
        }
    }

    #[test]
    fn mixed_program_gap_stays_unresolved() {
        let raw = vec![
            RawGlyphUse {
                char_code: 2,
                font_resource: Some("F1".to_string()),
                program_hash: Some("hash-a".to_string()),
                has_to_unicode: true,
            },
            RawGlyphUse {
                char_code: 3,
                font_resource: Some("F2".to_string()),
                program_hash: Some("hash-b".to_string()),
                has_to_unicode: true,
            },
        ];
        let mut glyphs = vec![PdfGlyph {
            char_code: 4,
            unicode: 0xF0AE,
            generated: false,
            bbox: None,
            glyph_name: None,
            identity: None,
        }];
        assert!(correlate_glyphs(&raw, &mut glyphs).is_some());
        assert!(glyphs[0].identity.is_none());
    }

    #[test]
    fn literal_and_hex_strings_share_raw_code_correlation() {
        let mut document = PdfDocument::new();
        let font = font_dictionary(&mut document, b"program");
        let resources = RawResources {
            fonts: BTreeMap::from([(
                "F1".to_string(),
                raw_font_resource(&document, document.get_dictionary(font).unwrap()),
            )]),
            ..RawResources::default()
        };
        let content = Content::decode(b"BT /F1 12 Tf (A\\001) Tj [<02> -10 (B)] TJ ET").unwrap();
        let mut glyphs = Vec::new();
        walk_content(
            &document,
            &content,
            &resources,
            None,
            0,
            &mut HashSet::new(),
            &mut glyphs,
        );
        assert_eq!(
            glyphs
                .iter()
                .map(|glyph| glyph.char_code)
                .collect::<Vec<_>>(),
            vec![65, 1, 2, 66]
        );
        assert!(glyphs.iter().all(|glyph| glyph.program_hash.is_some()));
    }

    #[test]
    fn type3_program_hash_is_deterministic() {
        let mut document = PdfDocument::new();
        let charprocs = document.add_object(dictionary! {
            "A" => Stream::new(dictionary! {}, b"path-a".to_vec()),
            "B" => Stream::new(dictionary! {}, b"path-b".to_vec()),
        });
        let font = document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type3",
            "CharProcs" => charprocs,
        });
        let first = type3_program(&document, document.get_dictionary(font).unwrap())
            .0
            .unwrap();
        let second = type3_program(&document, document.get_dictionary(font).unwrap())
            .0
            .unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn unverified_code_is_unknown_not_mapped() {
        let mut identity = GlyphIdentity {
            char_code: 3,
            unicode: 0xF06C,
            font_program_hash: Some(
                "b0df84b60e113778006ff5c5e5f0afee56d8902481019a57bbe5105cdd17bb37".to_string(),
            ),
            font_resource: Some("F5".to_string()),
            has_to_unicode: true,
            code_verified: true,
        };
        assert_eq!(
            code_resolution(Some(&identity)).0,
            FontCodeResolution::Mapped
        );
        identity.code_verified = false;
        assert_eq!(
            code_resolution(Some(&identity)).0,
            FontCodeResolution::Unknown
        );
        assert_eq!(code_resolution(None).0, FontCodeResolution::Uncorrelated);
    }

    #[test]
    fn normalizes_items_and_words_before_projection() {
        let hash = "b0df84b60e113778006ff5c5e5f0afee56d8902481019a57bbe5105cdd17bb37";
        let glyph = PdfGlyph {
            char_code: 3,
            unicode: 0xF06C,
            generated: false,
            bbox: Some(liteparse_pdfium::RectF {
                left: 10.0,
                top: 10.0,
                right: 20.0,
                bottom: 20.0,
            }),
            glyph_name: None,
            identity: Some(GlyphIdentity {
                char_code: 3,
                unicode: 0xF06C,
                font_program_hash: Some(hash.to_string()),
                font_resource: Some("F5".to_string()),
                has_to_unicode: true,
                code_verified: true,
            }),
        };
        let mut item = liteparse::TextItem {
            text: "\u{f06c}".to_string(),
            char_codes: vec![3],
            x: 10.0,
            y: 10.0,
            width: 10.0,
            height: 10.0,
            ..liteparse::TextItem::default()
        };
        item.words = vec![liteparse::WordBox {
            text: "\u{f06c}".to_string(),
            x: 10.0,
            y: 10.0,
            width: 10.0,
            height: 10.0,
            confidence: None,
        }];
        let mut page = liteparse::types::Page {
            page_number: 1,
            page_label: None,
            page_width: 100.0,
            page_height: 100.0,
            content_bounds: None,
            text_items: vec![item],
            graphics: vec![],
            vector_graphics: None,
            struct_nodes: vec![],
            image_refs: vec![],
            annotations: None,
            form_fields: None,
            structure_tree: None,
            ..liteparse::types::Page::default()
        };
        normalize_text_items(&mut page, std::slice::from_ref(&glyph));
        assert_eq!(page.text_items[0].text, "λ");
        assert_eq!(page.text_items[0].words[0].text, "λ");
        let projected = stages::project(vec![page]);
        assert!(projected[0].text.contains('λ'));
        assert!(!projected[0].text.contains('\u{f06c}'));
    }

    #[test]
    fn text_normalization_version_is_exposed_in_report() {
        let report = NormalizationReport::new();
        assert_eq!(
            report.text_normalization_version,
            TEXT_NORMALIZATION_VERSION
        );
        assert_eq!(report.font_mapping_version, FONT_MAPPING_CORPUS_VERSION);
    }
}
