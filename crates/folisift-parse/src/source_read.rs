use serde::Serialize;

use crate::error::{Error, Result};
use crate::parser::parse_page_list;
use crate::source_cache::{PageText, SourceCache, SourceText};
use crate::text::LOW_TEXT_THRESHOLD;

pub const DEFAULT_READ_PAGES: &str = "1-20";
pub const DEFAULT_MAX_CHARS: usize = 24_000;
pub const HARD_MAX_CHARS: usize = 60_000;
/// A read that cannot carry a paragraph is a budget error, not an empty page.
pub const MIN_READ_CHARS: usize = 200;
pub const DEFAULT_SEARCH_LIMIT: usize = 20;
pub const HARD_SEARCH_LIMIT: usize = 50;

#[derive(Debug, Clone, Serialize)]
pub struct ReadSourceResult {
    pub source: String,
    pub pages: Vec<PageText>,
    pub returned_pages: usize,
    pub chars: usize,
    pub max_chars: usize,
    /// Effective read budget in approximate tokens (4 chars/token).
    pub requested_tokens: usize,
    pub effective_chars: usize,
    /// True when the page text was reduced by the read budget.
    pub budget_limited: bool,
    pub truncated: bool,
    pub page_complete: bool,
    pub next_pages: Option<String>,
    /// Character offset to resume a page that exceeded `max_chars`.
    pub next_offset: Option<usize>,
    pub cache_hit: bool,
    pub text_normalization_version: u32,
    pub font_mapping_version: u32,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub rank: usize,
    pub page: usize,
    pub heading: Option<String>,
    pub section: Option<String>,
    pub snippet: String,
    pub score: usize,
    /// Normalized BM25 component when hybrid ranking is active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lexical: Option<f32>,
    /// Advisory Model2Vec cosine similarity when hybrid ranking is active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic: Option<f32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchSourceResult {
    pub source: String,
    pub query: String,
    pub total: usize,
    pub returned: usize,
    pub hits: Vec<SearchHit>,
    pub searched_pages: usize,
    pub low_text_pages: Vec<usize>,
    pub low_text_total: usize,
    pub low_text_truncated: bool,
    pub truncated: bool,
    pub cache_hit: bool,
    pub text_normalization_version: u32,
    pub font_mapping_version: u32,
    pub hint: Option<String>,
    /// Ranking method: `lexical` is the deterministic default, `hybrid` adds
    /// optional local Model2Vec similarity.
    #[serde(default = "default_ranking")]
    pub ranking: String,
    /// Why a requested hybrid ranking fell back to lexical, when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
}

fn default_ranking() -> String {
    "lexical".to_string()
}

pub async fn read_source(
    cache: &SourceCache,
    source: &std::path::Path,
    pages: Option<&str>,
    max_chars: Option<usize>,
) -> Result<ReadSourceResult> {
    read_source_at(cache, source, pages, max_chars, None).await
}

pub async fn read_source_at(
    cache: &SourceCache,
    source: &std::path::Path,
    pages: Option<&str>,
    max_chars: Option<usize>,
    offset: Option<usize>,
) -> Result<ReadSourceResult> {
    let source_text = cache.load(source, false).await?;
    read_from_source_at(&source_text, pages, max_chars, offset)
}

pub fn read_from_source(
    source: &SourceText,
    pages: Option<&str>,
    max_chars: Option<usize>,
) -> Result<ReadSourceResult> {
    read_from_source_at(source, pages, max_chars, None)
}

pub fn read_from_source_at(
    source: &SourceText,
    pages: Option<&str>,
    max_chars: Option<usize>,
    offset: Option<usize>,
) -> Result<ReadSourceResult> {
    let explicit = pages.is_some();
    let selection = pages.unwrap_or(DEFAULT_READ_PAGES);
    let mut requested = parse_page_list(selection)?;
    let max_chars = max_chars.unwrap_or(DEFAULT_MAX_CHARS);
    if max_chars < MIN_READ_CHARS {
        return Err(Error::BudgetTooSmall {
            requested_chars: max_chars,
            min_chars: MIN_READ_CHARS,
        });
    }
    let max_chars = max_chars.min(HARD_MAX_CHARS);
    let page_count = source.pages.len();

    if explicit && requested.iter().any(|page| *page as usize > page_count) {
        return Err(Error::PageSelection {
            value: selection.to_string(),
        });
    }
    requested.retain(|page| *page as usize <= page_count);
    if requested.is_empty() {
        return Err(Error::PageSelection {
            value: selection.to_string(),
        });
    }

    let mut selected = Vec::new();
    let mut used = 0;
    let mut truncated = false;
    let mut next_pages = None;
    let mut next_offset = None;
    let mut start_offset = offset.unwrap_or(0);

    for page_number in requested {
        let Some(page) = source
            .pages
            .iter()
            .find(|page| page.page == page_number as usize)
        else {
            continue;
        };
        let overhead = format!("### Page {}\\n", page.page).len();
        let page_length = page.text.chars().count();
        let skip = start_offset.min(page_length);
        start_offset = 0;
        let remainder = skip_chars(&page.text, skip);
        let remaining = max_chars.saturating_sub(used + overhead);
        if remaining < 200 && !selected.is_empty() {
            truncated = true;
            next_pages = Some(format!("{page_number}"));
            next_offset = Some(skip);
            break;
        }
        let text = if remainder.chars().count() > remaining {
            truncated = true;
            next_pages = Some(format!("{page_number}"));
            let kept = truncate_chars(&remainder, remaining.saturating_sub(1).max(1));
            next_offset = Some(skip + kept.chars().count());
            kept
        } else {
            remainder
        };
        let chars = text
            .chars()
            .filter(|character| !character.is_whitespace())
            .count();
        used += overhead + text.chars().count();
        selected.push(PageText {
            page: page.page,
            chars,
            text,
        });
        if truncated {
            break;
        }
    }

    let hint = next_pages.as_ref().map(|next| match next_offset {
        Some(offset) => format!("Call read_source with pages={next}, offset={offset}."),
        None => format!("Call read_source with pages={next}."),
    });
    Ok(ReadSourceResult {
        source: source.source.clone(),
        returned_pages: selected.len(),
        pages: selected,
        chars: used,
        max_chars,
        requested_tokens: max_chars.div_ceil(4),
        effective_chars: max_chars,
        budget_limited: truncated,
        truncated,
        page_complete: !truncated,
        next_pages,
        next_offset,
        cache_hit: source.cache_hit,
        text_normalization_version: source.text_normalization_version,
        font_mapping_version: source.font_mapping_version,
        hint,
    })
}

