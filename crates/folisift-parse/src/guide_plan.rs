//! Build the derived [`GuidePlan`] from source evidence and guide content.

use std::collections::BTreeMap;
use std::path::Path;

use folisift_core::guide_plan::{
    GuidePlan, HeadingConfidence, PageRange, PageRef, PlanHeadingEvidence, PlanSection,
    PlannedHeading, SectionPlacement, SourceScopeMode, SourceUnit, TodoItem,
};

use crate::{Inventory, Result};

const SELECTIVE_STRUCTURES: &[&str] = &[
    "revision-sheet",
    "knowledge-organiser",
    "lecture-notes",
    "workbook",
    "formula-sheet",
    "concept-summary",
];

/// Strict mode requires at least one page citation in the guide body.
pub fn validate_source_scope(
    markdown: &str,
    mode: Option<SourceScopeMode>,
) -> std::result::Result<(), String> {
    let scope = frontmatter_value(markdown, "source_scope");
    if let Some(scope) = scope
        && scope.contains(';')
    {
        return Err(
            "source_scope entries must be comma-separated, not semicolon-separated".to_string(),
        );
    }
    if mode == Some(SourceScopeMode::PageCitations) {
        let body = markdown.split("---").nth(2).unwrap_or(markdown);
        let citations = body
            .match_indices('[')
            .filter(|(index, _)| body[*index..].contains("s."))
            .count();
        if citations == 0 {
            return Err(
                "source_scope_mode=page-citations requires at least one page citation".to_string(),
            );
        }
    }
    Ok(())
}

pub fn frontmatter_value(markdown: &str, key: &str) -> Option<String> {
    let mut frontmatter = markdown.split("---");
    let body = frontmatter.next()?;
    if !body.trim().is_empty() {
        return None;
    }
    frontmatter.next()?.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        if name.trim() == key {
            Some(value.trim().trim_matches(['"', '\'']).to_string())
        } else {
            None
        }
    })
}

fn parse_scope_mode(markdown: &str) -> Option<SourceScopeMode> {
    match frontmatter_value(markdown, "source_scope_mode").as_deref() {
        Some("declaration") => Some(SourceScopeMode::Declaration),
        Some("page-citations") => Some(SourceScopeMode::PageCitations),
        _ => None,
    }
}

fn directive_title(line: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}=\"");
    let start = line.find(&prefix)? + prefix.len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    let title = rest[..end].trim();
    (!title.is_empty()).then(|| title.to_string())
}

