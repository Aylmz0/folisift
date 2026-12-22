//! Opt-in hybrid BM25 + Model2Vec source search.
//!
//! The deterministic lexical search in `folisift-parse` stays the default.
//! This module only reranks when a caller explicitly asks for hybrid mode and
//! supplies a loaded local embedder; otherwise it returns the lexical result
//! with an explicit fallback marker.

use std::collections::BTreeMap;
use std::path::Path;

use bm25::{DefaultTokenizer, Document, Language, SearchEngineBuilder};
use folisift_parse::source_read::{DEFAULT_SEARCH_LIMIT, HARD_SEARCH_LIMIT, search_from_source};
use folisift_parse::{
    SearchHit, SearchSourceResult, SourceCache, SourceText, page_heading, query_snippet,
};

use crate::link::{Embedder, Error, Result, cosine};
use crate::section::normalize_heading;

pub const HYBRID_RANKING: &str = "hybrid";
pub const LEXICAL_RANKING: &str = "lexical";
pub const MODEL_UNAVAILABLE_FALLBACK: &str = "model2vec-unavailable";
/// Lexical share of the combined hybrid score.
pub const HYBRID_LEXICAL_WEIGHT: f32 = 0.45;
/// Advisory semantic share of the combined hybrid score.
pub const HYBRID_SEMANTIC_WEIGHT: f32 = 0.55;
/// A page without a lexical hit needs at least this cosine to enter results.
pub const HYBRID_MIN_SIMILARITY: f32 = 0.30;
/// Page text is truncated before embedding; the static model pools tokens.
pub const HYBRID_MAX_PAGE_CHARS: usize = 1_200;

/// Search cached source text with optional local semantic reranking.
pub async fn search_source_hybrid_cached(
    cache: &SourceCache,
    source: &Path,
    query: &str,
    limit: Option<usize>,
    context_chars: Option<usize>,
    embedder: Option<&dyn Embedder>,
) -> Result<SearchSourceResult> {
    let text = cache
        .load(source, false)
        .await
        .map_err(|error| Error::Parse(error.to_string()))?;
    search_source_hybrid(&text, query, limit, context_chars, embedder)
}

/// Hybrid BM25 + Model2Vec ranking over one source text.
///
/// With no embedder the deterministic lexical result is returned unchanged
/// except for `ranking` and an explicit `fallback` reason.
pub fn search_source_hybrid(
    source: &SourceText,
    query: &str,
    limit: Option<usize>,
    context_chars: Option<usize>,
    embedder: Option<&dyn Embedder>,
) -> Result<SearchSourceResult> {
    let mut result = search_from_source(source, query, limit, context_chars)
        .map_err(|error| Error::Parse(error.to_string()))?;
    let Some(embedder) = embedder else {
        result.ranking = LEXICAL_RANKING.to_string();
        result.fallback = Some(MODEL_UNAVAILABLE_FALLBACK.to_string());
        return Ok(result);
    };

    let limit = limit
        .unwrap_or(DEFAULT_SEARCH_LIMIT)
        .clamp(1, HARD_SEARCH_LIMIT);
    let context_chars = context_chars.unwrap_or(200).clamp(40, 1_000);
    let terms = normalize_heading(query)
        .split_whitespace()
        .filter(|term| term.chars().count() >= 2)
        .map(str::to_string)
        .collect::<Vec<_>>();
    let term_refs = terms.iter().map(String::as_str).collect::<Vec<_>>();

    let tokenizer = DefaultTokenizer::new(Language::Turkish);
    let documents = source
        .pages
        .iter()
        .enumerate()
        .map(|(index, page)| Document::new(index as u32, page.text.clone()));
    let engine =
        SearchEngineBuilder::<u32>::with_tokenizer_and_documents(tokenizer, documents).build();
    let lexical_results = engine.search(query, Some(source.pages.len().max(1)));
    let max_lexical = lexical_results
        .iter()
        .map(|hit| hit.score)
        .fold(0.0_f32, f32::max);
    let lexical = lexical_results
        .into_iter()
        .map(|hit| {
            let normalized = if max_lexical > 0.0 {
                hit.score / max_lexical
            } else {
                0.0
            };
            (hit.document.id as usize, normalized)
        })
        .collect::<BTreeMap<_, _>>();

    let mut texts = Vec::with_capacity(source.pages.len() + 1);
    texts.push(query.to_string());
    texts.extend(source.pages.iter().map(|page| {
        page.text
            .chars()
            .take(HYBRID_MAX_PAGE_CHARS)
            .collect::<String>()
    }));
    let vectors = embedder.embed(&texts)?;
    if vectors.len() != texts.len() {
        return Err(Error::Invalid(
            "embedding count does not match search text count".to_string(),
        ));
    }
    let query_vector = &vectors[0];

    let mut ranked = Vec::new();
    for (index, _) in source.pages.iter().enumerate() {
        let lexical_score = lexical.get(&index).copied().unwrap_or(0.0);
        let semantic_score = cosine(query_vector, &vectors[index + 1]).max(0.0);
        if lexical_score <= 0.0 && semantic_score < HYBRID_MIN_SIMILARITY {
            continue;
        }
        let combined =
            HYBRID_LEXICAL_WEIGHT * lexical_score + HYBRID_SEMANTIC_WEIGHT * semantic_score;
        ranked.push((index, lexical_score, semantic_score, combined));
    }
    ranked.sort_by(|left, right| {
        right
            .3
            .total_cmp(&left.3)
            .then_with(|| right.2.total_cmp(&left.2))
            .then_with(|| left.0.cmp(&right.0))
    });

    let total = ranked.len();
    let hits = ranked
        .iter()
        .take(limit)
        .enumerate()
        .map(|(rank, (index, lexical_score, semantic_score, combined))| {
            let page = &source.pages[*index];
            let (heading, section) = page_heading(&page.text);
            SearchHit {
                rank: rank + 1,
                page: page.page,
                heading,
                section,
                snippet: query_snippet(&page.text, &term_refs, context_chars),
                score: ((combined * 100.0).round() as usize).max(1),
                lexical: Some(round(*lexical_score)),
                semantic: Some(round(*semantic_score)),
            }
        })
        .collect::<Vec<_>>();

    result.total = total;
    result.returned = hits.len();
    result.hits = hits;
    result.truncated = total > result.returned;
    result.ranking = HYBRID_RANKING.to_string();
    result.fallback = None;
    result.hint = if result.truncated {
        Some(format!(
            "Returned {} of {total} hybrid pages. Narrow the query or call read_source for a page.",
            result.returned
        ))
    } else if total == 0 {
        Some(
            "No hybrid hits. Check low_text_pages and render those pages for visual evidence."
                .to_string(),
        )
    } else {
        None
    };
    Ok(result)
}

