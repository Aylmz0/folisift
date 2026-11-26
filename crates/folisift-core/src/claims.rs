//! Deterministic, review-only claim extraction.
//!
//! A citation is traceability, not verification. This module finds high-signal
//! claims (numbers, dates, comparisons, causal statements) and whether they
//! carry a page reference. It never decides that a claim is true.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

static PAGE_REF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:\[)?\b([\p{L}\p{N}_.-]+)\s*,\s*(?:s|p)\.\s*(\d+)(?:\s*[–-]\s*(\d+))?(?:\])?",
    )
    .expect("valid page reference regex")
});
static CITATION_GROUP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\[\s*([\p{L}\p{N}_.-]+)\s*,\s*(?:s|p)\.\s*([0-9\s,–-]+)\]")
        .expect("valid citation group regex")
});

static HIGH_SIGNAL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(\d|%|artar|azalır|daha (az|çok|fazla)|önce|sonra|çünkü|bu yüzden|nedeniyle|before|after|more|less|increase|decrease|because|therefore|percent|between|since)",
    )
    .expect("valid claim regex")
});

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ClaimRef {
    pub source: String,
    pub page: usize,
    pub end_page: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CitationOrigin {
    Direct,
    Inherited,
}

#[derive(Debug, Clone, Serialize)]
pub struct Claim {
    pub line: usize,
    pub section: Option<String>,
    pub kind: String,
    pub severity: String,
    pub text: String,
    pub references: Vec<ClaimRef>,
    pub citation_origin: Option<CitationOrigin>,
    pub inherited_from_line: Option<usize>,
    pub referenced: bool,
    pub missing_citation: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClaimReport {
    pub total: usize,
    /// All claims with a direct or inherited citation.
    pub referenced: usize,
    pub direct_referenced: usize,
    pub inherited_referenced: usize,
    pub unreferenced: usize,
    pub noise_filtered: usize,
    pub claims: Vec<Claim>,
}

impl ClaimReport {
    pub fn write_markdown(&self, path: &std::path::Path) -> crate::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| crate::error::io(parent, error))?;
        }
        let mut out = String::from("# Claim spot-check\n\n");
        out.push_str("A citation is traceability, not verification. Check the subject, number/unit, date, causal wording and qualifiers against the cited page.\n\n");
        out.push_str(&format!(
            "High-signal claims: **{}** · referenced: **{}** (direct: **{}**, inherited: **{}**) · unreferenced: **{}**\n\n",
            self.total, self.referenced, self.direct_referenced, self.inherited_referenced, self.unreferenced
        ));
        out.push_str("| Line | Section | Severity | Kind | Source page(s) | Claim |\n|---:|---|---|---|---|---|\n");
        for claim in &self.claims {
            let text = claim.text.replace('|', "\\|");
            let text = text.chars().take(240).collect::<String>();
            let refs = if claim.references.is_empty() {
                "**missing**".to_string()
            } else {
                claim
                    .references
                    .iter()
                    .map(|reference| match reference.end_page {
                        Some(end) => format!("{} s. {}-{}", reference.source, reference.page, end),
                        None => format!("{} s. {}", reference.source, reference.page),
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} |\n",
                claim.line,
                claim.section.as_deref().unwrap_or("—"),
                claim.severity,
                claim.kind,
                refs,
                text
            ));
        }
        out.push_str("\nThis report is a reading aid, not a truth verdict.\n");
        std::fs::write(path, out).map_err(|error| crate::error::io(path, error))
    }
}