fn normalize_title(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Inventory digest excludes timestamps and includes source digests.
pub fn inventory_digest(inventory: &Inventory) -> String {
    let mut value = serde_json::to_value(inventory).unwrap_or_default();
    if let Some(object) = value.as_object_mut() {
        object.remove("generated_at");
    }
    let canonical = serde_json::to_string(&value).unwrap_or_default();
    blake3::hash(canonical.as_bytes()).to_hex().to_string()
}

pub fn build_guide_plan(
    guide: &str,
    structure: &str,
    inventory: &Inventory,
    content: &str,
    config_path: &Path,
) -> Result<GuidePlan> {
    let source_scope = frontmatter_value(content, "source_scope");
    let source_scope_mode = parse_scope_mode(content);
    if let Err(error) = validate_source_scope(content, source_scope_mode) {
        return Err(crate::Error::Parse {
            path: config_path.to_path_buf(),
            message: error,
        });
    }
    let config_bytes = std::fs::read(config_path).map_err(|source| crate::Error::Parse {
        path: config_path.to_path_buf(),
        message: source.to_string(),
    })?;
    let plan_only = SELECTIVE_STRUCTURES.contains(&structure);
    let mut sources = Vec::new();
    let mut sections = Vec::new();
    let mut todos = Vec::new();
    let mut seen = std::collections::BTreeSet::new();

    for source in &inventory.sources {
        let id = source.filename.trim_end_matches(".pdf").to_string();
        let mut headings = Vec::new();
        for heading in &source.headings {
            let title = heading.heading.trim();
            if title.is_empty() {
                continue;
            }
            let number = heading
                .heading
                .split_whitespace()
                .next()
                .filter(|token| {
                    token
                        .chars()
                        .next()
                        .is_some_and(|value| value.is_ascii_digit())
                })
                .map(|token| token.trim_end_matches('.').to_string());
            let key = (
                id.clone(),
                number.clone(),
                heading.page,
                normalize_title(title),
            );
            if !seen.insert(key) {
                continue;
            }
            headings.push(PlannedHeading {
                number,
                title: title.to_string(),
                page: heading.page,
                level: if heading
                    .heading
                    .chars()
                    .next()
                    .is_some_and(|value| value.is_ascii_digit())
                {
                    2
                } else {
                    3
                },
                evidence: PlanHeadingEvidence::Heading,
                block_id: None,
                confidence: HeadingConfidence::High,
            });
        }
        if headings.is_empty() {
            let section_id = format!("todo-{id}-intro");
            todos.push(TodoItem {
                id: section_id.clone(),
                section_id: section_id.clone(),
                source: Some(id.clone()),
                page: Some(1),
                reason: "source has no usable headings".to_string(),
            });
        }
        let pages = PageRange {
            start: source
                .headings
                .iter()
                .map(|item| item.page)
                .min()
                .unwrap_or(1),
            end: source
                .page_map
                .iter()
                .map(|item| item.page)
                .max()
                .unwrap_or_else(|| source.pages.max(1)),
        };
        for planned in &headings {
            let section_id = format!("{}-{}", id, normalize_title(&planned.title));
            sections.push(PlanSection {
                id: section_id.clone(),
                title: planned.title.clone(),
                level: planned.level,
                placement: if plan_only {
                    SectionPlacement::PlanOnly
                } else {
                    SectionPlacement::Guide
                },
                source: Some(id.clone()),
                source_page_refs: vec![PageRef {
                    source: id.clone(),
                    page: planned.page,
                }],
                required_by: None,
                todo_id: None,
            });
        }
        sources.push(SourceUnit {
            source: id,
            pages,
            headings,
        });
    }

    // Chapter openers are the expected H1/TOC set. Plan consumers only need
    // their titles; the directive itself remains a render concern.
    for line in content.lines() {
        if line.trim_start().starts_with("::: chapter")
            && let Some(title) =
                directive_title(line, "toc").or_else(|| directive_title(line, "title"))
        {
            sections.push(PlanSection {
                id: format!("chapter-{}", normalize_title(&title)),
                title,
                level: 1,
                placement: SectionPlacement::Guide,
                source: None,
                source_page_refs: Vec::new(),
                required_by: Some(structure.to_string()),
                todo_id: None,
            });
        }
    }

    let mut guide_sections = std::collections::BTreeSet::new();
    for line in content.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            let title = title.trim();
            if title.is_empty() || guide_sections.insert(normalize_title(title)) {
                sections.push(PlanSection {
                    id: format!("guide-{}", normalize_title(title)),
                    title: title.to_string(),
                    level: 2,
                    placement: SectionPlacement::Guide,
                    source: None,
                    source_page_refs: Vec::new(),
                    required_by: Some(structure.to_string()),
                    todo_id: None,
                });
            }
        }
    }

    // TODO markers in the guide are part of the plan's work list. They are the
    // sole authority for pending sections and carry no citation semantics.
    let mut todo_ids = std::collections::BTreeSet::new();
    for line in content.lines() {
        let Some(rest) = line
            .trim()
            .strip_prefix("<!-- TODO:")
            .and_then(|value| value.strip_suffix("-->"))
        else {
            continue;
        };
        let mut source = None;
        let mut section = None;
        let mut page = None;
        for token in rest.split_whitespace() {
            if let Some(value) = token.strip_prefix("source=") {
                source = Some(value.trim().to_string());
            } else if let Some(value) = token.strip_prefix("section=") {
                section = Some(value.trim().to_string());
            } else if let Some(value) = token.strip_prefix("page=") {
                page = value.trim().parse::<usize>().ok();
            }
        }
        let section = section.unwrap_or_default();
        let id = format!("todo-{}-{}", source.as_deref().unwrap_or("source"), section);
        if !todo_ids.insert(id.clone()) {
            continue;
        }
        todos.push(TodoItem {
            id,
            section_id: section,
            source,
            page,
            reason: "TODO marker in guide".to_string(),
        });
    }

    let section_map = sections
        .iter()
        .map(|section| (section.id.clone(), section.title.clone()))
        .collect::<BTreeMap<_, _>>();
    for todo in &mut todos {
        todo.section_id = section_map
            .keys()
            .find(|id| id.contains(&todo.id))
            .cloned()
            .unwrap_or_else(|| todo.section_id.clone());
    }

    Ok(GuidePlan {
        schema_version: GuidePlan::SCHEMA_VERSION,
        guide: guide.to_string(),
        structure: structure.to_string(),
        inventory_digest: inventory_digest(inventory),
        content_digest: blake3::hash(content.as_bytes()).to_hex().to_string(),
        config_digest: blake3::hash(&config_bytes).to_hex().to_string(),
        source_scope,
        source_scope_mode,
        sources,
        sections,
        todos,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontmatter_scope_mode_is_explicit() {
        let md = "---\nsource_scope: \"PD0:1-10\"\nsource_scope_mode: declaration\n---\n# Guide\n";
        assert_eq!(
            frontmatter_value(md, "source_scope").as_deref(),
            Some("PD0:1-10")
        );
        assert_eq!(parse_scope_mode(md), Some(SourceScopeMode::Declaration));
    }

    #[test]
    fn page_citations_mode_without_citation_is_rejected() {
        let md = "---\nsource_scope_mode: page-citations\n---\n# Guide\nbody without citation\n";
        let error = validate_source_scope(md, Some(SourceScopeMode::PageCitations))
            .expect_err("must reject");
        assert!(error.contains("page citation"));
    }

    #[test]
    fn semicolon_scope_is_rejected() {
        let md = "---\nsource_scope: \"PD0:1;PD1:2\"\n---\nbody\n";
        assert!(validate_source_scope(md, None).is_err());
    }

    #[test]
    fn chapter_directives_become_level_one_plan_sections() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = dir.path().join("config.json");
        std::fs::write(&config, "{}").expect("write config");
        let markdown = "---\ntitle: Test\n---\n::: chapter title=\"Hazırlık\" toc=\"Bölüm 0 — Hazırlık\"\n:::\n\n## 0.1 Giriş\n\nbody\n";
        let inventory = crate::Inventory {
            generated_at: "now".to_string(),
            low_text_threshold: 120,
            sources: Vec::new(),
            totals: crate::inventory::Totals {
                pages: 0,
                words: 0,
                low_text_pages: 0,
            },
        };
        let plan = build_guide_plan("demo", "a-g", &inventory, markdown, &config).expect("plan");
        let chapter = plan
            .sections
            .iter()
            .find(|section| section.level == 1)
            .expect("chapter section");
        assert_eq!(chapter.title, "Bölüm 0 — Hazırlık");
        assert_eq!(
            chapter.placement,
            folisift_core::guide_plan::SectionPlacement::Guide
        );
    }
}
