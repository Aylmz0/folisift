//! Source-scope coverage for revision sheets and knowledge organisers.
//!
//! These genres are selective by design, so they do not use the A–G heading
//! gate. They declare a page scope in frontmatter. Two modes exist:
//!
//! - `page-citations` (the legacy default) requires every page in the declared
//!   scope to be cited with `[PD2, s. 26–29]` style references;
//! - `declaration` treats the scope as an intent. Uncited pages inside a valid
//!   scope are evidence, not failure, but the scope itself must be valid and
//!   each scoped source needs at least one body citation.
//!
//! Both modes reject malformed syntax, unknown sources/sections, out-of-range
//! entries, overlapping scopes and out-of-scope body references. Declaration
//! mode never claims full page coverage.

use serde::Deserialize;

use folisift_core::guide_plan::SourceScopeMode;

use crate::inventory::Inventory;

/// A body citation such as `[PD2, s. 6, 19–20]`; plain `PD2, s. 6` is also
/// accepted. The page list is captured so multi-page citations are evidence for
/// every listed page.
static PAGE_REF_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(
        r"(?i)(?:\[)?(?<source>[\p{L}\p{N}_.-]+)\s*,\s*(?:s|p)\.\s*(?<pages>\d+(?:\s*[–-]\s*\d+)?(?:\s*,\s*\d+(?:\s*[–-]\s*\d+)?)*)(?:\])?",
    )
    .expect("valid page reference regex")
});

#[derive(Debug, Deserialize)]
struct ScopeFrontmatter {
    #[serde(default)]
    source_scope: Option<String>,
    #[serde(default)]
    source_scope_mode: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RevisionCoverageReport {
    pub scope: Option<String>,
    /// `declaration`, `page-citations` or `null` when missing (legacy strict).
    pub source_scope_mode: Option<String>,
    /// Scope syntax, sources, sections, ranges, overlaps, out-of-scope
    /// references and non-zero citations all hold. Independent of page drift.
    pub scope_declaration_passed: bool,
    /// Every page of every declared scope is cited. Declaration mode can pass
    /// while this is false; no full page coverage is claimed in that case.
    pub coverage_passed: bool,
    pub issues: Vec<String>,
    pub passed: bool,
}

impl RevisionCoverageReport {
    pub fn write_markdown(&self, path: &std::path::Path) -> crate::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| crate::error::io(parent, error))?;
        }
        let mut out = String::from("# Revision source coverage\n\n");
        if let Some(scope) = &self.scope {
            out.push_str(&format!("Scope: `{scope}`\n\n"));
        }
        if let Some(mode) = &self.source_scope_mode {
            out.push_str(&format!("Mode: `{mode}`\n\n"));
        }
        out.push_str(&format!(
            "Result: **{}**\n\n",
            if self.passed { "PASS" } else { "FAIL" }
        ));
        if self.source_scope_mode.as_deref() == Some("declaration") {
            if self.coverage_passed {
                out.push_str("Scope declaration passed; every scoped page is cited.\n");
            } else {
                out.push_str("Scope declaration passed; full page coverage is not claimed.\n");
            }
        } else if self.issues.is_empty() {
            out.push_str("Every page in the declared scope is cited.\n");
        }
        for issue in &self.issues {
            out.push_str(&format!("- {issue}\n"));
        }
        std::fs::write(path, out).map_err(|error| crate::error::io(path, error))
    }
}

#[derive(Debug, Clone)]
enum ScopeSelector {
    Pages { start: usize, end: usize },
    Section(String),
}

#[derive(Debug, Clone)]
struct Scope {
    source: String,
    selector: ScopeSelector,
}

