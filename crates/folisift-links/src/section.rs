use std::collections::BTreeSet;

use folisift_parse::{LayoutBlockKind, SourceLayout};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub id: String,
    pub source: String,
    pub page_start: usize,
    pub page_end: usize,
    pub block_ids: Vec<String>,
    pub heading: Option<String>,
    pub text: String,
    pub chars: usize,
}

/// One real section suggested for an ambiguous or unknown alias.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionCandidate {
    pub id: String,
    pub source: String,
    pub heading: Option<String>,
    pub page_start: usize,
    pub page_end: usize,
    /// Token Jaccard plus a section-number prefix bonus.
    pub score: f64,
}

/// Result of the shared section alias grammar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionResolution {
    /// Original section IDs in source/page order. Split sections stay addressable.
    pub resolved_section_ids: Vec<String>,
    pub resolved_heading: Option<String>,
    pub ambiguous: bool,
    pub not_found: bool,
    /// At most five real sections; empty for a unique resolution.
    pub candidates: Vec<SectionCandidate>,
}

/// Resolves exact IDs and deterministic section aliases across one links report.
///
/// Contiguous or overlapping sections with the same source and normalized full
/// heading form one logical match. The original IDs are retained so exact-ID
/// reads remain stable. Non-contiguous repeats are ambiguous, never guessed.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionResolver {
    sections: Vec<Section>,
}

impl SectionResolver {
    pub fn new(sections: &[Section]) -> Self {
        Self {
            sections: sections.to_vec(),
        }
    }