pub async fn search_source(
    cache: &SourceCache,
    source: &std::path::Path,
    query: &str,
    limit: Option<usize>,
    context_chars: Option<usize>,
) -> Result<SearchSourceResult> {
    let source_text = cache.load(source, false).await?;
    search_from_source(&source_text, query, limit, context_chars)
}

pub fn search_from_source(
    source: &SourceText,
    query: &str,
    limit: Option<usize>,
    context_chars: Option<usize>,
) -> Result<SearchSourceResult> {
    let query = query.trim();
    if query.is_empty() {
        return Err(Error::PageSelection {
            value: "empty search query".to_string(),
        });
    }
    let limit = limit
        .unwrap_or(DEFAULT_SEARCH_LIMIT)
        .clamp(1, HARD_SEARCH_LIMIT);
    let context_chars = context_chars.unwrap_or(200).clamp(40, 1_000);
    let normalized_query = normalize(query);
    let terms = normalized_query
        .split_whitespace()
        .filter(|term| term.len() >= 2)
        .collect::<Vec<_>>();

    let mut hits = Vec::new();
    let mut total = 0;
    for page in &source.pages {
        let normalized = normalize(&page.text);
        let score = terms
            .iter()
            .filter(|term| normalized.contains(**term))
            .count();
        if score == 0 {
            continue;
        }
        total += 1;
        if hits.len() >= limit {
            continue;
        }
        let (heading, section) = page_heading(&page.text);
        hits.push(SearchHit {
            rank: hits.len() + 1,
            page: page.page,
            heading,
            section,
            snippet: query_snippet(&page.text, &terms, context_chars),
            score,
            lexical: None,
            semantic: None,
        });
    }

    let all_low_text_pages = source
        .pages
        .iter()
        .filter(|page| page.chars < LOW_TEXT_THRESHOLD)
        .map(|page| page.page)
        .collect::<Vec<_>>();
    let low_text_total = all_low_text_pages.len();
    let low_text_pages = all_low_text_pages
        .iter()
        .copied()
        .take(40)
        .collect::<Vec<_>>();
    let low_text_truncated = low_text_total > low_text_pages.len();
    let truncated = total > hits.len();
    let hint = if truncated {
        Some(format!(
            "Returned {limit} of {total} pages. Narrow the query or call read_source for a page."
        ))
    } else if hits.is_empty() {
        Some(
            "No text hits. Check low_text_pages and render those pages for visual evidence."
                .to_string(),
        )
    } else {
        None
    };

    Ok(SearchSourceResult {
        source: source.source.clone(),
        query: query.to_string(),
        total,
        returned: hits.len(),
        hits,
        searched_pages: source.pages.len(),
        low_text_pages,
        low_text_total,
        low_text_truncated,
        truncated,
        cache_hit: source.cache_hit,
        text_normalization_version: source.text_normalization_version,
        font_mapping_version: source.font_mapping_version,
        hint,
        ranking: default_ranking(),
        fallback: None,
    })
}

fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        let character = match character {
            'ı' | 'İ' | 'I' => 'i',
            other => other.to_lowercase().next().unwrap_or(other),
        };
        if character.is_alphanumeric() || character.is_whitespace() {
            out.push(character);
        } else {
            out.push(' ');
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn page_heading(text: &str) -> (Option<String>, Option<String>) {
    for line in text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(8)
    {
        let mut parts = line.splitn(2, char::is_whitespace);
        let Some(number) = parts.next() else {
            continue;
        };
        let number = number.trim_end_matches('.');
        if !number.contains('.') || !number.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            continue;
        }
        let title = parts.next().unwrap_or("").trim();
        if title.is_empty() {
            continue;
        }
        return (Some(format!("{number} {title}")), Some(number.to_string()));
    }
    (None, None)
}