fn claim_references(text: &str) -> Vec<ClaimRef> {
    let mut refs = Vec::new();
    for capture in CITATION_GROUP_RE.captures_iter(text) {
        let Some(source) = capture.get(1).map(|value| value.as_str().to_string()) else {
            continue;
        };
        let Some(ranges) = capture.get(2).map(|value| value.as_str()) else {
            continue;
        };
        for part in ranges.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let (page, end_page) = if let Some((start, end)) = part.split_once(['–', '-']) {
                let (Ok(start), Ok(end)) = (start.trim().parse(), end.trim().parse()) else {
                    continue;
                };
                (start, Some(end))
            } else if let Ok(page) = part.parse() {
                (page, None)
            } else {
                continue;
            };
            let reference = ClaimRef {
                source: source.clone(),
                page,
                end_page,
            };
            if !refs.contains(&reference) {
                refs.push(reference);
            }
        }
    }
    for capture in PAGE_REF_RE.captures_iter(text) {
        let Some(reference) = capture.get(1).and_then(|source| {
            Some(ClaimRef {
                source: source.as_str().to_string(),
                page: capture.get(2)?.as_str().parse().ok()?,
                end_page: capture
                    .get(3)
                    .and_then(|value| value.as_str().parse::<usize>().ok()),
            })
        }) else {
            continue;
        };
        if !refs.contains(&reference) {
            refs.push(reference);
        }
    }
    refs
}

#[derive(Clone)]
struct CitationScope {
    references: Vec<ClaimRef>,
    line: usize,
}

struct ClaimCitation {
    references: Vec<ClaimRef>,
    origin: Option<CitationOrigin>,
    inherited_from_line: Option<usize>,
}

impl ClaimCitation {
    fn direct(references: Vec<ClaimRef>) -> Self {
        Self {
            references,
            origin: Some(CitationOrigin::Direct),
            inherited_from_line: None,
        }
    }

    fn inherited(scope: &CitationScope) -> Self {
        Self {
            references: scope.references.clone(),
            origin: Some(CitationOrigin::Inherited),
            inherited_from_line: Some(scope.line),
        }
    }

    fn unreferenced() -> Self {
        Self {
            references: Vec::new(),
            origin: None,
            inherited_from_line: None,
        }
    }
}

struct ListItem {
    text: String,
    line: usize,
    citation_line: Option<usize>,
}

struct ClaimExtractor {
    claims: Vec<Claim>,
    noise_filtered: usize,
    section: Option<String>,
    fenced: bool,
    in_recall: bool,
    paragraph: String,
    paragraph_line: usize,
    paragraph_citation_line: Option<usize>,
    item: Option<ListItem>,
    list_active: bool,
    list_scope: Option<CitationScope>,
    lead_in_scope: Option<CitationScope>,
}

impl ClaimExtractor {
    fn new() -> Self {
        Self {
            claims: Vec::new(),
            noise_filtered: 0,
            section: None,
            fenced: false,
            in_recall: false,
            paragraph: String::new(),
            paragraph_line: 0,
            paragraph_citation_line: None,
            item: None,
            list_active: false,
            list_scope: None,
            lead_in_scope: None,
        }
    }

    fn finish_paragraph(&mut self) {
        if self.paragraph.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.paragraph);
        let references = claim_references(&text);
        let citation = if references.is_empty() {
            ClaimCitation::unreferenced()
        } else {
            ClaimCitation::direct(references.clone())
        };
        let section = self.section.clone();
        push_claims(
            &text,
            self.paragraph_line,
            section.as_deref(),
            citation,
            &mut self.claims,
            &mut self.noise_filtered,
        );
        self.lead_in_scope = (!references.is_empty()).then_some(CitationScope {
            references,
            line: self.paragraph_citation_line.unwrap_or(self.paragraph_line),
        });
        self.paragraph_citation_line = None;
    }

    fn finish_item(&mut self) {
        let Some(item) = self.item.take() else {
            return;
        };
        let direct_references = claim_references(&item.text);
        let citation = if direct_references.is_empty() {
            self.list_scope
                .as_ref()
                .map(ClaimCitation::inherited)
                .unwrap_or_else(ClaimCitation::unreferenced)
        } else {
            let scope = CitationScope {
                references: direct_references.clone(),
                line: item.citation_line.unwrap_or(item.line),
            };
            self.list_scope = Some(scope);
            ClaimCitation::direct(direct_references)
        };
        let section = self.section.clone();
        push_claims(
            &item.text,
            item.line,
            section.as_deref(),
            citation,
            &mut self.claims,
            &mut self.noise_filtered,
        );
    }

    fn start_item(&mut self, text: &str, line: usize) {
        self.finish_paragraph();
        self.finish_item();
        if !self.list_active {
            self.list_active = true;
            self.list_scope = self.lead_in_scope.take();
        }
        self.lead_in_scope = None;
        let citation_line = (!claim_references(text).is_empty()).then_some(line);
        self.item = Some(ListItem {
            text: text.to_string(),
            line,
            citation_line,
        });
    }

    fn append_item(&mut self, text: &str, line: usize) {
        let Some(item) = self.item.as_mut() else {
            return;
        };
        if !item.text.is_empty() {
            item.text.push(' ');
        }
        item.text.push_str(text);
        if item.citation_line.is_none() && !claim_references(text).is_empty() {
            item.citation_line = Some(line);
        }
    }

    fn reset_list(&mut self) {
        self.list_active = false;
        self.list_scope = None;
        self.lead_in_scope = None;
    }
}