pub fn revision_coverage_report(inventory: &Inventory, markdown: &str) -> RevisionCoverageReport {
    let frontmatter = frontmatter(markdown);
    let scope = frontmatter
        .as_ref()
        .and_then(|value| value.source_scope.clone());
    let mode_value = frontmatter
        .as_ref()
        .and_then(|value| value.source_scope_mode.as_deref());
    let mode = parse_mode(mode_value);
    let (scope_issues, missing_issues, coverage_passed) = scope_evaluation(inventory, markdown);
    let mut issues = scope_issues.clone();
    if mode == SourceScopeMode::PageCitations {
        issues.extend(missing_issues);
    }
    issues.sort();
    issues.dedup();
    RevisionCoverageReport {
        scope,
        source_scope_mode: mode_value.map(|_| mode_name(mode).to_string()),
        scope_declaration_passed: scope_issues.is_empty(),
        coverage_passed,
        passed: issues.is_empty(),
        issues,
    }
}

/// Strict page-citation issues for the legacy API. The mode in frontmatter is
/// honoured: a declaration guide does not fail for uncited pages.
pub fn revision_coverage_issues(inventory: &Inventory, markdown: &str) -> Vec<String> {
    revision_coverage_report(inventory, markdown).issues
}

fn mode_name(mode: SourceScopeMode) -> &'static str {
    match mode {
        SourceScopeMode::Declaration => "declaration",
        SourceScopeMode::PageCitations => "page-citations",
    }
}

/// Missing mode keeps the strict legacy behavior; `guide_status` reports the
/// migration hint for guides without an explicit mode.
fn parse_mode(value: Option<&str>) -> SourceScopeMode {
    match value {
        Some("declaration") => SourceScopeMode::Declaration,
        _ => SourceScopeMode::PageCitations,
    }
}

#[derive(Debug, Clone)]
struct ResolvedScope {
    source: String,
    start: usize,
    end: usize,
}

#[derive(Debug, Clone, Copy)]
struct Citation {
    start: usize,
    end: usize,
    in_scope: bool,
}

