//! Canonical outline and greenfield skeleton.
//!
//! One shared builder owns the heading universe for the inventory, the coverage
//! manifest and the generated Markdown skeleton. The scaffold is deliberately
//! boring: front matter, a table of contents, one chapter per source, one
//! `##`/`###` entry per canonical heading, the structure checklist and the
//! coverage audit. It never emits a `::: front` page, so a generated guide
//! cannot trip the strict audit's consecutive-chapter-opener check.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::heading::{
    clean_heading_title, parse_numbered_heading, recover_inline_headings, scan_table_headings,
    title_like,
};
use crate::inventory::Inventory;
use crate::layout::{LayoutBlockKind, SourceLayout};

/// Where a canonical heading came from. Lower rank wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeadingOrigin {
    /// Explicit `heading` block from the layout classifier.
    Heading,
    /// Numbered heading recovered from paragraph/list text.
    Inline,
    /// Numbered heading at the start of a table cell.
    TableCell,
    /// Fallback inventory heading without layout evidence.
    Layout,
    /// Source topic list / TOC fallback.
    Toc,
}

impl HeadingOrigin {
    fn rank(self) -> u8 {
        match self {
            Self::Heading => 0,
            Self::Inline => 1,
            Self::TableCell => 2,
            Self::Layout => 3,
            Self::Toc => 4,
        }
    }
}

/// One heading in the canonical source outline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonicalHeading {
    pub source: String,
    pub number: String,
    pub title: String,
    /// `"{number} {title}"`, normalized for rendering and coverage keys.
    pub heading: String,
    pub page: usize,
    /// Markdown level: 2 for `##`, 3 for `###`.
    pub level: u8,
    pub origin: HeadingOrigin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
}

/// One source group in the outline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutlineChapter {
    pub source: String,
    pub title: String,
    pub headings: Vec<CanonicalHeading>,
}

/// A deterministic outline over one inventory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outline {
    pub chapters: Vec<OutlineChapter>,
    pub items: Vec<CanonicalHeading>,
}

impl Outline {
    /// Build from an inventory and its stored layouts.
    pub fn build(inventory: &Inventory, layouts: &[SourceLayout]) -> Self {
        let items = canonical_headings(inventory, layouts);
        let chapters = inventory
            .sources
            .iter()
            .map(|source| {
                let id = source.filename.trim_end_matches(".pdf").to_string();
                let headings = items
                    .iter()
                    .filter(|heading| heading.source == id)
                    .cloned()
                    .collect::<Vec<_>>();
                OutlineChapter {
                    source: id,
                    title: sanitize_source_title(source.title_or_filename()),
                    headings,
                }
            })
            .collect();
        Self { chapters, items }
    }
}

