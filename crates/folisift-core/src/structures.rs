//! Built-in structure packs.
//!
//! A structure pack is a small list of required section headings. The engine
//! validates that a guide using the structure contains each required heading;
//! it does not rewrite or reorder the author's content.

use std::collections::HashMap;

use serde::Deserialize;

const IMRAD: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../structures/imrad.json"
));
const IRAC: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../structures/irac.json"
));
const SOAP: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../structures/soap.json"
));
const FORMULA: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../structures/formula-sheet.json"
));
const LITERATURE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../structures/literature-matrix.json"
));
const LECTURE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../structures/lecture-notes.json"
));
const BRIEF: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../structures/executive-brief.json"
));
const REVISION: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../structures/revision-sheet.json"
));
const ORGANISER: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../structures/knowledge-organiser.json"
));
const WORKBOOK: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../structures/workbook.json"
));
const CONCEPT_SUMMARY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../structures/concept-summary.json"
));
const REPORT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../structures/report.json"
));

#[derive(Debug, Clone, Deserialize)]
pub struct StructurePack {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Section {
    pub id: String,
    pub tr: String,
    pub en: String,
    #[serde(default)]
    pub hint: Option<String>,
    /// Optional sections are scaffolded but not required by the structure gate.
    #[serde(default = "default_required")]
    pub required: bool,
    /// Expected Markdown heading level: 2 for `##`, 3 for `###`.
    #[serde(default = "default_level")]
    pub level: u8,
}

fn default_level() -> u8 {
    2
}

fn default_required() -> bool {
    true
}

pub fn packs() -> Vec<StructurePack> {
    [
        IMRAD,
        IRAC,
        SOAP,
        FORMULA,
        LITERATURE,
        LECTURE,
        BRIEF,
        REVISION,
        ORGANISER,
        WORKBOOK,
        CONCEPT_SUMMARY,
        REPORT,
    ]
    .iter()
    .map(|text| serde_json::from_str(text).expect("built-in structure pack must be valid JSON"))
    .collect()
}

pub fn get(id: &str) -> Option<StructurePack> {
    packs().into_iter().find(|pack| pack.id == id)
}

/// Check that every required heading exists in the Markdown.
///
/// `a-g` has no structure pack and therefore no required headings; the audit
/// section is a separate, always-on gate.
pub fn validate(id: &str, language: &str, markdown: &str) -> Result<(), String> {
    if id == "a-g" {
        return Ok(());
    }
    let Some(pack) = get(id) else {
        return Err(format!(
            "unknown structure {id:?}; use a-g or a built-in pack"
        ));
    };
    let headings = headings(markdown);
    let mut problems = Vec::new();
    for section in &pack.sections {
        if !section.required {
            continue;
        }
        let label = if language == "en" {
            &section.en
        } else {
            &section.tr
        };
        let label_text = label.clone();
        let label = normalize(label);
        let matching = headings
            .iter()
            .filter(|(_, _, heading)| heading.contains(&label))
            .collect::<Vec<_>>();
        if matching
            .iter()
            .any(|(_, level, _)| usize::from(*level) == usize::from(section.level))
        {
            continue;
        }
        if let Some((line, level, _)) = matching.first() {
            problems.push(format!(
                "{label_text} is at level {level} on line {line}; expected level {} ({})",
                section.level,
                "#".repeat(usize::from(section.level))
            ));
        } else {
            problems.push(format!(
                "{label_text} is missing; expected level {} ({})",
                section.level,
                "#".repeat(usize::from(section.level))
            ));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "structure {:?} validation failed: {}",
            pack.id,
            problems.join("; ")
        ))
    }
}

/// Required headings for a new guide skeleton.
pub fn scaffold_sections(id: &str, language: &str) -> Vec<(String, String, u8)> {
    let Some(pack) = get(id) else {
        return Vec::new();
    };
    pack.sections
        .iter()
        .map(|section| {
            let title = if language == "en" {
                section.en.clone()
            } else {
                section.tr.clone()
            };
            let hint = section
                .hint
                .clone()
                .unwrap_or_else(|| "Kaynak içeriği buraya gelecek.".to_string());
            (title, hint, section.level)
        })
        .collect()
}

