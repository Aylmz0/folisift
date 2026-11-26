use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result, io};
use crate::font_program::{
    FontCodeEvidence, FontProgramRecord, NormalizationReport, RawPageText, parse_with_font_programs,
};
use crate::text_normalize::{FONT_MAPPING_CORPUS_VERSION, TEXT_NORMALIZATION_VERSION};

const CACHE_VERSION: &str = env!("CARGO_PKG_VERSION");
const CACHE_SCHEMA_VERSION: u32 = 2;
pub const LITEPARSE_VERSION: &str = "2.17";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageText {
    pub page: usize,
    pub chars: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SourceText {
    pub source: String,
    pub blake3: String,
    pub pages: Vec<PageText>,
    pub text_normalization_version: u32,
    pub font_mapping_version: u32,
    /// Raw adapter text, retained separately from host-facing normalized text.
    pub raw_pages: Vec<RawPageText>,
    pub font_programs: Vec<FontProgramRecord>,
    pub font_code_evidence: Vec<FontCodeEvidence>,
    pub normalization_warnings: Vec<String>,
    pub cache_path: PathBuf,
    pub cache_hit: bool,
}

#[derive(Debug, Clone)]
pub struct SourceCache {
    root: PathBuf,
}

#[derive(Debug, Serialize, Deserialize)]
struct CachedSource {
    schema_version: u32,
    source: String,
    blake3: String,
    text_normalization_version: u32,
    font_mapping_version: u32,
    pages: Vec<PageText>,
    raw_pages: Vec<RawPageText>,
    font_programs: Vec<FontProgramRecord>,
    font_code_evidence: Vec<FontCodeEvidence>,
    normalization_warnings: Vec<String>,
}

impl SourceCache {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Load cached page text or parse and cache it.
    pub async fn load(&self, source: &Path, force: bool) -> Result<SourceText> {
        let bytes = std::fs::read(source).map_err(|error| io(source, error))?;
        let hash = blake3::hash(&bytes).to_hex().to_string();
        let path = self.root.join(cache_key(&hash)).join("source.txt");

        if !force
            && path.is_file()
            && let Ok(text) = std::fs::read_to_string(&path)
            && let Some(cached) = parse_cached(&text)
            && cached.blake3 == hash
        {
            return Ok(SourceText {
                source: source.display().to_string(),
                blake3: hash,
                pages: cached.pages,
                text_normalization_version: cached.text_normalization_version,
                font_mapping_version: cached.font_mapping_version,
                raw_pages: cached.raw_pages,
                font_programs: cached.font_programs,
                font_code_evidence: cached.font_code_evidence,
                normalization_warnings: cached.normalization_warnings,
                cache_path: path,
                cache_hit: true,
            });
        }

        let (pages, report) = parse_pages(source).await?;
        let dir = path.parent().expect("cache path has parent");
        std::fs::create_dir_all(dir).map_err(|error| io(dir, error))?;
        let cached = CachedSource {
            schema_version: CACHE_SCHEMA_VERSION,
            source: source.display().to_string(),
            blake3: hash.clone(),
            text_normalization_version: report.text_normalization_version,
            font_mapping_version: report.font_mapping_version,
            pages: pages.clone(),
            raw_pages: report.raw_pages,
            font_programs: report.font_programs,
            font_code_evidence: report.font_code_evidence,
            normalization_warnings: report.warnings,
        };
        let json = serde_json::to_vec_pretty(&cached).map_err(|error| Error::Parse {
            path: path.clone(),
            message: error.to_string(),
        })?;
        std::fs::write(&path, json).map_err(|error| io(&path, error))?;
        Ok(SourceText {
            source: source.display().to_string(),
            blake3: hash,
            pages,
            text_normalization_version: cached.text_normalization_version,
            font_mapping_version: cached.font_mapping_version,
            raw_pages: cached.raw_pages,
            font_programs: cached.font_programs,
            font_code_evidence: cached.font_code_evidence,
            normalization_warnings: cached.normalization_warnings,
            cache_path: path,
            cache_hit: false,
        })
    }
}

fn cache_key(source_hash: &str) -> String {
    format!(
        "{source_hash}-{CACHE_VERSION}-liteparse{LITEPARSE_VERSION}-text{TEXT_NORMALIZATION_VERSION}-fontmap{FONT_MAPPING_CORPUS_VERSION}-cache{CACHE_SCHEMA_VERSION}"
    )
}

async fn parse_pages(source: &Path) -> Result<(Vec<PageText>, NormalizationReport)> {
    let parser = liteparse::LiteParse::new(liteparse::LiteParseConfig {
        ocr_enabled: false,
        output_format: liteparse::config::OutputFormat::Json,
        extract_text_metadata: true,
        quiet: true,
        max_pages: 10_000,
        ..Default::default()
    });
    let parsed = parse_with_font_programs(&parser, source)?;
    if parsed.result.pages.is_empty() {
        return Err(Error::NoPages {
            path: source.to_path_buf(),
        });
    }
    let pages = parsed
        .result
        .pages
        .iter()
        .map(|page| {
            let text = crate::text::clean_text(&page.text);
            PageText {
                page: page.page_number,
                chars: text
                    .chars()
                    .filter(|character| !character.is_whitespace())
                    .count(),
                text,
            }
        })
        .collect();
    Ok((pages, parsed.report))
}

fn parse_cached(text: &str) -> Option<CachedSource> {
    let cached: CachedSource = serde_json::from_str(text).ok()?;
    if cached.schema_version != CACHE_SCHEMA_VERSION
        || cached.text_normalization_version != TEXT_NORMALIZATION_VERSION
        || cached.font_mapping_version != FONT_MAPPING_CORPUS_VERSION
        || cached.pages.is_empty()
        || cached.pages.len() != cached.raw_pages.len()
    {
        return None;
    }
    if cached
        .pages
        .iter()
        .enumerate()
        .any(|(index, page)| page.page != index + 1)
        || cached
            .raw_pages
            .iter()
            .enumerate()
            .any(|(index, page)| page.page != index + 1)
    {
        return None;
    }
    Some(cached)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cached() -> CachedSource {
        CachedSource {
            schema_version: CACHE_SCHEMA_VERSION,
            source: "PD0.pdf".to_string(),
            blake3: "hash".to_string(),
            text_normalization_version: TEXT_NORMALIZATION_VERSION,
            font_mapping_version: FONT_MAPPING_CORPUS_VERSION,
            pages: vec![
                PageText {
                    page: 1,
                    chars: 3,
                    text: "abc".to_string(),
                },
                PageText {
                    page: 2,
                    chars: 2,
                    text: "de".to_string(),
                },
            ],
            raw_pages: vec![
                RawPageText {
                    page: 1,
                    text: "raw-a".to_string(),
                },
                RawPageText {
                    page: 2,
                    text: "raw-b".to_string(),
                },
            ],
            font_programs: vec![],
            font_code_evidence: vec![],
            normalization_warnings: vec![],
        }
    }

    #[test]
    fn cached_pages_round_trip_with_raw_artifacts() {
        let value = cached();
        let text = serde_json::to_string_pretty(&value).expect("json");
        let parsed = parse_cached(&text).expect("cache");
        assert_eq!(parsed.pages.len(), 2);
        assert_eq!(parsed.pages[1].text, "de");
        assert_eq!(parsed.raw_pages[0].text, "raw-a");
    }

    #[test]
    fn rejects_old_or_partially_numbered_caches() {
        assert!(parse_cached("# PD0.pdf\n# pages: 2\n\n===== PAGE 1 =====\na").is_none());
        let mut value = cached();
        value.text_normalization_version = 0;
        assert!(parse_cached(&serde_json::to_string(&value).unwrap()).is_none());
        let mut value = cached();
        value.pages[1].page = 3;
        assert!(parse_cached(&serde_json::to_string(&value).unwrap()).is_none());
    }

    #[test]
    fn cache_key_invalidates_artifacts_from_older_normalizers() {
        let current = cache_key("same-source");
        assert!(current.contains(&format!("text{TEXT_NORMALIZATION_VERSION}")));
        assert!(current.contains(&format!("fontmap{FONT_MAPPING_CORPUS_VERSION}")));
        assert_ne!(
            current,
            format!("same-source-{CACHE_VERSION}-liteparse{LITEPARSE_VERSION}")
        );
    }
}