pub fn query_snippet(text: &str, terms: &[&str], context_chars: usize) -> String {
    let normalized = normalize(text);
    let Some(first) = terms.iter().filter_map(|term| normalized.find(term)).min() else {
        return truncate_chars(text, context_chars);
    };
    let first = normalized[..first].chars().count();
    let chars: Vec<char> = text.chars().collect();
    let start = first.saturating_sub(context_chars / 2);
    let end = (first + context_chars).min(chars.len());
    let mut snippet = chars[start..end].iter().collect::<String>();
    if start > 0 {
        snippet.insert(0, '…');
    }
    if end < chars.len() {
        snippet.push('…');
    }
    snippet
}

fn skip_chars(value: &str, count: usize) -> String {
    value.chars().skip(count).collect()
}

fn truncate_chars(text: &str, limit: usize) -> String {
    let mut out = text.chars().take(limit).collect::<String>();
    if out.chars().count() < text.chars().count() {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> SourceText {
        SourceText {
            source: "PD0.pdf".to_string(),
            blake3: "hash".to_string(),
            pages: vec![
                PageText {
                    page: 1,
                    chars: 20,
                    text: "Church-Turing hipotezi".to_string(),
                },
                PageText {
                    page: 2,
                    chars: 20,
                    text: "TIOBE indeksi Java".to_string(),
                },
            ],
            text_normalization_version: crate::text_normalize::TEXT_NORMALIZATION_VERSION,
            font_mapping_version: crate::text_normalize::FONT_MAPPING_CORPUS_VERSION,
            raw_pages: vec![],
            font_programs: vec![],
            font_code_evidence: vec![],
            normalization_warnings: vec![],
            cache_path: "source.txt".into(),
            cache_hit: true,
        }
    }

    #[test]
    fn reads_a_page_range() {
        let result = read_from_source(&source(), Some("1"), None).expect("read");
        assert_eq!(result.returned_pages, 1);
        assert!(result.page_complete);
        assert!(result.pages[0].text.contains("Church"));
    }

    #[test]
    fn searches_with_page_numbers_and_section_context() {
        let mut source = source();
        source.pages[1].text = "2.1 TIOBE indeksi Java".to_string();
        let result = search_from_source(&source, "tiobe", None, None).expect("search");
        assert_eq!(result.total, 1);
        assert_eq!(result.hits[0].page, 2);
        assert_eq!(result.hits[0].rank, 1);
        assert_eq!(result.hits[0].section.as_deref(), Some("2.1"));
        assert_eq!(
            result.hits[0].heading.as_deref(),
            Some("2.1 TIOBE indeksi Java")
        );
    }

    #[test]
    fn rejects_out_of_range_pages() {
        assert!(read_from_source(&source(), Some("9"), None).is_err());
    }

    #[test]
    fn counts_characters_not_bytes() {
        let mut source = source();
        source.pages[0].text = "ğ".repeat(1_200);
        let result = read_from_source(&source, Some("1"), Some(1_000)).expect("read");
        assert!(result.truncated);
        assert!(!result.page_complete);
        assert!(result.chars <= 1_000);
    }

    #[test]
    fn a_small_budget_keeps_one_page_and_a_resume_offset() {
        let mut source = source();
        source.pages[0].text = "a".repeat(2_000);
        let result = read_from_source_at(&source, Some("1-2"), Some(800), Some(0)).expect("read");
        assert_eq!(result.returned_pages, 1);
        assert_eq!(result.returned_pages, result.pages.len());
        assert!(!result.pages[0].text.is_empty());
        assert_eq!(result.next_pages.as_deref(), Some("1"));
        assert!(result.next_offset.is_some());
        assert!(result.budget_limited);
    }

    #[test]
    fn rejects_a_budget_that_cannot_carry_a_paragraph() {
        let error = read_from_source(&source(), Some("1"), Some(40)).expect_err("budget");
        assert!(error.to_string().contains("read budget too small"));
    }

    #[test]
    fn large_page_returns_a_resume_offset() {
        let mut source = source();
        source.pages[0].text = "ğ".repeat(1_200);
        let first = read_from_source(&source, Some("1"), Some(1_000)).expect("first");
        assert!(first.truncated);
        assert_eq!(first.next_pages.as_deref(), Some("1"));
        let offset = first.next_offset.expect("offset");
        assert!(offset > 0);
        let second =
            read_from_source_at(&source, Some("1"), Some(1_000), Some(offset)).expect("second");
        assert!(!second.pages[0].text.is_empty());
        assert_ne!(first.pages[0].text, second.pages[0].text);
        assert!(!second.truncated);
    }

    #[test]
    fn default_range_clamps_to_a_short_document() {
        let result = read_from_source(&source(), None, None).expect("read");
        assert_eq!(result.returned_pages, 2);
        assert!(!result.truncated);
    }
}