/// Build the canonical heading list for every source.
///
/// Evidence rank: explicit heading > inline paragraph > table cell > fallback
/// inventory heading > TOC. One number appears once; lower-rank evidence never
/// overrides higher-rank evidence.
pub fn canonical_headings(
    inventory: &Inventory,
    layouts: &[SourceLayout],
) -> Vec<CanonicalHeading> {
    let mut out = Vec::new();
    for source in &inventory.sources {
        let source_id = source.filename.trim_end_matches(".pdf");
        let layout = layouts.iter().find(|layout| layout.source == source_id);
        let mut rows = BTreeMap::<String, (u8, CanonicalHeading)>::new();

        if let Some(layout) = layout {
            for page in &layout.pages {
                for block in &page.blocks {
                    if block.kind != LayoutBlockKind::Heading {
                        continue;
                    }
                    let Some(parsed) = parse_numbered_heading(block.text_or_empty()) else {
                        continue;
                    };
                    insert_heading(
                        &mut rows,
                        source_id,
                        parsed.number,
                        parsed.title,
                        page.page,
                        HeadingOrigin::Heading,
                        Some(block.id.clone()),
                    );
                }
            }
            for heading in recover_inline_headings(&layout.pages) {
                let Some(parsed) = parse_numbered_heading(&heading.heading) else {
                    continue;
                };
                insert_heading(
                    &mut rows,
                    source_id,
                    parsed.number,
                    parsed.title,
                    heading.page,
                    HeadingOrigin::Inline,
                    heading.block_id,
                );
            }
            for heading in scan_table_headings(&layout.pages) {
                let Some(parsed) = parse_numbered_heading(&heading.heading) else {
                    continue;
                };
                insert_heading(
                    &mut rows,
                    source_id,
                    parsed.number,
                    parsed.title,
                    heading.page,
                    HeadingOrigin::TableCell,
                    heading.block_id,
                );
            }
        }

        // A source with no numbered headings still needs a real outline. Use
        // explicit heading blocks with title-like text, drop chart labels and
        // author/affiliation lines, and keep document order.
        if rows.is_empty()
            && let Some(layout) = layout
        {
            let mut seen = std::collections::BTreeSet::new();
            let mut index = 0usize;
            for page in &layout.pages {
                for block in &page.blocks {
                    if block.kind != LayoutBlockKind::Heading {
                        continue;
                    }
                    let Some(title) = unnumbered_heading_title(block.text_or_empty()) else {
                        continue;
                    };
                    if !seen.insert(title.to_lowercase()) {
                        continue;
                    }
                    let key = format!("~{:04}:{index:04}", page.page);
                    index += 1;
                    rows.insert(
                        key,
                        (
                            HeadingOrigin::Heading.rank(),
                            CanonicalHeading {
                                source: source_id.to_string(),
                                number: String::new(),
                                title: title.clone(),
                                heading: title,
                                page: page.page,
                                level: 2,
                                origin: HeadingOrigin::Heading,
                                block_id: Some(block.id.clone()),
                            },
                        ),
                    );
                }
            }
        }

        // Inventory headings are a fallback for sources without a stored
        // layout, and a safety net for headings the layout scan could not see.
        for heading in &source.headings {
            let Some(parsed) = parse_numbered_heading(&heading.heading) else {
                continue;
            };
            if rows.contains_key(&parsed.number) {
                continue;
            }
            insert_heading(
                &mut rows,
                source_id,
                parsed.number,
                parsed.title,
                heading.page,
                HeadingOrigin::Layout,
                heading.block_id.clone(),
            );
        }

        // TOC rows are a last resort. They never create a heading when the
        // layout already has one for the number.
        for section in &source.sections {
            let candidate = format!("{} {}", section.number, section.title);
            let Some(parsed) = parse_numbered_heading(&candidate) else {
                continue;
            };
            if rows.contains_key(&parsed.number) {
                continue;
            }
            insert_heading(
                &mut rows,
                source_id,
                parsed.number,
                parsed.title,
                section.page,
                HeadingOrigin::Toc,
                None,
            );
        }

        let mut source_rows = rows
            .into_values()
            .map(|(_, heading)| heading)
            .collect::<Vec<_>>();
        source_rows.sort_by(|left, right| {
            left.page
                .cmp(&right.page)
                .then_with(|| compare_numbers(&left.number, &right.number))
        });
        out.extend(source_rows);
    }
    out
}

fn insert_heading(
    rows: &mut BTreeMap<String, (u8, CanonicalHeading)>,
    source: &str,
    number: String,
    title: String,
    page: usize,
    origin: HeadingOrigin,
    block_id: Option<String>,
) {
    let rank = origin.rank();
    let title = clean_heading_title(&title);
    let heading_text = if number.is_empty() {
        title.clone()
    } else {
        format!("{number} {title}")
    };
    let heading = CanonicalHeading {
        source: source.to_string(),
        number: number.clone(),
        title: title.clone(),
        heading: heading_text,
        page,
        level: level_for_number(&number),
        origin,
        block_id,
    };
    match rows.get(&number) {
        Some((existing_rank, _)) if *existing_rank <= rank => {}
        _ => {
            rows.insert(number, (rank, heading));
        }
    }
}