pub fn extract_claims(markdown: &str) -> ClaimReport {
    let body = strip_frontmatter(markdown);
    let mut extractor = ClaimExtractor::new();
    for (index, raw) in body.lines().enumerate() {
        let line_number = index + 1;
        let line = raw.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            extractor.finish_paragraph();
            extractor.fenced = !extractor.fenced;
            continue;
        }
        if extractor.fenced {
            continue;
        }
        if let Some(heading) = line.strip_prefix('#') {
            extractor.finish_paragraph();
            extractor.finish_item();
            extractor.reset_list();
            let heading = heading.trim_start_matches('#').trim();
            if !heading.is_empty() {
                extractor.section = Some(heading.to_string());
            }
            continue;
        }
        if let Some(directive) = line.strip_prefix(":::") {
            extractor.finish_paragraph();
            extractor.finish_item();
            extractor.reset_list();
            let directive = directive.trim();
            if directive.is_empty() {
                extractor.in_recall = false;
            } else if directive
                .split_whitespace()
                .next()
                .is_some_and(|kind| kind == "recall")
            {
                extractor.in_recall = true;
            }
            continue;
        }
        if extractor.in_recall {
            extractor.finish_paragraph();
            extractor.finish_item();
            continue;
        }
        if line.is_empty() {
            extractor.finish_paragraph();
            continue;
        }
        if line.starts_with('|') || line.starts_with("<!--") {
            extractor.finish_paragraph();
            extractor.finish_item();
            extractor.reset_list();
            continue;
        }
        if let Some(content) = list_item_content(raw) {
            extractor.start_item(content, line_number);
            continue;
        }
        if extractor.item.is_some() && is_list_continuation(raw) {
            extractor.append_item(line, line_number);
            continue;
        }

        extractor.finish_paragraph();
        extractor.finish_item();
        extractor.reset_list();
        if extractor.paragraph.is_empty() {
            extractor.paragraph_line = line_number;
        } else {
            extractor.paragraph.push(' ');
        }
        if extractor.paragraph_citation_line.is_none() && !claim_references(line).is_empty() {
            extractor.paragraph_citation_line = Some(line_number);
        }
        extractor.paragraph.push_str(line);
    }
    extractor.finish_paragraph();
    extractor.finish_item();

    let direct_referenced = extractor
        .claims
        .iter()
        .filter(|claim| claim.citation_origin == Some(CitationOrigin::Direct))
        .count();
    let inherited_referenced = extractor
        .claims
        .iter()
        .filter(|claim| claim.citation_origin == Some(CitationOrigin::Inherited))
        .count();
    let referenced = direct_referenced + inherited_referenced;
    ClaimReport {
        total: extractor.claims.len(),
        referenced,
        direct_referenced,
        inherited_referenced,
        unreferenced: extractor.claims.len() - referenced,
        noise_filtered: extractor.noise_filtered,
        claims: extractor.claims,
    }
}

fn list_item_content(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    for marker in ['-', '*', '+'] {
        if let Some(rest) = trimmed.strip_prefix(marker)
            && rest
                .chars()
                .next()
                .is_some_and(|character| character.is_whitespace())
        {
            return Some(rest.trim_start());
        }
    }
    let digit_end = trimmed
        .bytes()
        .take_while(|character| character.is_ascii_digit())
        .count();
    if digit_end == 0 {
        return None;
    }
    let rest = trimmed[digit_end..]
        .strip_prefix('.')
        .or_else(|| trimmed[digit_end..].strip_prefix(')'))?;
    if !rest
        .chars()
        .next()
        .is_some_and(|character| character.is_whitespace())
    {
        return None;
    }
    Some(rest.trim_start())
}