fn headings(markdown: &str) -> Vec<(usize, u8, String)> {
    let mut out = Vec::new();
    let mut fenced = false;
    for (index, line) in markdown.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced || !trimmed.starts_with('#') {
            continue;
        }
        let level = trimmed
            .chars()
            .take_while(|character| *character == '#')
            .count();
        if !(2..=3).contains(&level) {
            continue;
        }
        let text = trimmed.trim_start_matches('#').trim();
        let text = text
            .split_once(' ')
            .filter(|(prefix, _)| {
                prefix.chars().any(|character| character.is_ascii_digit())
                    && prefix
                        .chars()
                        .all(|character| character.is_ascii_alphanumeric() || character == '.')
            })
            .map_or(text, |(_, rest)| rest);
        out.push((index + 1, level as u8, normalize(text)));
    }
    out
}

/// Lowercase, strip Turkish dotted/dotless i differences and punctuation so
/// `1. Giriş`, `GİRİŞ` and `Giris` compare equal.
fn normalize(text: &str) -> String {
    text.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(|character| match character {
            'İ' | 'I' | 'ı' => "i".chars().collect::<Vec<_>>(),
            '\u{0307}' => Vec::new(),
            other => other.to_lowercase().collect::<Vec<_>>(),
        })
        .collect()
}

/// Map structure ids to their required section counts, used by docs and tests.
pub fn summary() -> HashMap<String, usize> {
    packs()
        .into_iter()
        .map(|pack| {
            let required = pack
                .sections
                .iter()
                .filter(|section| section.required)
                .count();
            (pack.id, required)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_structures_fail_instead_of_disabling_the_gate() {
        assert!(validate("not-a-pack", "en", "## Anything").is_err());
        assert!(validate("a-g", "en", "").is_ok());
    }

    #[test]
    fn nested_headings_do_not_satisfy_a_structure() {
        let markdown = "### Introduction\n\n### Methods\n\n### Results\n\n### Discussion\n";
        assert!(validate("imrad", "en", markdown).is_err());
        let markdown = "## Introduction\n\n## Methods\n\n## Results\n\n## Discussion\n";
        assert!(validate("imrad", "en", markdown).is_ok());
    }

    #[test]
    fn irac_uses_level_three_sections() {
        let markdown = "## Dava 1\n\n### Sorun\n\n### Kural\n\n### Uygulama\n\n### Sonuç\n";
        assert!(validate("irac", "tr", markdown).is_ok());
        let error = validate("irac", "tr", "## Dava 1\n\n## Sorun\n").expect_err("level");
        assert!(error.contains("expected level 3"), "{error}");
        assert!(error.contains("line 3"), "{error}");
    }

    #[test]
    fn every_pack_has_unique_section_ids() {
        for pack in packs() {
            let mut ids = pack
                .sections
                .iter()
                .map(|section| section.id.as_str())
                .collect::<Vec<_>>();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), pack.sections.len(), "{}", pack.id);
        }
    }

    #[test]
    fn imrad_requires_each_section() {
        let error = validate("imrad", "en", "## Introduction\n\nText.\n").expect_err("missing");
        assert!(error.contains("Methods"));
        let complete = "## Introduction\n\n## Methods\n\n## Results\n\n## Discussion\n";
        assert!(validate("imrad", "en", complete).is_ok());
    }

    #[test]
    fn turkish_titles_ignore_case_and_diacritics() {
        let complete = "## GİRİŞ\n\n## YÖNTEM\n\n## BULGULAR\n\n## TARTIŞMA\n";
        assert!(validate("imrad", "tr", complete).is_ok());
    }

    #[test]
    fn revision_sheet_allows_optional_worked_examples() {
        let complete = "## Kapsam ve harita\n\n## Bilmen gerekenler\n\n## Karşılaştırma\n\n## Sınav tuzakları\n\n## Hatırlama\n\n## Tek sayfa sentez\n\n## Tekrar planı\n";
        assert!(validate("revision-sheet", "tr", complete).is_ok());
        let missing = "## Kapsam ve harita\n\n## Bilmen gerekenler\n";
        let error = validate("revision-sheet", "tr", missing).expect_err("missing");
        assert!(error.contains("Karşılaştırma"), "{error}");
    }

    #[test]
    fn knowledge_organiser_allows_optional_timeline() {
        let complete = "## Büyük sorular\n\n## Anahtar sözcükler\n\n## Harita veya şema\n\n## Kritik ayrımlar\n";
        assert!(validate("knowledge-organiser", "tr", complete).is_ok());
    }

    #[test]
    fn a_g_has_no_extra_required_sections() {
        assert!(validate("a-g", "tr", "# Anything\n").is_ok());
    }
}