fn unnumbered_heading_title(value: &str) -> Option<String> {
    let title = clean_heading_title(value);
    let words = title.split_whitespace().count();
    let first = title.chars().next()?;
    if !title_like(&title)
        || words < 3
        || first.is_ascii_digit()
        || matches!(
            first,
            '(' | ')' | ']' | '-' | '–' | '—' | '*' | '%' | ',' | '[' | '•'
        )
        || title
            .chars()
            .any(|character| matches!(character, '*' | '@' | '•' | '…'))
        || title.contains("...")
        || title.contains('-')
        || title.contains('–')
        || title.contains('—')
        || title.contains("- ")
        || title.contains(", ")
        || title.ends_with(':')
    {
        return None;
    }
    Some(title)
}

fn level_for_number(number: &str) -> u8 {
    match number.matches('.').count() {
        0 | 1 => 2,
        _ => 3,
    }
}

fn compare_numbers(left: &str, right: &str) -> std::cmp::Ordering {
    let key = |value: &str| {
        value
            .split('.')
            .filter_map(|part| part.parse::<u64>().ok())
            .collect::<Vec<_>>()
    };
    key(left).cmp(&key(right)).then_with(|| left.cmp(right))
}

fn sanitize_source_title(value: &str) -> String {
    value
        .replace('"', "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// One actionable, non-citation TODO marker. `page=0` means the source page is
/// not known yet; it is deliberately not an invented page reference.
fn todo_marker(source: &str, section: &str, page: usize) -> String {
    format!("<!-- TODO: source={source} section={section} page={page} -->\n")
}

fn slug(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Render the greenfield guide skeleton from a built outline.
pub fn skeleton_markdown(
    title: &str,
    language: &str,
    structure: &str,
    inventory: &Inventory,
    outline: &Outline,
) -> String {
    let source_ids = inventory
        .sources
        .iter()
        .map(|source| source.filename.trim_end_matches(".pdf").to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let first_source = inventory
        .sources
        .first()
        .map(|source| source.filename.trim_end_matches(".pdf"))
        .unwrap_or("SOURCE");
    // Selective genres get a draft declaration scope covering the inventory.
    // The host keeps or edits it in frontmatter; it is not citation evidence.
    let scope_ranges = folisift_core::gates::uses_revision_coverage(structure).then(|| {
        inventory
            .sources
            .iter()
            .map(|source| {
                format!(
                    "{}:1-{}",
                    source.filename.trim_end_matches(".pdf"),
                    source.pages.max(1)
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    });
    let scope_frontmatter = scope_ranges
        .as_ref()
        .map(|ranges| format!("source_scope: {ranges:?}\nsource_scope_mode: declaration\n"))
        .unwrap_or_default();
    let mut body = format!(
        "---\ntitle: {title:?}\nrunning: {title:?}\nlanguage: {language:?}\nsources: [{source_ids}]\n{scope_frontmatter}---\n\n"
    );
    if language == "en" {
        body.push_str(
            "::: toc title=\"Guide map\" note=\"Page numbers refer to this PDF.\"\n:::\n\n",
        );
    } else {
        body.push_str(
            "::: toc title=\"Kılavuzun haritası\" note=\"Sayfa numaraları bu PDF’e aittir.\"\n:::\n\n",
        );
    }

    if structure == "irac" {
        let parts: &[(&str, &str)] = if language == "en" {
            &[
                ("Case", "issue"),
                ("Case", "rule"),
                ("Case", "application"),
                ("Case", "conclusion"),
            ]
        } else {
            &[
                ("Dava", "sorun"),
                ("Dava", "kural"),
                ("Dava", "uygulama"),
                ("Dava", "sonuc"),
            ]
        };
        let subtitles: &[&str] = if language == "en" {
            &["Issue", "Rule", "Application", "Conclusion"]
        } else {
            &["Sorun", "Kural", "Uygulama", "Sonuç"]
        };
        for case in 1..=10 {
            body.push_str(&format!("## {} {case}\n\n", parts[0].0));
            for (subtitle, (_, key)) in subtitles.iter().zip(parts) {
                body.push_str(&format!(
                    "### {subtitle}\n\n{}",
                    todo_marker(first_source, &format!("case-{case}-{key}"), 0)
                ));
            }
        }
    } else {
        for (index, chapter) in outline.chapters.iter().enumerate() {
            body.push_str(&format!(
                "::: chapter part=\"{part}\" side=\"{side}: {id}\" kicker=\"{kicker} {number}\" title=\"{name}\" toc=\"{name}\" running=\"{name}\" subs=true\n:::\n\n",
                part = if language == "en" { "B · DETAILED REVIEW" } else { "B · AYRINTILI İNCELEME" },
                side = if language == "en" { "SOURCE" } else { "KAYNAK" },
                kicker = if language == "en" { "CHAPTER" } else { "BÖLÜM" },
                number = index + 1,
                id = chapter.source,
                name = chapter.title,
            ));
            if chapter.headings.is_empty() {
                body.push_str(&format!(
                    "## Giriş\n\n{}",
                    todo_marker(&chapter.source, "giris", 1)
                ));
                continue;
            }
            for heading in &chapter.headings {
                let hashes = "#".repeat(usize::from(heading.level));
                let covers = if heading.number.is_empty() {
                    String::new()
                } else {
                    format!(
                        "<!-- covers: {id}:{number} -->\n",
                        id = chapter.source,
                        number = heading.number
                    )
                };
                let section = if heading.number.is_empty() {
                    slug(&heading.title)
                } else {
                    heading.number.clone()
                };
                let todo = todo_marker(&chapter.source, &section, heading.page);
                body.push_str(&format!(
                    "{covers}{hashes} {heading}\n\n{todo}",
                    heading = heading.heading,
                ));
            }
        }
    }

    let required = folisift_core::structures::scaffold_sections(structure, language);
    if !required.is_empty() && structure != "irac" {
        if language == "en" {
            body.push_str("::: chapter part=\"C · STRUCTURE\" side=\"FRAMEWORK\" kicker=\"C\" title=\"Structure checklist\" toc=\"Structure checklist\" running=\"Structure checklist\" subs=false\n:::\n\n");
        } else {
            body.push_str("::: chapter part=\"C · YAPI\" side=\"ÇERÇEVE\" kicker=\"C\" title=\"Yapı denetim listesi\" toc=\"Yapı denetim listesi\" running=\"Yapı denetim listesi\" subs=false\n:::\n\n");
        }
        for (section, _hint, level) in required {
            body.push_str(&format!(
                "{} {section}\n\n{}",
                "#".repeat(usize::from(level)),
                todo_marker(first_source, &slug(&section), 0)
            ));
        }
    }
    body.push_str("<!-- audit -->\n");
    if language == "en" {
        body.push_str("::: chapter part=\"AUDIT\" side=\"QUALITY\" kicker=\"AUDIT\" title=\"Coverage audit\" toc=\"Coverage audit\" running=\"Coverage audit\" subs=false\n:::\n\n## Coverage\n\n");
    } else {
        body.push_str("::: chapter part=\"DENETİM\" side=\"KALİTE\" kicker=\"DENETİM\" title=\"Kapsam denetimi\" toc=\"Kapsam denetimi\" running=\"Kapsam denetimi\" subs=false\n:::\n\n## Kapsam\n\n");
    }
    if let Some(ranges) = &scope_ranges {
        let sentence = if language == "en" {
            format!(
                "Declared source scope: {ranges}. This declaration is not citation evidence.\n\n"
            )
        } else {
            format!("Beyan edilen kaynak kapsamı: {ranges}. Bu beyan atıf kanıtı değildir.\n\n")
        };
        body.push_str(&sentence);
    }
    body.push_str(&todo_marker(first_source, "audit", 0));
    if !outline.items.is_empty() {
        if language == "en" {
            body.push_str("\n| Source | Section | Page | Status |\n|---|---|---:|---|\n");
        } else {
            body.push_str("\n| Kaynak | Bölüm | Sayfa | Durum |\n|---|---|---:|---|\n");
        }
        for heading in outline.items.iter().take(12) {
            let title = heading.heading.replace('|', "\\|");
            let status = if language == "en" { "open" } else { "açık" };
            body.push_str(&format!(
                "| {} | {} | {} | {} |\n",
                heading.source, title, heading.page, status
            ));
        }
        body.push('\n');
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::{CanonicalSection, Heading, Inventory, SourceInventory, Totals};
    use crate::layout::{LayoutBlock, LayoutBlockKind, PageLayout};

    fn source(headings: Vec<Heading>) -> SourceInventory {
        SourceInventory {
            path: "PD2.pdf".to_string(),
            filename: "PD2.pdf".to_string(),
            title: "PD2".to_string(),
            pages: 1,
            chars: 0,
            words: 0,
            low_text_threshold: 120,
            source_digest: None,
            low_text_pages: Vec::new(),
            headings,
            layout: None,
            sections: Vec::new(),
            page_map: Vec::new(),
        }
    }

    fn inventory(source: SourceInventory) -> Inventory {
        Inventory {
            generated_at: "now".to_string(),
            low_text_threshold: 120,
            sources: vec![source],
            totals: Totals {
                pages: 1,
                words: 0,
                low_text_pages: 0,
            },
        }
    }

    #[test]
    fn top_level_and_nested_numbers_survive() {
        let headings = [
            "1 Giriş",
            "1.1 Alt başlık",
            "1.1.1 Ayrıntı",
            "2 Yöntem",
            "10.2 Sonuç",
        ]
        .into_iter()
        .enumerate()
        .map(|(index, heading)| Heading {
            heading: heading.to_string(),
            page: index + 1,
            level: None,
            block_id: None,
        })
        .collect();
        let inventory = inventory(source(headings));
        let outline = Outline::build(&inventory, &[]);
        assert_eq!(outline.items.len(), 5);
        assert!(outline.items.iter().any(|heading| heading.number == "10.2"));
    }

    #[test]
    fn skeleton_has_no_front_and_one_heading_per_section() {
        let headings = ["1 Giriş", "1.1 Alt başlık", "2 Yöntem"]
            .into_iter()
            .map(|heading| Heading {
                heading: heading.to_string(),
                page: 1,
                level: None,
                block_id: None,
            })
            .collect();
        let inventory = inventory(source(headings));
        let outline = Outline::build(&inventory, &[]);
        let markdown = skeleton_markdown("Test", "tr", "a-g", &inventory, &outline);
        assert!(!markdown.contains("::: front"));
        assert!(markdown.contains("## 1 Giriş"));
        assert!(markdown.contains("## 1.1 Alt başlık"));
        assert!(markdown.contains("## 2 Yöntem"));
        assert!(markdown.contains("<!-- covers: PD2:1.1 -->"));
    }

    #[test]
    fn empty_source_gets_a_chapter_and_intro() {
        let inventory = inventory(source(Vec::new()));
        let outline = Outline::build(&inventory, &[]);
        let markdown = skeleton_markdown("Test", "tr", "a-g", &inventory, &outline);
        assert!(markdown.contains("::: chapter"));
        assert!(markdown.contains("## Giriş"));
    }

    #[test]
    fn unnumbered_slide_headings_become_outline_sections() {
        let block = |id: &str, text: &str| LayoutBlock {
            id: id.to_string(),
            kind: LayoutBlockKind::Heading,
            bbox: None,
            text: Some(text.to_string()),
            level: None,
            bold: false,
            italic: false,
            ordered: None,
            marker: None,
            lines: Vec::new(),
            lang: None,
            header: Vec::new(),
            rows: Vec::new(),
            header_rows: None,
            figure_id: None,
            figure_format: None,
        };
        let layout = SourceLayout::new(
            "PD2",
            1,
            vec![PageLayout {
                page: 1,
                page_label: None,
                width: 100.0,
                height: 100.0,
                content_bounds: None,
                blocks: vec![
                    block("PD2:p1:b0", "Dijital Dönüşüm Tanımı ve Bileşenleri"),
                    block("PD2:p1:b1", "Şahin Tulga"),
                    block("PD2:p1:b2", "40x azaldı* Robot Maliyeti"),
                    block("PD2:p1:b3", "Sanayi Devrimlerine Bir Bakış"),
                ],
            }],
        );
        let inventory = inventory(source(Vec::new()));
        let outline = Outline::build(&inventory, &[layout]);
        assert_eq!(outline.items.len(), 2);
        assert!(
            outline
                .items
                .iter()
                .all(|heading| heading.number.is_empty())
        );
        let markdown = skeleton_markdown("Test", "tr", "a-g", &inventory, &outline);
        assert!(markdown.contains("## Dijital Dönüşüm Tanımı ve Bileşenleri"));
        assert!(markdown.contains("## Sanayi Devrimlerine Bir Bakış"));
        assert!(!markdown.contains("<!-- covers: PD2: -->"));
        assert!(!markdown.contains("Şahin Tulga"));
    }

    #[test]
    fn table_cell_heading_joins_the_outline() {
        let layout = SourceLayout::new(
            "PD2",
            1,
            vec![PageLayout {
                page: 1,
                page_label: None,
                width: 100.0,
                height: 100.0,
                content_bounds: None,
                blocks: vec![LayoutBlock {
                    id: "PD2:p1:b0".to_string(),
                    kind: LayoutBlockKind::Table,
                    bbox: None,
                    text: None,
                    level: None,
                    bold: false,
                    italic: false,
                    ordered: None,
                    marker: None,
                    lines: Vec::new(),
                    lang: None,
                    header: Vec::new(),
                    rows: vec![vec![crate::layout::LayoutCell {
                        text: "10.2. Ulusal Bayram ve Genel Tatiller".to_string(),
                        bbox: None,
                        colspan: None,
                        rowspan: None,
                    }]],
                    header_rows: None,
                    figure_id: None,
                    figure_format: None,
                }],
            }],
        );
        let inventory = inventory(source(Vec::new()));
        let outline = Outline::build(&inventory, &[layout]);
        assert!(outline.items.iter().any(|heading| heading.number == "10.2"));
    }

    #[test]
    fn skeleton_uses_actionable_todos_without_invented_citations() {
        let headings = vec![Heading {
            heading: "2.18 Kapsam konusu".to_string(),
            page: 26,
            level: None,
            block_id: None,
        }];
        let inventory = inventory(source(headings));
        let outline = Outline::build(&inventory, &[]);
        let markdown = skeleton_markdown("Test", "tr", "a-g", &inventory, &outline);
        assert!(markdown.contains("<!-- TODO: source=PD2 section=2.18 page=26 -->"));
        assert!(!markdown.contains("[PD0, s. 1]"));
        assert!(!markdown.contains("[PD2, s. 1]"));
        assert!(!markdown.contains("Bu bölüm kaynaktan yazılacaktır"));
    }

    #[test]
    fn irac_placeholders_carry_no_invented_page_citations() {
        let markdown = skeleton_markdown(
            "Test",
            "tr",
            "irac",
            &inventory(source(Vec::new())),
            &Outline::build(&inventory(source(Vec::new())), &[]),
        );
        assert!(markdown.contains("<!-- TODO: source=PD2 section=case-1-sorun page=0 -->"));
        assert!(!markdown.contains("[PD0, s. 1]"));
        assert!(!markdown.contains("[PD2, s. 1]"));
    }

    #[test]
    fn selective_skeleton_carries_a_declaration_scope_draft() {
        let markdown = skeleton_markdown(
            "Test",
            "tr",
            "revision-sheet",
            &inventory(source(Vec::new())),
            &Outline::build(&inventory(source(Vec::new())), &[]),
        );
        assert!(markdown.contains("source_scope: \"PD2:1-1\""));
        assert!(markdown.contains("source_scope_mode: declaration"));
        assert!(markdown.contains("Beyan edilen kaynak kapsamı: PD2:1-1"));
        assert!(!markdown.contains("[PD2, s."));
    }

    #[test]
    fn toc_is_a_fallback_only() {
        let mut source = source(vec![Heading {
            heading: "2.1 Giriş".to_string(),
            page: 3,
            level: None,
            block_id: None,
        }]);
        source.sections = vec![CanonicalSection {
            number: "2.1".to_string(),
            title: "Giriş".to_string(),
            page: 9,
            origin: "toc".to_string(),
        }];
        let inventory = inventory(source);
        let outline = Outline::build(&inventory, &[]);
        let item = outline
            .items
            .iter()
            .find(|heading| heading.number == "2.1")
            .expect("heading");
        assert_eq!(item.page, 3);
        assert_eq!(item.origin, HeadingOrigin::Layout);
    }
}