fn is_list_continuation(line: &str) -> bool {
    line.chars()
        .next()
        .is_some_and(|character| character.is_whitespace())
}

fn clean_claim_text(text: &str) -> String {
    let without_groups = CITATION_GROUP_RE.replace_all(text, "");
    let without_references = PAGE_REF_RE.replace_all(&without_groups, "");
    let mut cleaned = without_references
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for punctuation in ['.', ',', '!', '?', ';', ':'] {
        cleaned = cleaned.replace(&format!(" {punctuation}"), &punctuation.to_string());
    }
    cleaned
}

fn push_claims(
    text: &str,
    line: usize,
    section: Option<&str>,
    citation: ClaimCitation,
    claims: &mut Vec<Claim>,
    noise_filtered: &mut usize,
) {
    let cleaned = clean_claim_text(text);
    for sentence in split_sentences(&cleaned) {
        let text = sentence.trim();
        if text.is_empty() {
            continue;
        }
        if text.chars().count() < 20
            || text.ends_with('?')
            || is_transition(text)
            || !HIGH_SIGNAL_RE.is_match(text)
        {
            *noise_filtered += 1;
            continue;
        }
        let kind = classify(text);
        let severity = severity(text, &kind);
        let referenced = !citation.references.is_empty();
        claims.push(Claim {
            line,
            section: section.map(ToString::to_string),
            kind,
            severity,
            text: text.to_string(),
            citation_origin: citation.origin,
            inherited_from_line: citation.inherited_from_line,
            referenced,
            missing_citation: !referenced,
            references: citation.references.clone(),
        });
    }
}

fn is_transition(text: &str) -> bool {
    let lower = text.to_lowercase();
    let trimmed = lower.trim_start_matches(['-', '*', ' ']);
    [
        "ancak ",
        "ayrıca ",
        "bu nedenle ",
        "dolayısıyla ",
        "öte yandan ",
        "however ",
        "therefore ",
        "moreover ",
    ]
    .iter()
    .any(|prefix| trimmed.starts_with(prefix))
        && !trimmed.chars().any(|character| character.is_ascii_digit())
}

fn severity(text: &str, kind: &str) -> String {
    let lower = text.to_lowercase();
    if kind == "number/date"
        || lower.contains('%')
        || lower.contains("artar")
        || lower.contains("azalır")
        || lower.contains("increase")
        || lower.contains("decrease")
    {
        "high".to_string()
    } else if kind == "comparison" || lower.contains("nedeniyle") || lower.contains("because") {
        "medium".to_string()
    } else {
        "low".to_string()
    }
}

fn classify(text: &str) -> String {
    let lower = text.to_lowercase();
    if lower.contains('%') || lower.chars().any(|character| character.is_ascii_digit()) {
        "number/date".to_string()
    } else if lower.contains("daha")
        || lower.contains("more")
        || lower.contains("less")
        || lower.contains("artar")
        || lower.contains("azalır")
    {
        "comparison".to_string()
    } else {
        "causal".to_string()
    }
}