    pub fn from_sections(sections: Vec<Section>) -> Self {
        Self { sections }
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    pub fn resolve(&self, query: &str) -> SectionResolution {
        let query = query.trim();
        if query.is_empty() {
            return self.not_found(query, None);
        }

        let exact = self
            .sections
            .iter()
            .enumerate()
            .filter(|(_, section)| section.id == query)
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        match exact.as_slice() {
            [index] => return self.single_resolution(*index),
            [] => {}
            _ => return self.ambiguous_resolution(exact),
        }

        let mut candidate_query = query;
        let mut candidate_source = None;
        if let Some((source, heading)) = self.split_source_query(query) {
            candidate_source = Some(source);
            candidate_query = heading;
            let normalized_heading = normalize_heading(heading);
            if !normalized_heading.is_empty() {
                let groups = self.matching_groups(Some(source), |section| {
                    section
                        .heading
                        .as_deref()
                        .is_some_and(|value| heading_matches(value, &normalized_heading))
                });
                if let Some(resolution) = self.resolution_for_groups(groups) {
                    return resolution;
                }
            }

            if let Some(number) = strip_section_prefix(heading) {
                let number = normalize_number(number);
                if is_section_number(&number) {
                    let groups = self.matching_groups(Some(source), |section| {
                        section_number(section).as_deref() == Some(number.as_str())
                    });
                    if let Some(resolution) = self.resolution_for_groups(groups) {
                        return resolution;
                    }
                }
            }
        }

        let heading = normalize_heading(query);
        if !heading.is_empty() {
            let groups = self.matching_groups(None, |section| {
                section
                    .heading
                    .as_deref()
                    .is_some_and(|value| normalize_heading(value) == heading)
            });
            if let Some(resolution) = self.resolution_for_groups(groups) {
                return resolution;
            }
        }

        if let Some((source, number)) = self.split_source_query(query) {
            let number = normalize_number(number);
            if is_section_number(&number) {
                let groups = self.matching_groups(Some(source), |section| {
                    section_number(section).as_deref() == Some(number.as_str())
                });
                if let Some(resolution) = self.resolution_for_groups(groups) {
                    return resolution;
                }
            }
        }

        self.not_found(candidate_query, candidate_source)
    }

    fn single_resolution(&self, index: usize) -> SectionResolution {
        let section = &self.sections[index];
        SectionResolution {
            resolved_section_ids: vec![section.id.clone()],
            resolved_heading: section.heading.clone(),
            ambiguous: false,
            not_found: false,
            candidates: Vec::new(),
        }
    }

    fn ambiguous_resolution(&self, indices: Vec<usize>) -> SectionResolution {
        let mut candidates = indices
            .into_iter()
            .map(|index| self.candidate(index, 1.0))
            .collect::<Vec<_>>();
        sort_candidates(&mut candidates);
        candidates.truncate(5);
        SectionResolution {
            resolved_section_ids: Vec::new(),
            resolved_heading: None,
            ambiguous: true,
            not_found: false,
            candidates,
        }
    }

    fn resolution_for_groups(&self, groups: Vec<MatchGroup>) -> Option<SectionResolution> {
        match groups.as_slice() {
            [] => None,
            [group] => {
                let first = &self.sections[group.members[0]];
                Some(SectionResolution {
                    resolved_section_ids: group
                        .members
                        .iter()
                        .map(|index| self.sections[*index].id.clone())
                        .collect(),
                    resolved_heading: first.heading.clone(),
                    ambiguous: false,
                    not_found: false,
                    candidates: Vec::new(),
                })
            }
            _ => {
                let indices = groups
                    .into_iter()
                    .flat_map(|group| group.members)
                    .collect::<Vec<_>>();
                Some(self.ambiguous_resolution(indices))
            }
        }
    }

    fn matching_groups<F>(&self, source: Option<&str>, matches: F) -> Vec<MatchGroup>
    where
        F: Fn(&Section) -> bool,
    {
        let mut indices = self
            .sections
            .iter()
            .enumerate()
            .filter(|(_, section)| {
                source.is_none_or(|source| section.source.eq_ignore_ascii_case(source))
                    && section.heading.is_some()
                    && matches(section)
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        indices
            .sort_by(|left, right| compare_sections(&self.sections[*left], &self.sections[*right]));

        let mut groups: Vec<MatchGroup> = Vec::new();
        for index in indices {
            let section = &self.sections[index];
            let can_merge = groups.last().is_some_and(|group| {
                let previous = &self.sections[*group.members.last().expect("group member")];
                previous.source == section.source
                    && normalize_heading(previous.heading.as_deref().unwrap_or_default())
                        == normalize_heading(section.heading.as_deref().unwrap_or_default())
                    && section.page_start <= group.page_end.saturating_add(1)
            });
            if can_merge {
                let group = groups.last_mut().expect("group");
                group.members.push(index);
                group.page_end = group.page_end.max(section.page_end);
            } else {
                groups.push(MatchGroup {
                    members: vec![index],
                    page_end: section.page_end,
                });
            }
        }
        groups
    }

    fn split_source_query<'a, 'b>(&'a self, query: &'b str) -> Option<(&'a str, &'b str)> {
        let mut sources = self
            .sections
            .iter()
            .map(|section| section.source.as_str())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        sources.sort_by(|left, right| right.len().cmp(&left.len()).then_with(|| left.cmp(right)));
        for source in sources {
            if let Some(prefix) = query.get(..source.len())
                && prefix.eq_ignore_ascii_case(source)
                && query.as_bytes().get(source.len()) == Some(&b':')
            {
                return Some((source, &query[source.len() + 1..]));
            }
        }
        None
    }

    fn not_found(&self, query: &str, source: Option<&str>) -> SectionResolution {
        SectionResolution {
            resolved_section_ids: Vec::new(),
            resolved_heading: None,
            ambiguous: false,
            not_found: true,
            candidates: self.candidates(query, source),
        }
    }

    fn candidates(&self, query: &str, source: Option<&str>) -> Vec<SectionCandidate> {
        let query = strip_section_prefix(query).unwrap_or(query);
        let query_tokens = heading_tokens(query);
        let query_number = heading_number(query);
        let mut candidates = self
            .sections
            .iter()
            .enumerate()
            .filter(|(_, section)| {
                source.is_none_or(|source| section.source.eq_ignore_ascii_case(source))
                    && section.heading.is_some()
            })
            .filter_map(|(index, section)| {
                let heading = section.heading.as_deref().expect("heading");
                let heading_tokens = heading_tokens(heading);
                let jaccard = token_jaccard(&query_tokens, &heading_tokens);
                let prefix = section_prefix_bonus(
                    query_number.as_deref(),
                    section_number(section).as_deref(),
                );
                let score = jaccard + prefix;
                (score > 0.0).then(|| self.candidate(index, score))
            })
            .collect::<Vec<_>>();
        sort_candidates(&mut candidates);
        candidates.truncate(5);
        candidates
    }

    fn candidate(&self, index: usize, score: f64) -> SectionCandidate {
        let section = &self.sections[index];
        SectionCandidate {
            id: section.id.clone(),
            source: section.source.clone(),
            heading: section.heading.clone(),
            page_start: section.page_start,
            page_end: section.page_end,
            score,
        }
    }
}

#[derive(Debug)]
struct MatchGroup {
    members: Vec<usize>,
    page_end: usize,
}

/// Resolve one alias without constructing a reusable resolver.
pub fn resolve_section_alias(sections: &[Section], query: &str) -> SectionResolution {
    SectionResolver::new(sections).resolve(query)
}

pub fn sections_from_layout(layout: &SourceLayout, max_chars: usize) -> Vec<Section> {
    let max_chars = max_chars.max(200);
    let mut sections = Vec::new();
    let mut current: Option<Section> = None;
    let mut index = 0usize;

    for page in &layout.pages {
        for block in &page.blocks {
            if block.kind == LayoutBlockKind::Heading {
                let heading = block.text_or_empty().trim().to_string();
                if heading.is_empty() {
                    continue;
                }
                if let Some(section) = current.as_mut()
                    && section.text.trim() == section.heading.as_deref().unwrap_or_default()
                {
                    // A wrapped heading (for example "2.18 ..." followed by
                    // "Languages):") is still one heading, not a new section.
                    let combined = format!(
                        "{} {heading}",
                        section.heading.as_deref().unwrap_or_default()
                    );
                    section.heading = Some(combined.clone());
                    section.text = combined;
                    section.chars = section.text.chars().count();
                    section.block_ids.push(block.id.clone());
                    continue;
                }
                if let Some(section) = current.take()
                    && !section.text.trim().is_empty()
                {
                    sections.push(section);
                }
                index += 1;
                current = Some(Section {
                    id: format!("{}:p{}:s{}", layout.source, page.page, index),
                    source: layout.source.clone(),
                    page_start: page.page,
                    page_end: page.page,
                    block_ids: vec![block.id.clone()],
                    heading: Some(heading.clone()),
                    text: heading,
                    chars: 0,
                });
                continue;
            }

            let text = block_text(block);
            if text.is_empty() {
                continue;
            }
            if current.is_none() {
                index += 1;
                current = Some(Section {
                    id: format!("{}:p{}:s{}", layout.source, page.page, index),
                    source: layout.source.clone(),
                    page_start: page.page,
                    page_end: page.page,
                    block_ids: Vec::new(),
                    heading: None,
                    text: String::new(),
                    chars: 0,
                });
            }
            let section = current.as_mut().expect("section");
            if !section.text.is_empty() && section.chars + text.chars().count() > max_chars {
                let mut next = section.clone();
                next.id = format!("{}:p{}:s{}", layout.source, page.page, index + 1);
                next.block_ids = vec![block.id.clone()];
                next.text = text.clone();
                next.chars = text.chars().count();
                next.page_start = page.page;
                next.page_end = page.page;
                sections.push(current.take().expect("section"));
                index += 1;
                current = Some(next);
            } else {
                if !section.text.is_empty() {
                    section.text.push('\n');
                }
                section.text.push_str(&text);
                section.chars = section.text.chars().count();
                section.page_end = page.page;
                section.block_ids.push(block.id.clone());
            }
        }
    }
    if let Some(section) = current
        && !section.text.trim().is_empty()
    {
        sections.push(section);
    }
    sections
}

fn block_text(block: &folisift_parse::LayoutBlock) -> String {
    if let Some(text) = block.text.as_deref() {
        return text.trim().to_string();
    }
    if !block.header.is_empty() || !block.rows.is_empty() {
        let mut lines = Vec::new();
        if !block.header.is_empty() {
            lines.push(
                block
                    .header
                    .iter()
                    .map(|cell| cell.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" | "),
            );
        }
        for row in &block.rows {
            lines.push(
                row.iter()
                    .map(|cell| cell.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" | "),
            );
        }
        return lines.join("\n");
    }
    if !block.lines.is_empty() {
        return block.lines.join("\n");
    }
    String::new()
}

/// Shared NFKC/case/PUA normalization for heading identity and topic tokens.
pub(crate) fn normalize_heading(value: &str) -> String {
    let normalized: String = value.nfkc().collect();
    let mut out = String::new();
    for character in normalized.chars() {
        if is_pua(character) {
            out.push(' ');
            continue;
        }
        for lower in character.to_lowercase() {
            if is_combining_mark(lower) {
                continue;
            }
            if lower.is_alphanumeric() {
                out.push(lower);
            } else if !out.ends_with(' ') {
                out.push(' ');
            }
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_pua(character: char) -> bool {
    matches!(character as u32, 0xE000..=0xF8FF | 0xF0000..=0xFFFFD | 0x100000..=0x10FFFD)
}

fn is_combining_mark(character: char) -> bool {
    matches!(
        character as u32,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    )
}

fn heading_matches(heading: &str, query: &str) -> bool {
    normalize_heading(heading) == query || heading_title(heading) == query
}

fn heading_title(heading: &str) -> String {
    let normalized = normalize_heading(heading);
    let Some(number) = heading_number(heading) else {
        return normalized;
    };
    let number_parts = number.split('.').count();
    let mut tokens = normalized.split_whitespace();
    for _ in 0..number_parts {
        let Some(token) = tokens.next() else {
            return normalized;
        };
        if !token.chars().all(|character| character.is_ascii_digit()) {
            return normalized;
        }
    }
    tokens.collect::<Vec<_>>().join(" ")
}

fn section_number(section: &Section) -> Option<String> {
    section.heading.as_deref().and_then(heading_number)
}

fn heading_number(value: &str) -> Option<String> {
    let value: String = value.trim().nfkc().collect();
    let mut end = 0usize;
    for (index, character) in value.char_indices() {
        if character.is_ascii_digit() || character == '.' {
            end = index + character.len_utf8();
        } else {
            break;
        }
    }
    let number = value.get(..end)?.trim_matches('.');
    is_section_number(number).then(|| number.to_string())
}

fn normalize_number(value: &str) -> String {
    let value: String = value.trim().nfkc().collect();
    value.trim_end_matches('.').to_string()
}

fn is_section_number(value: &str) -> bool {
    !value.is_empty()
        && value.chars().any(|character| character.is_ascii_digit())
        && value
            .chars()
            .all(|character| character.is_ascii_digit() || character == '.')
}

fn strip_section_prefix(value: &str) -> Option<&str> {
    let prefix = "section:";
    value
        .get(..prefix.len())?
        .eq_ignore_ascii_case(prefix)
        .then_some(&value[prefix.len()..])
}

fn heading_tokens(value: &str) -> BTreeSet<String> {
    normalize_heading(value)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

fn token_jaccard(left: &BTreeSet<String>, right: &BTreeSet<String>) -> f64 {
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    let intersection = left.intersection(right).count() as f64;
    let union = left.union(right).count() as f64;
    intersection / union
}

fn section_prefix_bonus(query: Option<&str>, heading: Option<&str>) -> f64 {
    let (Some(query), Some(heading)) = (query, heading) else {
        return 0.0;
    };
    let query_child = query.starts_with(&format!("{heading}."));
    let heading_child = heading.starts_with(&format!("{query}."));
    if query == heading || query_child || heading_child {
        0.25
    } else {
        0.0
    }
}

fn compare_sections(left: &Section, right: &Section) -> std::cmp::Ordering {
    left.source
        .cmp(&right.source)
        .then_with(|| left.page_start.cmp(&right.page_start))
        .then_with(|| left.page_end.cmp(&right.page_end))
        .then_with(|| left.id.cmp(&right.id))
}

fn sort_candidates(candidates: &mut [SectionCandidate]) {
    candidates.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.source.cmp(&right.source))
            .then_with(|| left.page_start.cmp(&right.page_start))
            .then_with(|| left.page_end.cmp(&right.page_end))
            .then_with(|| {
                left.heading
                    .as_deref()
                    .unwrap_or_default()
                    .cmp(right.heading.as_deref().unwrap_or_default())
            })
            .then_with(|| left.id.cmp(&right.id))
    });
}

/// Read a logical section through the shared alias grammar.
///
/// Contiguous split sections are concatenated in source/page order. On an
/// ambiguous or unknown alias the resolution (including at most five real
/// candidates) is returned instead of guessing.
pub fn read_section_alias(
    layouts: &[SourceLayout],
    query: &str,
    source: Option<&str>,
    max_chars: usize,
    offset: usize,
    mode: &str,
) -> std::result::Result<folisift_parse::SectionRead, SectionResolution> {
    let sections = layouts
        .iter()
        .filter(|layout| {
            source.is_none_or(|wanted| {
                layout.source.eq_ignore_ascii_case(wanted)
                    || layout
                        .source
                        .trim_end_matches(".pdf")
                        .eq_ignore_ascii_case(wanted.trim_end_matches(".pdf"))
            })
        })
        .flat_map(|layout| sections_from_layout(layout, 24_000))
        .collect::<Vec<_>>();
    let resolver = SectionResolver::new(&sections);
    let resolution = resolver.resolve(query);
    if resolution.ambiguous || resolution.not_found || resolution.resolved_section_ids.is_empty() {
        return Err(resolution);
    }
    let selected = resolution
        .resolved_section_ids
        .iter()
        .filter_map(|id| sections.iter().find(|section| section.id == *id))
        .collect::<Vec<_>>();
    let first = selected[0];
    let full = selected
        .iter()
        .map(|section| section.text.trim())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let chars = full.chars().count();
    let max_chars = max_chars.clamp(20, 24_000);
    let start = offset.min(chars);
    let text = match mode {
        "summary" => summary_text(&full, max_chars),
        "claims" => claim_text(&full),
        "tables" => full
            .lines()
            .filter(|line| line.contains('|'))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => full.chars().skip(start).take(max_chars).collect::<String>(),
    };
    let truncated = if mode == "full" {
        start + text.chars().count() < chars
    } else {
        text.chars().count() > max_chars
    };
    let text = text.chars().take(max_chars).collect::<String>();
    let heading = first.heading.clone().unwrap_or_else(|| query.to_string());
    let level = if heading.matches('.').count() >= 2 {
        "heading"
    } else if heading.matches('.').count() == 1 {
        "section"
    } else {
        "chapter"
    };
    Ok(folisift_parse::SectionRead {
        source: first.source.clone(),
        heading,
        level: level.to_string(),
        mode: mode.to_string(),
        page_start: selected
            .iter()
            .map(|section| section.page_start)
            .min()
            .unwrap_or(1),
        page_end: selected
            .iter()
            .map(|section| section.page_end)
            .max()
            .unwrap_or(1),
        text,
        chars,
        estimated_tokens: chars.div_ceil(4),
        truncated,
        next_offset: (mode == "full" && truncated).then_some(start + max_chars),
    })
}

fn summary_text(text: &str, max_chars: usize) -> String {
    let sentences = text
        .split_inclusive(['.', '!', '?'])
        .map(str::trim)
        .filter(|sentence| !sentence.is_empty())
        .take(4)
        .collect::<Vec<_>>()
        .join(" ");
    let source = if sentences.chars().count() >= 80 {
        sentences
    } else {
        text.to_string()
    };
    source.chars().take(max_chars).collect()
}

fn claim_text(text: &str) -> String {
    let kept = text
        .split_inclusive(['.', '!', '?'])
        .map(str::trim)
        .filter(|sentence| {
            sentence.chars().count() >= 20
                && (sentence.contains('[')
                    || sentence.chars().any(|character| character.is_ascii_digit())
                    || sentence.to_lowercase().contains("artar")
                    || sentence.to_lowercase().contains("azalır"))
        })
        .collect::<Vec<_>>();
    if kept.is_empty() {
        text.to_string()
    } else {
        kept.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use folisift_parse::{LayoutBlock, LayoutBlockKind, PageLayout};

    fn block(id: &str, kind: LayoutBlockKind, text: &str) -> LayoutBlock {
        LayoutBlock {
            id: id.to_string(),
            kind,
            bbox: None,
            text: Some(text.to_string()),
            level: None,
            bold: false,
            italic: false,
            ordered: None,
            marker: None,
            lines: vec![],
            lang: None,
            header: vec![],
            rows: vec![],
            header_rows: None,
            figure_id: None,
            figure_format: None,
        }
    }

    fn section(
        id: &str,
        source: &str,
        page_start: usize,
        page_end: usize,
        heading: &str,
    ) -> Section {
        Section {
            id: id.to_string(),
            source: source.to_string(),
            page_start,
            page_end,
            block_ids: vec![format!("{id}:block")],
            heading: Some(heading.to_string()),
            text: heading.to_string(),
            chars: heading.chars().count(),
        }
    }

    #[test]
    fn sections_start_at_headings_and_keep_page_ranges() {
        let layout = SourceLayout::new(
            "PD0",
            1,
            vec![PageLayout {
                page: 1,
                page_label: None,
                width: 600.0,
                height: 800.0,
                content_bounds: None,
                blocks: vec![
                    block("PD0:p1:b0", LayoutBlockKind::Heading, "1. Intro"),
                    block("PD0:p1:b1", LayoutBlockKind::Paragraph, "Body text."),
                    block("PD0:p1:b2", LayoutBlockKind::Heading, "2. Next"),
                    block("PD0:p1:b3", LayoutBlockKind::Paragraph, "More text."),
                ],
            }],
        );
        let sections = sections_from_layout(&layout, 1200);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].heading.as_deref(), Some("1. Intro"));
        assert_eq!(sections[0].page_start, 1);
        assert_eq!(sections[0].block_ids, vec!["PD0:p1:b0", "PD0:p1:b1"]);
        assert!(sections[1].text.contains("More text."));
    }

    #[test]
    fn wrapped_heading_keeps_the_complete_alias() {
        let layout = SourceLayout::new(
            "PD2",
            1,
            vec![PageLayout {
                page: 26,
                page_label: None,
                width: 600.0,
                height: 800.0,
                content_bounds: None,
                blocks: vec![
                    block("PD2:p26:b0", LayoutBlockKind::Heading, "2.18"),
                    block("PD2:p26:b1", LayoutBlockKind::Heading, "Languages):"),
                    block("PD2:p26:b2", LayoutBlockKind::Paragraph, "Body."),
                ],
            }],
        );
        let sections = sections_from_layout(&layout, 1200);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].heading.as_deref(), Some("2.18 Languages):"));
        assert_eq!(
            SectionResolver::new(&sections)
                .resolve("PD2:Languages")
                .resolved_section_ids,
            vec![sections[0].id.clone()]
        );
    }

    #[test]
    fn normalization_is_nfkc_turkish_case_and_pua_safe() {
        assert_eq!(
            normalize_heading(" １.  İSTANBUL—ÇÖZÜM\u{E000} "),
            "1 istanbul çözüm"
        );
        assert_eq!(normalize_heading("① ² ³"), "1 2 3");
        assert_eq!(heading_number("１.１. Giriş").as_deref(), Some("1.1"));
    }

    #[test]
    fn aliases_resolve_contiguous_split_sections_and_keep_exact_ids() {
        let sections = vec![
            section("PD2:p25:s1", "PD2", 25, 26, "2.18 Languages"),
            section("PD2:p27:s2", "PD2", 27, 27, "2.18 Languages"),
        ];
        let resolver = SectionResolver::new(&sections);
        for query in [
            "PD2:2.18 Languages",
            "PD2:Languages",
            "PD2:section:2.18",
            "PD2:2.18",
            "pd2:２.１８",
            "２.１８ ＬＡＮＧＵＡＧＥＳ",
        ] {
            let resolution = resolver.resolve(query);
            assert!(!resolution.ambiguous, "{query}");
            assert!(!resolution.not_found, "{query}");
            assert_eq!(
                resolution.resolved_section_ids,
                vec!["PD2:p25:s1".to_string(), "PD2:p27:s2".to_string()],
                "{query}"
            );
        }
        let exact = resolver.resolve("PD2:p25:s1");
        assert_eq!(exact.resolved_section_ids, vec!["PD2:p25:s1"]);
    }

    #[test]
    fn repeated_noncontiguous_headings_are_ambiguous() {
        let sections = vec![
            section("PD2:p1:s1", "PD2", 1, 1, "Introduction"),
            section("PD2:p3:s2", "PD2", 3, 3, "Introduction"),
        ];
        let resolution = SectionResolver::new(&sections).resolve("PD2:Introduction");
        assert!(resolution.ambiguous);
        assert!(!resolution.not_found);
        assert!(resolution.resolved_section_ids.is_empty());
        assert_eq!(resolution.candidates.len(), 2);
    }

    #[test]
    fn global_heading_repeats_across_sources_require_qualification() {
        let sections = vec![
            section("PD1:p1:s1", "PD1", 1, 1, "1. Introduction"),
            section("PD2:p1:s1", "PD2", 1, 1, "1. Introduction"),
        ];
        let resolver = SectionResolver::new(&sections);
        assert!(resolver.resolve("1. Introduction").ambiguous);
        assert_eq!(
            resolver.resolve("PD2:1. Introduction").resolved_section_ids,
            vec!["PD2:p1:s1"]
        );
    }

    #[test]
    fn exact_id_wins_over_alias_interpretation() {
        let sections = vec![
            section("PD2:Introduction", "PD2", 1, 1, "Something else"),
            section("PD2:p1:s1", "PD2", 1, 1, "Introduction"),
        ];
        let resolution = SectionResolver::new(&sections).resolve("PD2:Introduction");
        assert_eq!(resolution.resolved_section_ids, vec!["PD2:Introduction"]);
        assert_eq!(
            resolution.resolved_heading.as_deref(),
            Some("Something else")
        );
    }

    #[test]
    fn unknown_query_returns_top_five_scored_candidates_without_filler() {
        let mut sections = vec![
            section("PD2:p1:s1", "PD2", 1, 1, "2.1.3 Memory"),
            section("PD2:p2:s2", "PD2", 2, 2, "2.10 Memory Management"),
            section("PD2:p3:s3", "PD2", 3, 3, "2.11 Memory Management"),
            section("PD2:p4:s4", "PD2", 4, 4, "2.12 Memory Management"),
            section("PD2:p5:s5", "PD2", 5, 5, "Memory Allocation"),
            section("PD2:p6:s6", "PD2", 6, 6, "Cache Memory"),
            section("PD2:p7:s7", "PD2", 7, 7, "Geology"),
        ];
        sections.reverse();
        let resolver = SectionResolver::new(&sections);
        let resolution = resolver.resolve("2.1 Memory");
        assert!(resolution.not_found);
        assert!(!resolution.ambiguous);
        assert_eq!(resolution.candidates.len(), 5);
        assert_eq!(resolution.candidates[0].id, "PD2:p1:s1");
        assert!(
            resolution
                .candidates
                .iter()
                .all(|candidate| candidate.score > 0.0)
        );
        assert!(
            resolution
                .candidates
                .iter()
                .all(|candidate| candidate.id != "PD2:p7:s7")
        );
        assert_eq!(
            resolution.candidates,
            SectionResolver::new(&sections)
                .resolve("2.1 Memory")
                .candidates
        );
        assert!(resolver.resolve("unrelated").candidates.is_empty());
    }

    #[test]
    fn alias_read_merges_contiguous_split_sections() {
        let pages = vec![
            PageLayout {
                page: 1,
                page_label: None,
                width: 600.0,
                height: 800.0,
                content_bounds: None,
                blocks: vec![
                    block("p1-h", LayoutBlockKind::Heading, "2.1 Memory"),
                    block("p1-p", LayoutBlockKind::Paragraph, "First part."),
                ],
            },
            PageLayout {
                page: 2,
                page_label: None,
                width: 600.0,
                height: 800.0,
                content_bounds: None,
                blocks: vec![
                    block("p2-h", LayoutBlockKind::Heading, "2.1 Memory"),
                    block("p2-p", LayoutBlockKind::Paragraph, "Second part."),
                ],
            },
        ];
        let layout = SourceLayout::new("PD2", 2, pages);
        let read = read_section_alias(&[layout], "PD2:section:2.1", None, 100, 0, "full")
            .expect("resolved section");
        assert_eq!(read.page_start, 1);
        assert_eq!(read.page_end, 2);
        assert!(read.text.contains("First part."));
        assert!(read.text.contains("Second part."));
    }

    #[test]
    fn source_qualified_miss_suggests_only_that_source() {
        let sections = vec![
            section("PD1:p1:s1", "PD1", 1, 1, "Memory"),
            section("PD2:p1:s1", "PD2", 1, 1, "Memory Cache"),
        ];
        let resolution = SectionResolver::new(&sections).resolve("PD2:Memory");
        assert!(resolution.not_found);
        assert_eq!(resolution.candidates.len(), 1);
        assert_eq!(resolution.candidates[0].source, "PD2");
    }

    #[test]
    fn empty_query_is_not_found_without_candidates() {
        let sections = vec![section("PD2:p1:s1", "PD2", 1, 1, "Memory")];
        let resolution = resolve_section_alias(&sections, "  ");
        assert!(resolution.not_found);
        assert!(resolution.candidates.is_empty());
    }
}