fn round(value: f32) -> f32 {
    (value * 1_000.0).round() / 1_000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use folisift_parse::{PageText, SourceText};

    struct FakeEmbedder;

    impl Embedder for FakeEmbedder {
        fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
            Ok(texts
                .iter()
                .map(|text| {
                    let text = text.to_lowercase();
                    if text.contains("hukuk") || text.contains("sözleşme") {
                        vec![1.0, 0.0]
                    } else {
                        vec![0.0, 1.0]
                    }
                })
                .collect())
        }
    }

    fn source() -> SourceText {
        SourceText {
            source: "PD0.pdf".to_string(),
            blake3: "hash".to_string(),
            pages: vec![
                PageText {
                    page: 1,
                    chars: 40,
                    text: "Sözleşme hukuku temel kavramlar".to_string(),
                },
                PageText {
                    page: 2,
                    chars: 40,
                    text: "Algoritma ve veri yapıları".to_string(),
                },
                PageText {
                    page: 3,
                    chars: 40,
                    text: "Sözleşmenin feshi ve sonuçları".to_string(),
                },
            ],
            text_normalization_version: folisift_parse::TEXT_NORMALIZATION_VERSION,
            font_mapping_version: folisift_parse::FONT_MAPPING_CORPUS_VERSION,
            raw_pages: vec![],
            font_programs: vec![],
            font_code_evidence: vec![],
            normalization_warnings: vec![],
            cache_path: "source.txt".into(),
            cache_hit: true,
        }
    }

    #[test]
    fn lexical_default_is_unchanged_without_a_model() {
        let result = search_source_hybrid(&source(), "hukuk", None, None, None).expect("search");
        assert_eq!(result.ranking, LEXICAL_RANKING);
        assert_eq!(result.fallback.as_deref(), Some(MODEL_UNAVAILABLE_FALLBACK));
        assert_eq!(result.total, 1);
        assert_eq!(result.hits[0].page, 1);
        assert!(result.hits[0].lexical.is_none());
        assert!(result.hits[0].semantic.is_none());
    }

    #[test]
    fn hybrid_ranks_lexical_and_semantic_pages_deterministically() {
        let first = search_source_hybrid(&source(), "hukuk", None, None, Some(&FakeEmbedder))
            .expect("first");
        let second = search_source_hybrid(&source(), "hukuk", None, None, Some(&FakeEmbedder))
            .expect("second");
        assert_eq!(first.ranking, HYBRID_RANKING);
        assert_eq!(first.fallback, None);
        assert_eq!(
            serde_json::to_value(&first).expect("json"),
            serde_json::to_value(&second).expect("json")
        );
        // Page 1 is both lexical and semantic; page 3 is semantic-only.
        assert_eq!(first.hits[0].page, 1);
        assert!(
            first
                .hits
                .iter()
                .any(|hit| hit.page == 3 && hit.lexical == Some(0.0))
        );
        assert!(
            first
                .hits
                .iter()
                .all(|hit| hit.page != 2 || hit.semantic == Some(0.0))
        );
    }

    #[test]
    fn hybrid_limit_and_scores_are_reported() {
        let result = search_source_hybrid(&source(), "hukuk", Some(1), None, Some(&FakeEmbedder))
            .expect("search");
        assert_eq!(result.total, 2);
        assert_eq!(result.returned, 1);
        assert!(result.truncated);
        assert_eq!(result.hits[0].rank, 1);
        assert!(result.hits[0].lexical.unwrap_or_default() > 0.0);
        assert!(result.hits[0].semantic.unwrap_or_default() > 0.0);
        assert!(
            result
                .hint
                .as_deref()
                .unwrap_or_default()
                .contains("Narrow")
        );
    }
}