fn split_sentences(line: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    for (index, character) in line.char_indices() {
        if !matches!(character, '.' | '!' | '?') {
            continue;
        }
        let after = &line[index + character.len_utf8()..];
        let trimmed = after.trim_start();
        let next = trimmed.chars().next();
        if next.is_some_and(|value| value.is_uppercase() || matches!(value, '"' | '“')) {
            let end = index + character.len_utf8();
            parts.push(line[start..end].trim());
            start = end + (after.len() - trimmed.len());
        }
    }
    let tail = line[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

fn strip_frontmatter(markdown: &str) -> &str {
    let Some(rest) = markdown.strip_prefix("---\n") else {
        return markdown;
    };
    let Some((_, body)) = rest.split_once("\n---\n") else {
        return markdown;
    };
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_high_signal_claims_and_missing_refs() {
        let markdown = "---\ntitle: X\n---\n\nRecall improves by 20% after one week [SRC1, s. 4].\nThe sample was small.\nThis increases retention [SRC1, s. 5].\n";
        let report = extract_claims(markdown);
        assert_eq!(report.total, 2);
        assert_eq!(report.referenced, 2);
        let markdown = "Recall improves by 20% after one week.\n";
        assert_eq!(extract_claims(markdown).unreferenced, 1);
    }

    #[test]
    fn claims_carry_section_severity_and_missing_citation() {
        let report = extract_claims(
            "## 2.1 Sonuçlar\n\nRetention increased by 20% after one week [SRC1, s. 4].\n\nAncak bu sonuç beklenmedikti.\n\nKatılımcılar daha az hata yaptı.\n",
        );
        let dated = report
            .claims
            .iter()
            .find(|claim| claim.text.contains("Retention"))
            .expect("dated claim");
        assert_eq!(dated.section.as_deref(), Some("2.1 Sonuçlar"));
        assert_eq!(dated.severity, "high");
        assert!(!dated.missing_citation);
        let compared = report
            .claims
            .iter()
            .find(|claim| claim.text.contains("daha az"))
            .expect("comparison");
        assert_eq!(compared.severity, "medium");
        assert!(compared.missing_citation);
        assert!(report.noise_filtered >= 1);
    }

    #[test]
    fn accepts_unicode_source_ids() {
        let report = extract_claims("Retention increased by 20% [Ders_Notu_1_VİZE, s. 4].\n");
        assert_eq!(report.referenced, 1);
        assert_eq!(report.claims[0].references[0].source, "Ders_Notu_1_VİZE");
    }

    #[test]
    fn parses_comma_separated_reference_ranges() {
        let report = extract_claims(
            "Bu sentez 3 katmanlıdır ve sosyal güvenlik kamusal ayağıdır [is-hukuku, s. 1–3, 93–95].\n",
        );
        let refs = &report.claims[0].references;
        assert_eq!(refs.len(), 2, "{refs:?}");
        assert_eq!(refs[0].page, 1);
        assert_eq!(refs[0].end_page, Some(3));
        assert_eq!(refs[1].page, 93);
        assert_eq!(refs[1].end_page, Some(95));
    }

    #[test]
    fn recall_questions_are_not_claims() {
        let report = extract_claims(
            "::: recall\nWhat changed by 20% after one week? [SRC1, s. 4]\n:::\n\n::: answer\nRetention increased by 20% after one week [SRC1, s. 4].\n:::\n",
        );
        assert_eq!(report.total, 1);
        assert!(report.claims[0].text.contains("Retention"));
    }

    #[test]
    fn markdown_report_shows_the_cited_page_or_a_missing_marker() {
        let report = extract_claims(
            "X increased by 20% after the intervention [SRC1, s. 4-5].\nRetention fell by 3% in the comparison group.\n",
        );
        let path = std::env::temp_dir().join(format!("folisift-claims-{}.md", std::process::id()));
        report.write_markdown(&path).expect("report");
        let text = std::fs::read_to_string(&path).expect("read report");
        let _ = std::fs::remove_file(path);
        assert!(text.contains("SRC1 s. 4-5"), "{text}");
        assert!(text.contains("**missing**"), "{text}");
    }

    #[test]
    fn citations_and_list_markers_are_removed_before_classification() {
        let report = extract_claims(
            "- [SRC1, s. 4]\n1. [SRC1, s. 5]\n- Örneklem grubu 20% büyüdü [SRC1, s. 6]\n1) 2024 sonrası ölçüm 3 kez yapıldı [SRC1, s. 7].\n",
        );
        assert_eq!(report.total, 2);
        assert_eq!(report.direct_referenced, 2);
        assert_eq!(report.inherited_referenced, 0);
        assert_eq!(report.claims[0].text, "Örneklem grubu 20% büyüdü");
        assert_eq!(report.claims[1].text, "2024 sonrası ölçüm 3 kez yapıldı.");
        assert!(
            report
                .claims
                .iter()
                .all(|claim| claim.kind == "number/date")
        );
        assert!(
            report
                .claims
                .iter()
                .all(|claim| !claim.text.contains("SRC1") && !claim.text.contains("s. "))
        );
    }

    #[test]
    fn list_citations_inherit_with_direct_override_and_provenance() {
        let report = extract_claims(concat!(
            "Sonuçlar [SRC1, s. 4-5]:\n",
            "\n",
            "- Örneklem 20% büyüdü.\n",
            "- Katılımcılar daha az hata yaptı.\n",
            "- Bu değişim 3 gün sonra görüldü [SRC2, s. 9].\n",
            "- Ölçüm 4 kez tekrarlandı.\n",
        ));
        assert_eq!(report.total, 4);
        assert_eq!(report.referenced, 4);
        assert_eq!(report.direct_referenced, 1);
        assert_eq!(report.inherited_referenced, 3);
        assert_eq!(report.unreferenced, 0);
        assert_eq!(report.claims[0].references[0].source, "SRC1");
        assert_eq!(report.claims[0].references[0].end_page, Some(5));
        assert_eq!(
            report.claims[0].citation_origin,
            Some(CitationOrigin::Inherited)
        );
        assert_eq!(report.claims[0].inherited_from_line, Some(1));
        assert_eq!(report.claims[1].inherited_from_line, Some(1));
        assert_eq!(
            report.claims[2].citation_origin,
            Some(CitationOrigin::Direct)
        );
        assert_eq!(report.claims[2].inherited_from_line, None);
        assert_eq!(report.claims[2].references[0].source, "SRC2");
        assert_eq!(report.claims[3].references[0].source, "SRC2");
        assert_eq!(report.claims[3].inherited_from_line, Some(5));

        let value = serde_json::to_value(&report).expect("serialize report");
        assert_eq!(value["direct_referenced"], 1);
        assert_eq!(value["inherited_referenced"], 3);
        assert_eq!(value["claims"][0]["citation_origin"], "inherited");
        assert_eq!(value["claims"][2]["citation_origin"], "direct");
        assert!(value["claims"][2]["inherited_from_line"].is_null());
    }

    #[test]
    fn list_scope_survives_blank_lines_and_fences_but_resets_at_new_blocks() {
        let report = extract_claims(concat!(
            "Bir liste [SRC1, s. 1]:\n",
            "- İlk ölçüm 20% arttı.\n",
            "\n",
            "```text\n",
            "örnek kod\n",
            "```\n",
            "- İkinci ölçüm 30% arttı.\n",
            "\n",
            "Yeni paragraf 40% arttı.\n",
            "\n",
            "## Yeni bölüm\n",
            "- Üçüncü ölçüm 50% arttı.\n",
            "\n",
            "::: note\n",
            "- Not satırında 60% arttı.\n",
            ":::\n",
        ));
        assert_eq!(report.total, 5);
        assert_eq!(report.inherited_referenced, 2);
        assert_eq!(report.unreferenced, 3);
        assert_eq!(report.claims[0].inherited_from_line, Some(1));
        assert_eq!(report.claims[1].inherited_from_line, Some(1));
        assert_eq!(report.claims[2].citation_origin, None);
        assert_eq!(report.claims[3].citation_origin, None);
        assert_eq!(report.claims[4].citation_origin, None);
    }

    #[test]
    fn multiline_items_inherit_and_continuation_citations_set_the_next_scope() {
        let report = extract_claims(concat!(
            "Kaynak [SRC1, s. 2]:\n",
            "- İlk ölçüm 20% arttı\n",
            "  ve sonuç doğrulandı.\n",
            "- İkinci ölçüm 30% arttı\n",
            "  [SRC2, s. 8].\n",
            "- Üçüncü ölçüm 40% arttı.\n",
        ));
        assert_eq!(report.total, 3);
        assert_eq!(report.direct_referenced, 1);
        assert_eq!(report.inherited_referenced, 2);
        assert_eq!(report.claims[0].inherited_from_line, Some(1));
        assert_eq!(report.claims[0].references[0].source, "SRC1");
        assert_eq!(report.claims[1].inherited_from_line, None);
        assert_eq!(report.claims[2].inherited_from_line, Some(5));
        assert_eq!(report.claims[2].references[0].source, "SRC2");
    }
}