/// Scope syntax, source/section identity, ranges, overlaps, out-of-scope
/// references and the zero-citation rule. Uncited pages are not evaluated here.
fn scope_evaluation(inventory: &Inventory, markdown: &str) -> (Vec<String>, Vec<String>, bool) {
    let mut issues = Vec::new();
    let Some(scope_text) = frontmatter(markdown).and_then(|value| value.source_scope) else {
        return (
            vec![
                "revision/organiser frontmatter must declare source_scope, e.g. \"PD2:26-29\""
                    .to_string(),
            ],
            Vec::new(),
            false,
        );
    };
    let scopes = match parse_scopes(&scope_text) {
        Ok(scopes) => scopes,
        Err(error) => return (vec![error], Vec::new(), false),
    };
    let mut known = Vec::new();
    for source in &inventory.sources {
        known.push((
            source.filename.trim_end_matches(".pdf").to_string(),
            source.pages,
            &source.headings,
        ));
    }
    let mut resolved = Vec::new();
    for scope in &scopes {
        let Some((_, pages, headings)) = known.iter().find(|(id, _, _)| id == &scope.source) else {
            issues.push(format!(
                "source_scope references unknown source {:?}",
                scope.source
            ));
            continue;
        };
        let (start, end) = match &scope.selector {
            ScopeSelector::Pages { start, end } => (*start, *end),
            ScopeSelector::Section(section) => match resolve_section(*pages, headings, section) {
                Some(range) => range,
                None => {
                    issues.push(format!(
                        "source_scope section {section:?} was not found in source {:?}",
                        scope.source
                    ));
                    continue;
                }
            },
        };
        if start == 0 || end < start || end > *pages {
            issues.push(format!(
                "source_scope {}:{}-{} is outside the source page range 1-{pages}",
                scope.source, start, end
            ));
            continue;
        }
        resolved.push(ResolvedScope {
            source: scope.source.clone(),
            start,
            end,
        });
    }

    // Overlaps are never silently merged; report each conflicting pair once.
    for (index, left) in resolved.iter().enumerate() {
        for right in resolved.iter().skip(index + 1) {
            if left.source == right.source && left.start <= right.end && right.start <= left.end {
                issues.push(format!(
                    "overlapping source_scope entries for {}:{}-{} and {}:{}-{}",
                    left.source, left.start, left.end, right.source, right.start, right.end
                ));
            }
        }
    }

    let mut citations = std::collections::BTreeMap::<String, Vec<Citation>>::new();
    for (source, start, end) in body_citations(markdown) {
        let declared = resolved
            .iter()
            .filter(|scope| scope.source == source)
            .collect::<Vec<_>>();
        if declared.is_empty() {
            if known.iter().any(|(id, _, _)| id == &source) {
                issues.push(format!(
                    "reference {source}:{start}-{end} has no source_scope entry"
                ));
            } else {
                issues.push(format!(
                    "body reference references unknown source {source:?}"
                ));
            }
            citations.entry(source).or_default().push(Citation {
                start,
                end,
                in_scope: false,
            });
            continue;
        }
        let in_scope = declared
            .iter()
            .any(|scope| start >= scope.start && end <= scope.end && start <= end);
        if !in_scope {
            let ranges = declared
                .iter()
                .map(|scope| format!("{}:{}:{}", scope.source, scope.start, scope.end))
                .collect::<Vec<_>>()
                .join(", ");
            issues.push(format!(
                "reference {source}:{start}-{end} falls outside source_scope {ranges}"
            ));
        }
        citations.entry(source).or_default().push(Citation {
            start,
            end,
            in_scope,
        });
    }

    for scope in &resolved {
        let has_citation = citations
            .get(&scope.source)
            .is_some_and(|rows| rows.iter().any(|citation| citation.in_scope));
        if !has_citation {
            issues.push(format!(
                "no page references for scoped source {}",
                scope.source
            ));
        }
    }

    let mut coverage_passed = true;
    let mut missing_issues = Vec::new();
    for scope in &resolved {
        let mut cited = vec![false; scope.end - scope.start + 1];
        for citation in citations
            .get(&scope.source)
            .into_iter()
            .flatten()
            .filter(|citation| citation.in_scope)
        {
            for page in citation.start..=citation.end.min(scope.end) {
                if page >= scope.start {
                    cited[page - scope.start] = true;
                }
            }
        }
        let missing = cited
            .iter()
            .enumerate()
            .filter_map(|(index, seen)| (!seen).then_some(scope.start + index))
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            coverage_passed = false;
            missing_issues.push(format!(
                "source_scope {}:{}-{} has uncited pages: {missing:?}",
                scope.source, scope.start, scope.end
            ));
        }
    }
    (issues, missing_issues, coverage_passed)
}

/// Parse body citation tokens, including lists such as `[PD2, s. 6, 19–20]`.
fn body_citations(markdown: &str) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    let mut fenced = false;
    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        for capture in PAGE_REF_RE.captures_iter(line) {
            let source = capture["source"].trim().to_string();
            for token in capture["pages"].split(',') {
                let token = token.trim();
                let (start, end) = match token.split_once(['–', '-']) {
                    Some((start, end)) => (start.trim(), end.trim()),
                    None => (token, token),
                };
                let (Ok(start), Ok(end)) = (start.parse::<usize>(), end.parse::<usize>()) else {
                    continue;
                };
                if start > 0 && end >= start {
                    out.push((source.clone(), start, end));
                }
            }
        }
    }
    out
}

fn resolve_section(
    pages: usize,
    headings: &[crate::inventory::Heading],
    section: &str,
) -> Option<(usize, usize)> {
    let section = section.trim().trim_end_matches('.');
    if section.is_empty() {
        return None;
    }
    let mut ordered = headings
        .iter()
        .filter_map(|heading| {
            let number = heading_number(&heading.heading)?;
            Some((heading.page, number))
        })
        .collect::<Vec<_>>();
    ordered.sort_by_key(|(page, _)| *page);
    let start = ordered
        .iter()
        .find(|(_, number)| *number == section)
        .map(|(page, _)| *page)?;
    let end = ordered
        .iter()
        .filter(|(page, number)| {
            *page > start && *number != section && !number.starts_with(&format!("{section}."))
        })
        .map(|(page, _)| page.saturating_sub(1))
        .min()
        .unwrap_or(pages);
    Some((start, end))
}

fn heading_number(heading: &str) -> Option<&str> {
    let first = heading.split_whitespace().next()?.trim_end_matches('.');
    (!first.is_empty()
        && first
            .chars()
            .all(|character| character.is_ascii_digit() || character == '.'))
    .then_some(first)
}

fn frontmatter(markdown: &str) -> Option<ScopeFrontmatter> {
    let rest = markdown.strip_prefix("---\n")?;
    let (yaml, _) = rest.split_once("\n---\n")?;
    serde_yaml::from_str(yaml).ok()
}

fn parse_scopes(value: &str) -> Result<Vec<Scope>, String> {
    let mut scopes = Vec::new();
    for part in value.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Some((source, range)) = part.split_once(':') else {
            return Err(format!(
                "invalid source_scope entry {part:?}; use SOURCE:START-END or SOURCE:section:NUMBER"
            ));
        };
        let selector = if let Some(section) = range.trim().strip_prefix("section:") {
            let section = section.trim();
            if section.is_empty() {
                return Err(format!("empty source_scope section in {part:?}"));
            }
            ScopeSelector::Section(section.to_string())
        } else {
            let (start, end) = match range.split_once('-') {
                Some((start, end)) => (start, end),
                None => (range, range),
            };
            let start = start
                .trim()
                .parse::<usize>()
                .map_err(|_| format!("invalid source_scope start in {part:?}"))?;
            let end = end
                .trim()
                .parse::<usize>()
                .map_err(|_| format!("invalid source_scope end in {part:?}"))?;
            ScopeSelector::Pages { start, end }
        };
        scopes.push(Scope {
            source: source.trim().to_string(),
            selector,
        });
    }
    if scopes.is_empty() {
        Err("source_scope is empty".to_string())
    } else {
        Ok(scopes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::{Heading, SourceInventory, Totals};

    fn inventory() -> Inventory {
        Inventory {
            generated_at: "now".to_string(),
            low_text_threshold: 120,
            sources: vec![SourceInventory {
                path: "PD2.pdf".to_string(),
                filename: "PD2.pdf".to_string(),
                title: "PD2".to_string(),
                pages: 30,
                chars: 0,
                words: 0,
                low_text_threshold: 120,
                source_digest: None,
                low_text_pages: Vec::new(),
                headings: Vec::new(),
                layout: None,
                sections: Vec::new(),
                page_map: Vec::new(),
            }],
            totals: Totals {
                pages: 30,
                words: 0,
                low_text_pages: 0,
            },
        }
    }

    fn guide(scope: &str, refs: &str) -> String {
        format!("---\ntitle: Test\nsource_scope: \"{scope}\"\n---\n\n{refs}\n")
    }

    fn section_inventory() -> Inventory {
        let mut inventory = inventory();
        inventory.sources[0].pages = 40;
        inventory.sources[0].headings = vec![
            Heading {
                heading: "2.17 Önceki konu".to_string(),
                page: 20,
                level: Some(1),
                block_id: None,
            },
            Heading {
                heading: "2.18 Kapsam konusu".to_string(),
                page: 26,
                level: Some(1),
                block_id: None,
            },
            Heading {
                heading: "2.18.1 Alt konu".to_string(),
                page: 27,
                level: Some(2),
                block_id: None,
            },
            Heading {
                heading: "2.19 Sonraki konu".to_string(),
                page: 30,
                level: Some(1),
                block_id: None,
            },
            Heading {
                heading: "2.20 Son konu".to_string(),
                page: 35,
                level: Some(1),
                block_id: None,
            },
        ];
        inventory
    }

    #[test]
    fn accepts_a_section_scope() {
        let markdown = guide("PD2:section:2.18", "A [PD2, s. 26–29].");
        assert!(
            revision_coverage_issues(&section_inventory(), &markdown).is_empty(),
            "{:?}",
            revision_coverage_issues(&section_inventory(), &markdown)
        );
    }

    #[test]
    fn rejects_uncited_pages_in_a_section_scope() {
        let markdown = guide("PD2:section:2.18", "Only [PD2, s. 26].");
        let issues = revision_coverage_issues(&section_inventory(), &markdown);
        assert!(
            issues.iter().any(|issue| issue.contains("uncited pages")),
            "{issues:?}"
        );
    }

    #[test]
    fn rejects_an_unknown_section_scope() {
        let markdown = guide("PD2:section:9.99", "[PD2, s. 26].");
        let issues = revision_coverage_issues(&section_inventory(), &markdown);
        assert!(
            issues.iter().any(|issue| issue.contains("was not found")),
            "{issues:?}"
        );
    }

    #[test]
    fn section_scope_extends_to_the_source_end() {
        let markdown = guide("PD2:section:2.20", "[PD2, s. 35–40].");
        assert!(
            revision_coverage_issues(&section_inventory(), &markdown).is_empty(),
            "{:?}",
            revision_coverage_issues(&section_inventory(), &markdown)
        );
    }

    #[test]
    fn accepts_a_fully_cited_scope() {
        let markdown = guide("PD2:26-29", "A [PD2, s. 26–29] and B [PD2, s. 27].");
        assert!(revision_coverage_issues(&inventory(), &markdown).is_empty());
    }

    #[test]
    fn accepts_plain_scope_references() {
        let markdown = guide("PD2:26-29", "Aralık: PD2, s. 26–29.");
        assert!(
            revision_coverage_issues(&inventory(), &markdown).is_empty(),
            "{:?}",
            revision_coverage_issues(&inventory(), &markdown)
        );
    }

    #[test]
    fn accepts_a_single_page_scope() {
        let markdown = guide("PD2:26", "Only [PD2, s. 26].");
        assert!(revision_coverage_issues(&inventory(), &markdown).is_empty());
    }

    #[test]
    fn rejects_a_missing_scope_and_uncited_pages() {
        let markdown = "---\ntitle: Test\n---\n\nA [PD2, s. 26].\n";
        assert!(!revision_coverage_issues(&inventory(), markdown).is_empty());
        let markdown = guide("PD2:26-29", "Only [PD2, s. 26].");
        let issues = revision_coverage_issues(&inventory(), &markdown);
        assert!(
            issues.iter().any(|issue| issue.contains("uncited pages")),
            "{issues:?}"
        );
    }

    #[test]
    fn accepts_unicode_source_ids() {
        let mut inventory = inventory();
        inventory.sources[0].filename = "Ders_Notu_1_VİZE.pdf".to_string();
        let markdown = guide("Ders_Notu_1_VİZE:1-2", "A [Ders_Notu_1_VİZE, s. 1-2].");
        assert!(
            revision_coverage_issues(&inventory, &markdown).is_empty(),
            "{:?}",
            revision_coverage_issues(&inventory, &markdown)
        );
    }

    #[test]
    fn rejects_out_of_scope_and_unknown_sources() {
        let markdown = guide("PD2:26-29", "[PD2, s. 31] [PD0, s. 1]");
        let issues = revision_coverage_issues(&inventory(), &markdown);
        assert!(
            issues
                .iter()
                .any(|issue| issue.contains("falls outside source_scope"))
        );
        assert!(issues.iter().any(|issue| issue.contains("unknown source")));
        let markdown = guide("PD0:1-2", "[PD0, s. 1–2]");
        let issues = revision_coverage_issues(&inventory(), &markdown);
        assert!(issues.iter().any(|issue| issue.contains("unknown source")));
    }

    fn declaration_guide(scope: &str, refs: &str) -> String {
        format!(
            "---\ntitle: Test\nsource_scope: \"{scope}\"\nsource_scope_mode: declaration\n---\n\n{refs}\n"
        )
    }

    #[test]
    fn declaration_accepts_uncited_pages_but_not_zero_citations() {
        let markdown = declaration_guide("PD2:26-29", "Only [PD2, s. 26].");
        let report = revision_coverage_report(&inventory(), &markdown);
        assert!(report.passed, "{report:?}");
        assert!(report.scope_declaration_passed, "{report:?}");
        assert!(!report.coverage_passed, "{report:?}");
        assert_eq!(report.source_scope_mode.as_deref(), Some("declaration"));

        let markdown = declaration_guide("PD2:26-29", "No citations here.");
        let report = revision_coverage_report(&inventory(), &markdown);
        assert!(!report.passed, "{report:?}");
        assert!(!report.scope_declaration_passed, "{report:?}");
        assert!(
            report
                .issues
                .iter()
                .any(|issue| issue.contains("no page references")),
            "{report:?}"
        );
    }

    #[test]
    fn declaration_never_claims_full_page_coverage() {
        let markdown = declaration_guide("PD2:26-29", "Only [PD2, s. 26].");
        let report = revision_coverage_report(&inventory(), &markdown);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("coverage.md");
        report.write_markdown(&path).expect("write");
        let rendered = std::fs::read_to_string(path).expect("read");
        assert!(rendered.contains("full page coverage is not claimed"));
        assert!(!rendered.contains("Every page in the declared scope is cited"));
    }

    #[test]
    fn page_citations_mode_missing_mode_stays_strict() {
        let markdown = guide("PD2:26-29", "Only [PD2, s. 26].");
        let report = revision_coverage_report(&inventory(), &markdown);
        assert!(!report.passed, "{report:?}");
        assert!(!report.coverage_passed, "{report:?}");
        assert_eq!(report.source_scope_mode, None);
        assert!(
            report
                .issues
                .iter()
                .any(|issue| issue.contains("uncited pages"))
        );
    }

    #[test]
    fn overlapping_scopes_are_rejected() {
        let markdown = guide("PD2:26-29, PD2:28-30", "[PD2, s. 26–30].");
        let report = revision_coverage_report(&inventory(), &markdown);
        assert!(!report.passed, "{report:?}");
        assert!(
            report
                .issues
                .iter()
                .any(|issue| issue.contains("overlapping source_scope")),
            "{report:?}"
        );
    }

    #[test]
    fn body_citation_lists_mark_every_listed_page() {
        let markdown = guide("PD2:26, PD2:28-29", "Bkz. [PD2, s. 26, 28–29].");
        let report = revision_coverage_report(&inventory(), &markdown);
        assert!(report.passed, "{report:?}");
        assert!(report.coverage_passed, "{report:?}");
    }

    #[test]
    fn a_citation_without_any_scope_entry_fails() {
        let markdown =
            "---\ntitle: Test\nsource_scope: \"PD2:26-29\"\n---\n\n[PD2, s. 26] [PD0, s. 1].\n";
        let mut inventory = inventory();
        inventory.sources.push(crate::inventory::SourceInventory {
            path: "PD0.pdf".to_string(),
            filename: "PD0.pdf".to_string(),
            title: "PD0".to_string(),
            pages: 10,
            chars: 0,
            words: 0,
            low_text_threshold: 120,
            source_digest: None,
            low_text_pages: Vec::new(),
            headings: Vec::new(),
            layout: None,
            sections: Vec::new(),
            page_map: Vec::new(),
        });
        let report = revision_coverage_report(&inventory, markdown);
        assert!(!report.passed, "{report:?}");
        assert!(
            report
                .issues
                .iter()
                .any(|issue| issue.contains("has no source_scope entry")),
            "{report:?}"
        );
    }
}
