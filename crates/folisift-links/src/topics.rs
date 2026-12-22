//! Deterministic topic clustering from local source headings.
//!
//! Model2Vec is optional: when no embedder is supplied the report is a
//! heading-term fallback and says so explicitly. Cluster labels always use a
//! global TF-IDF corpus built from the inventory's unique normalized headings.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::link::{Embedder, Error, Result, cosine};
use crate::model::Model2VecEmbedder;
use crate::section::normalize_heading;
use folisift_parse::Inventory;

pub const TOPIC_LABEL_SOURCE: &str = "tfidf-heading-terms";
pub const TOPIC_LABELER_VERSION: &str = "tfidf-heading-v2";
pub const TOPIC_TOKENIZER_VERSION: &str = "nfkc-tr-alnum-v2";
pub const TOPIC_STOPWORDS_VERSION: &str = "tr-en-slide-v2";
pub const TOPIC_CACHE_VERSION: u32 = 2;

static TR_STOPWORDS: LazyLock<BTreeSet<&'static str>> = LazyLock::new(|| {
    "acaba ama ancak arasında aşağıdaki az bazı ben bir birçok böyle bölüm bu bunlar \
     da daha de değil ders diğer dört eğer ekim eylül gibi giriş haziran için iki ile ise kasım \
     kadar karşı ki kim konu mart mayıs nasıl ne neden nerede o olan olarak on onlar ocak oturum \
     önce örneğin şey sekiz sonra sunum slide slayt şubat tamam tarafından tüm üç üzerine var ve \
     ya yani ağustos aralık temmuz nisan pazartesi salı çarşamba perşembe cuma cumartesi pazar \
     şekil tablo denklem formül örnek kısım ek slaytı slaytlar"
        .split_whitespace()
        .collect()
});
static EN_STOPWORDS: LazyLock<BTreeSet<&'static str>> = LazyLock::new(|| {
    "a about after again against all an and any are as at august be because been before being below \
     between both but by can chapter contents could december did do does doing done down during each \
     few for from further had has have having he her here hers herself him himself his how i if in \
     into is it its itself january july june just lecture march may me more most my myself no nor not \
     november now october of off on once one only or other our ours ourselves out over own page \
     presentation same section september she should slide so some such than that the their theirs \
     them themselves then there these they this those through to topic under until up us very was we \
     were what when where which while who whom why will with would you your yours yourself yourselves \
     february april figure table equation example appendix monday tuesday wednesday thursday friday \
     saturday sunday"
        .split_whitespace()
        .collect()
});

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopicHeading {
    pub source: String,
    pub page: usize,
    pub heading: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopicCluster {
    pub term: String,
    pub headings: Vec<TopicHeading>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopicReport {
    pub method: String,
    pub fallback: Option<String>,
    pub warning: Option<String>,
    pub model_signature: Option<String>,
    pub inventory_digest: String,
    /// How cluster labels were chosen.
    pub label_source: String,
    /// Algorithm version for TF-IDF labels and localized fallbacks.
    #[serde(default = "legacy_version")]
    pub labeler_version: String,
    /// Normalization/tokenization contract used for headings.
    #[serde(default = "legacy_version")]
    pub tokenizer_version: String,
    /// Version of the Turkish/English boilerplate stopword list.
    #[serde(default = "legacy_version")]
    pub stopwords_version: String,
    /// Locale used only when a cluster has no usable heading terms.
    #[serde(default = "legacy_version")]
    pub label_language: String,
    /// Cache schema/algorithm generation; missing or old values are stale.
    #[serde(default)]
    pub cache_version: u32,
    pub topics: Vec<TopicCluster>,
}

pub fn topic_report(
    inventory: &Inventory,
    k: usize,
    embedder: Option<&Model2VecEmbedder>,
) -> Result<TopicReport> {
    topic_report_with_language(inventory, k, embedder, None)
}

/// Build a topic report with an explicit fallback locale (`tr` or `en`).
///
/// Existing callers use [`topic_report`], which infers the locale from heading
/// boilerplate and defaults to Turkish.
pub fn topic_report_with_language(
    inventory: &Inventory,
    k: usize,
    embedder: Option<&Model2VecEmbedder>,
    language: Option<&str>,
) -> Result<TopicReport> {
    let digest = inventory_digest(inventory);
    let rows = topic_rows(inventory);
    let language = language.map_or_else(
        || detect_label_language(&rows).to_string(),
        |value| normalize_label_language(value).to_string(),
    );
    if rows.is_empty() {
        return Ok(empty_report(digest, language));
    }
    let corpus = HeadingCorpus::new(&rows);
    let Some(embedder) = embedder else {
        let clusters = heading_term_clusters(&rows, k);
        let topics = label_clusters(&rows, &clusters, &corpus, &language);
        return Ok(TopicReport {
            method: "heading-terms".to_string(),
            fallback: None,
            warning: None,
            model_signature: None,
            inventory_digest: digest,
            label_source: TOPIC_LABEL_SOURCE.to_string(),
            labeler_version: TOPIC_LABELER_VERSION.to_string(),
            tokenizer_version: TOPIC_TOKENIZER_VERSION.to_string(),
            stopwords_version: TOPIC_STOPWORDS_VERSION.to_string(),
            label_language: language,
            cache_version: TOPIC_CACHE_VERSION,
            topics,
        });
    };
    let clusters = cluster_headings(&rows, k, embedder)?;
    let topics = label_clusters(&rows, &clusters, &corpus, &language);
    Ok(TopicReport {
        method: "model2vec".to_string(),
        fallback: None,
        warning: None,
        model_signature: Some(embedder.signature()?),
        inventory_digest: digest,
        label_source: TOPIC_LABEL_SOURCE.to_string(),
        labeler_version: TOPIC_LABELER_VERSION.to_string(),
        tokenizer_version: TOPIC_TOKENIZER_VERSION.to_string(),
        stopwords_version: TOPIC_STOPWORDS_VERSION.to_string(),
        label_language: language,
        cache_version: TOPIC_CACHE_VERSION,
        topics,
    })
}

pub fn heading_term_report(
    inventory: &Inventory,
    k: usize,
    warning: Option<String>,
) -> TopicReport {
    heading_term_report_with_language(inventory, k, warning, None)
}

/// Heading-term fallback with an explicit label locale.
pub fn heading_term_report_with_language(
    inventory: &Inventory,
    k: usize,
    warning: Option<String>,
    language: Option<&str>,
) -> TopicReport {
    let rows = topic_rows(inventory);
    let language = language.map_or_else(
        || detect_label_language(&rows).to_string(),
        |value| normalize_label_language(value).to_string(),
    );
    let topics = if rows.is_empty() {
        Vec::new()
    } else {
        let corpus = HeadingCorpus::new(&rows);
        let clusters = heading_term_clusters(&rows, k);
        label_clusters(&rows, &clusters, &corpus, &language)
    };
    TopicReport {
        method: "heading-terms".to_string(),
        fallback: Some("model2vec-unavailable".to_string()),
        warning,
        model_signature: None,
        inventory_digest: inventory_digest(inventory),
        label_source: TOPIC_LABEL_SOURCE.to_string(),
        labeler_version: TOPIC_LABELER_VERSION.to_string(),
        tokenizer_version: TOPIC_TOKENIZER_VERSION.to_string(),
        stopwords_version: TOPIC_STOPWORDS_VERSION.to_string(),
        label_language: language,
        cache_version: TOPIC_CACHE_VERSION,
        topics,
    }
}

fn empty_report(digest: String, language: String) -> TopicReport {
    TopicReport {
        method: "empty".to_string(),
        fallback: None,
        warning: None,
        model_signature: None,
        inventory_digest: digest,
        label_source: TOPIC_LABEL_SOURCE.to_string(),
        labeler_version: TOPIC_LABELER_VERSION.to_string(),
        tokenizer_version: TOPIC_TOKENIZER_VERSION.to_string(),
        stopwords_version: TOPIC_STOPWORDS_VERSION.to_string(),
        label_language: language,
        cache_version: TOPIC_CACHE_VERSION,
        topics: Vec::new(),
    }
}

fn topic_rows(inventory: &Inventory) -> Vec<TopicHeading> {
    let mut rows = Vec::new();
    for source in &inventory.sources {
        let id = source.filename.trim_end_matches(".pdf").to_string();
        for heading in &source.headings {
            rows.push(TopicHeading {
                source: id.clone(),
                page: heading.page,
                heading: heading.heading.clone(),
            });
        }
    }
    rows
}

fn heading_term_clusters(rows: &[TopicHeading], k: usize) -> Vec<Vec<usize>> {
    let mut terms: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, row) in rows.iter().enumerate() {
        let tokens = heading_tokens(&row.heading)
            .into_iter()
            .collect::<BTreeSet<_>>();
        for token in tokens {
            terms.entry(token).or_default().push(index);
        }
    }
    let mut ranked = terms.into_iter().collect::<Vec<_>>();
    ranked.sort_by(|(left_term, left_rows), (right_term, right_rows)| {
        right_rows
            .len()
            .cmp(&left_rows.len())
            .then_with(|| left_term.cmp(right_term))
    });
    ranked.truncate(k);
    let mut clusters = ranked
        .into_iter()
        .map(|(_, members)| members)
        .collect::<Vec<_>>();
    if k > 0 && clusters.len() < k {
        let labelled = clusters.iter().flatten().copied().collect::<BTreeSet<_>>();
        let unlabelled = rows
            .iter()
            .enumerate()
            .filter(|(index, row)| {
                !labelled.contains(index) && heading_tokens(&row.heading).is_empty()
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        if !unlabelled.is_empty() {
            clusters.push(unlabelled);
        }
    }
    clusters
}

fn cluster_headings(
    rows: &[TopicHeading],
    k: usize,
    embedder: &dyn Embedder,
) -> Result<Vec<Vec<usize>>> {
    let texts = rows
        .iter()
        .map(|row| row.heading.clone())
        .collect::<Vec<_>>();
    let vectors = embedder.embed(&texts)?;
    if vectors.len() != rows.len() {
        return Err(Error::Invalid(
            "embedding count does not match heading count".to_string(),
        ));
    }
    let mut clusters: Vec<(Vec<usize>, Vec<f32>)> = Vec::new();
    for (index, vector) in vectors.iter().enumerate() {
        let mut best: Option<(usize, f32)> = None;
        for (cluster_index, (_, centroid)) in clusters.iter().enumerate() {
            let score = cosine(vector, centroid);
            if best.is_none_or(|(_, value)| score > value) {
                best = Some((cluster_index, score));
            }
        }
        match best {
            Some((cluster_index, score)) if score >= 0.78 => {
                clusters[cluster_index].0.push(index);
                clusters[cluster_index].1 = centroid(&vectors, &clusters[cluster_index].0);
            }
            _ if clusters.len() < k.max(1) => clusters.push((vec![index], vector.clone())),
            Some((cluster_index, _)) => {
                clusters[cluster_index].0.push(index);
                clusters[cluster_index].1 = centroid(&vectors, &clusters[cluster_index].0);
            }
            None => clusters.push((vec![index], vector.clone())),
        }
    }
    Ok(clusters.into_iter().map(|(members, _)| members).collect())
}

struct HeadingCorpus {
    documents: Vec<BTreeMap<String, usize>>,
    document_frequency: BTreeMap<String, usize>,
}

impl HeadingCorpus {
    fn new(rows: &[TopicHeading]) -> Self {
        let mut seen = BTreeSet::new();
        let mut documents = Vec::new();
        let mut document_frequency: BTreeMap<String, usize> = BTreeMap::new();
        for row in rows {
            let key = normalized_heading_key(&row.heading);
            if key.is_empty() || !seen.insert(key) {
                continue;
            }
            let mut counts = BTreeMap::new();
            for token in heading_tokens(&row.heading) {
                *counts.entry(token).or_default() += 1;
            }
            for token in counts.keys() {
                *document_frequency.entry(token.clone()).or_default() += 1;
            }
            documents.push(counts);
        }
        Self {
            documents,
            document_frequency,
        }
    }
}

fn label_clusters(
    rows: &[TopicHeading],
    clusters: &[Vec<usize>],
    corpus: &HeadingCorpus,
    language: &str,
) -> Vec<TopicCluster> {
    clusters
        .iter()
        .enumerate()
        .map(|(cluster_index, members)| TopicCluster {
            term: cluster_label(rows, members, corpus, language, cluster_index + 1),
            headings: members
                .iter()
                .take(8)
                .map(|index| rows[*index].clone())
                .collect(),
        })
        .collect()
}

fn cluster_label(
    rows: &[TopicHeading],
    members: &[usize],
    corpus: &HeadingCorpus,
    language: &str,
    cluster_number: usize,
) -> String {
    let mut seen = BTreeSet::new();
    let mut term_frequency: BTreeMap<String, usize> = BTreeMap::new();
    for index in members {
        let key = normalized_heading_key(&rows[*index].heading);
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        for token in heading_tokens(&rows[*index].heading) {
            *term_frequency.entry(token).or_default() += 1;
        }
    }

    let document_count = corpus.documents.len() as f64;
    let mut ranked = term_frequency
        .into_iter()
        .map(|(term, frequency)| {
            let document_frequency =
                corpus.document_frequency.get(&term).copied().unwrap_or(0) as f64;
            let inverse_document_frequency =
                ((1.0 + document_count) / (1.0 + document_frequency)).ln() + 1.0;
            let score = frequency as f64 * inverse_document_frequency;
            (term, score)
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|(left_term, left_score), (right_term, right_score)| {
        right_score
            .total_cmp(left_score)
            .then_with(|| left_term.cmp(right_term))
    });
    ranked.truncate(3);
    if ranked.is_empty() {
        if normalize_label_language(language) == "en" {
            format!("Topic {cluster_number}")
        } else {
            format!("Konu {cluster_number}")
        }
    } else {
        ranked
            .into_iter()
            .map(|(term, _)| term)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn normalized_heading_key(heading: &str) -> String {
    normalize_heading(&strip_citations_and_formulas(heading))
}

fn heading_tokens(heading: &str) -> Vec<String> {
    normalized_heading_key(heading)
        .split_whitespace()
        .filter(|token| {
            token.chars().count() >= 2
                && !token.chars().all(|character| character.is_ascii_digit())
                && !is_formula_token(token)
                && !TR_STOPWORDS.contains(token)
                && !EN_STOPWORDS.contains(token)
        })
        .map(str::to_string)
        .collect()
}

fn is_formula_token(token: &str) -> bool {
    // Superscript/subscript residue such as x² or H₂O, and short variable
    // names such as x2 or n1, are formula noise rather than topic words.
    token.chars().any(is_superscript_or_subscript)
        || (token
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
            && token
                .chars()
                .skip(1)
                .all(|character| character.is_ascii_digit())
            && token.chars().count() <= 3)
}

fn is_superscript_or_subscript(character: char) -> bool {
    matches!(
        character as u32,
        0x00B2..=0x00B3 | 0x00B9 | 0x2070..=0x209F | 0x1D2C..=0x1D6A
    )
}

fn strip_citations_and_formulas(heading: &str) -> String {
    let heading = strip_citations(heading);
    let mut out = String::new();
    for segment in heading.split(['\n', ';', '|']) {
        if let Some(cut) = formula_cut(segment) {
            out.push_str(&segment[..cut]);
        } else {
            out.push_str(segment);
        }
        out.push(' ');
    }
    strip_leading_numbering(&out)
}

/// Remove leading section enumerators such as `1.1`, `B6`, `IV` or `3.`.
fn strip_leading_numbering(text: &str) -> String {
    let text = normalize_heading(text);
    let tokens = text.split_whitespace().collect::<Vec<_>>();
    let mut start = 0;
    while start < tokens.len() && is_enumerator(tokens[start]) {
        start += 1;
    }
    tokens[start..].join(" ")
}

fn is_enumerator(token: &str) -> bool {
    if token.chars().all(|character| character.is_ascii_digit()) {
        return true;
    }
    let mut chars = token.chars();
    if let Some(first) = chars.next()
        && first.is_ascii_alphabetic()
        && chars.clone().next().is_some()
        && chars.clone().all(|character| character.is_ascii_digit())
    {
        // B6, a1, pd2: a short letter prefix followed only by digits.
        return token.chars().count() <= 4;
    }
    matches!(
        token,
        "ii" | "iii"
            | "iv"
            | "vi"
            | "vii"
            | "viii"
            | "ix"
            | "xi"
            | "xii"
            | "xiii"
            | "xiv"
            | "xv"
            | "xvi"
            | "xvii"
            | "xviii"
            | "xix"
            | "xx"
    )
}

fn strip_citations(heading: &str) -> String {
    let characters = heading.chars().collect::<Vec<_>>();
    let mut out = String::new();
    let mut index = 0usize;
    while index < characters.len() {
        let open = characters[index];
        let close = match open {
            '[' => Some(']'),
            '(' => Some(')'),
            _ => None,
        };
        if let Some(close) = close
            && let Some(relative_end) = characters[index + 1..]
                .iter()
                .position(|character| *character == close)
        {
            let end = index + 1 + relative_end;
            let content = characters[index + 1..end].iter().collect::<String>();
            if looks_like_citation(&content) || looks_like_formula(&content) {
                out.push(' ');
                index = end + 1;
                continue;
            }
        }
        out.push(open);
        index += 1;
    }
    out
}

fn looks_like_citation(content: &str) -> bool {
    let content = content.trim();
    if content.is_empty() {
        return false;
    }
    let numeric_list = content.chars().any(|character| character.is_ascii_digit())
        && content.chars().all(|character| {
            character.is_ascii_digit() || matches!(character, ',' | '-' | '–' | ' ')
        });
    if numeric_list {
        return true;
    }
    let source_id = content.chars().any(|character| character.is_ascii_digit())
        && content
            .chars()
            .any(|character| character.is_ascii_uppercase())
        && content.chars().all(|character| {
            character.is_ascii_uppercase()
                || character.is_ascii_digit()
                || matches!(character, '_' | '-' | '.')
        });
    if source_id {
        return true;
    }
    let lower = content.to_lowercase();
    [
        "s.", "p.", "pp.", "sayfa", "page", "kaynak", "source", "ref.", "cit.",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn looks_like_formula(content: &str) -> bool {
    let content = content.trim();
    if content.is_empty() {
        return false;
    }
    if content.chars().any(|character| {
        matches!(
            character,
            '=' | '+'
                | '-'
                | '*'
                | '/'
                | '^'
                | '<'
                | '>'
                | '≤'
                | '≥'
                | '≈'
                | '≠'
                | '∑'
                | '∏'
                | '∫'
                | '√'
                | '±'
                | '×'
                | '÷'
        )
    }) {
        return true;
    }
    let tokens = normalize_heading(content)
        .split_whitespace()
        .map(str::to_string)
        .collect::<Vec<_>>();
    !tokens.is_empty()
        && tokens.iter().all(|token| {
            token.chars().count() == 1
                || token.chars().all(|character| character.is_ascii_digit())
                || matches!(
                    token.as_str(),
                    "log" | "ln" | "sin" | "cos" | "tan" | "exp" | "lim" | "max" | "min" | "mod"
                )
        })
}

fn formula_cut(segment: &str) -> Option<usize> {
    let mut strong_operator = None;
    let mut weak_operator = None;
    for (index, character) in segment.char_indices() {
        if matches!(
            character,
            '=' | '<'
                | '>'
                | '≤'
                | '≥'
                | '≈'
                | '≠'
                | '∑'
                | '∏'
                | '∫'
                | '√'
                | '±'
                | '×'
                | '÷'
        ) {
            strong_operator = Some(index);
            break;
        }
        if matches!(character, '+' | '-' | '^') && weak_operator.is_none() {
            weak_operator = Some(index);
        }
    }
    let cut = strong_operator.or_else(|| {
        let has_digit = segment.chars().any(|character| character.is_ascii_digit());
        let words = normalize_heading(segment)
            .split_whitespace()
            .map(str::to_string)
            .collect::<Vec<_>>();
        let single_letter_formula = !segment.contains("++")
            && !words.is_empty()
            && words
                .iter()
                .all(|word| word.chars().count() == 1 || word.chars().all(|c| c.is_ascii_digit()));
        (has_digit || single_letter_formula)
            .then_some(weak_operator)
            .flatten()
    })?;
    let prefix = &segment[..cut];
    let has_natural_prefix = normalize_heading(prefix).split_whitespace().any(|token| {
        token.chars().count() >= 3
            && !token.chars().all(|character| character.is_ascii_digit())
            && !TR_STOPWORDS.contains(&token)
            && !EN_STOPWORDS.contains(&token)
    });
    if strong_operator.is_some() {
        Some(if has_natural_prefix { cut } else { 0 })
    } else if has_natural_prefix {
        Some(cut)
    } else {
        // A weak operator in a numeric list ("1957 - FORTRAN") is not a
        // formula boundary; keep the words and let token filtering drop digits.
        None
    }
}

fn detect_label_language(rows: &[TopicHeading]) -> &'static str {
    let mut turkish = 0usize;
    let mut english = 0usize;
    for row in rows {
        for token in normalize_heading(&row.heading).split_whitespace() {
            if TR_STOPWORDS.contains(&token) {
                turkish += 1;
            }
            if EN_STOPWORDS.contains(&token) {
                english += 1;
            }
        }
    }
    if english > turkish { "en" } else { "tr" }
}

fn normalize_label_language(language: &str) -> &'static str {
    if language.trim().eq_ignore_ascii_case("en") {
        "en"
    } else {
        "tr"
    }
}

fn legacy_version() -> String {
    "legacy".to_string()
}

fn centroid(vectors: &[Vec<f32>], members: &[usize]) -> Vec<f32> {
    let len = vectors[members[0]].len();
    let mut out = vec![0.0; len];
    for index in members {
        for (slot, value) in out.iter_mut().zip(&vectors[*index]) {
            *slot += *value;
        }
    }
    let count = members.len().max(1) as f32;
    for value in &mut out {
        *value /= count;
    }
    out
}

pub fn inventory_digest(inventory: &Inventory) -> String {
    let bytes = serde_json::to_vec(inventory).unwrap_or_default();
    format!("{:x}", Sha256::digest(bytes))
}

pub fn cache_matches(
    value: &serde_json::Value,
    inventory_digest: &str,
    model_signature: Option<&str>,
    k: usize,
) -> bool {
    value.get("inventory_digest").and_then(|item| item.as_str()) == Some(inventory_digest)
        && value.get("model_signature").and_then(|item| item.as_str()) == model_signature
        && value
            .get("k")
            .and_then(|item| item.as_u64())
            .is_some_and(|value| value == k as u64)
        && value.get("label_source").and_then(|item| item.as_str()) == Some(TOPIC_LABEL_SOURCE)
        && value.get("labeler_version").and_then(|item| item.as_str())
            == Some(TOPIC_LABELER_VERSION)
        && value
            .get("tokenizer_version")
            .and_then(|item| item.as_str())
            == Some(TOPIC_TOKENIZER_VERSION)
        && value
            .get("stopwords_version")
            .and_then(|item| item.as_str())
            == Some(TOPIC_STOPWORDS_VERSION)
        && value.get("cache_version").and_then(|item| item.as_u64())
            == Some(u64::from(TOPIC_CACHE_VERSION))
        && matches!(
            value.get("label_language").and_then(|item| item.as_str()),
            Some("tr" | "en")
        )
}

pub fn model_signature(path: &std::path::Path) -> Result<String> {
    let manifest = std::fs::read(path.join("manifest.json"))
        .map_err(|error| Error::Model(format!("model manifest: {error}")))?;
    let parsed: serde_json::Value = serde_json::from_slice(&manifest)
        .map_err(|error| Error::Model(format!("model manifest JSON: {error}")))?;
    let mut hasher = Sha256::new();
    hasher.update(&manifest);
    if let Some(files) = parsed.get("files").and_then(serde_json::Value::as_object) {
        let mut names = files.keys().collect::<Vec<_>>();
        names.sort();
        for name in names {
            hasher.update(name.as_bytes());
            if let Some(value) = files[name]
                .get("sha256")
                .and_then(serde_json::Value::as_str)
            {
                hasher.update(value.as_bytes());
            }
        }
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use folisift_parse::{CanonicalSection, Heading, Inventory, SourceInventory, Totals};

    struct FakeEmbedder;

    impl Embedder for FakeEmbedder {
        fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
            Ok(texts
                .iter()
                .map(|text| {
                    if text.contains("Contract") {
                        vec![1.0, 0.0]
                    } else {
                        vec![0.0, 1.0]
                    }
                })
                .collect())
        }
    }

    fn inventory() -> Inventory {
        Inventory {
            generated_at: "now".to_string(),
            low_text_threshold: 100,
            sources: vec![SourceInventory {
                path: "sources/PD3.pdf".to_string(),
                filename: "PD3.pdf".to_string(),
                title: "PD3".to_string(),
                pages: 10,
                chars: 1000,
                words: 100,
                low_text_threshold: 100,
                source_digest: None,
                low_text_pages: Vec::new(),
                headings: vec![
                    Heading {
                        heading: "1.1 Sözleşme".to_string(),
                        page: 1,
                        level: Some(2),
                        block_id: None,
                    },
                    Heading {
                        heading: "1.2 Fesih".to_string(),
                        page: 2,
                        level: Some(2),
                        block_id: None,
                    },
                ],
                layout: None,
                sections: vec![CanonicalSection {
                    number: "1.1".to_string(),
                    title: "Sözleşme".to_string(),
                    page: 1,
                    origin: "toc".to_string(),
                }],
                page_map: Vec::new(),
            }],
            totals: Totals {
                pages: 10,
                words: 100,
                low_text_pages: 0,
            },
        }
    }

    fn row(source: &str, page: usize, heading: &str) -> TopicHeading {
        TopicHeading {
            source: source.to_string(),
            page,
            heading: heading.to_string(),
        }
    }

    #[test]
    fn heading_fallback_is_deterministic_and_versioned() {
        let first = topic_report(&inventory(), 2, None).expect("first");
        let second = topic_report(&inventory(), 2, None).expect("second");
        assert_eq!(first, second);
        assert_eq!(first.method, "heading-terms");
        assert_eq!(first.label_source, TOPIC_LABEL_SOURCE);
        assert_eq!(first.labeler_version, TOPIC_LABELER_VERSION);
        assert_eq!(first.tokenizer_version, TOPIC_TOKENIZER_VERSION);
        assert_eq!(first.stopwords_version, TOPIC_STOPWORDS_VERSION);
        assert_eq!(first.cache_version, TOPIC_CACHE_VERSION);
        assert!(!first.topics.is_empty());
    }

    #[test]
    fn tokenizer_removes_numbering_citations_dates_formulas_and_pua() {
        let tokens = heading_tokens("２. Ｃｏｎｔｒａｃｔ\u{E000} [PD2, s. 6] 25 Kasım 2026 x = y");
        assert_eq!(tokens, vec!["contract"]);
        assert_eq!(
            heading_tokens("Contract [PD2] [1] 25.11.2026"),
            vec!["contract"]
        );
        assert_eq!(
            heading_tokens("İSTANBUL ① ² ³ [12] λ = 2x + 3"),
            vec!["istanbul"]
        );
    }

    #[test]
    fn tokenizer_strips_dates_section_numbers_and_formula_noise() {
        assert_eq!(
            heading_tokens("Şekil 2.3: Sözleşme akışı"),
            vec!["sözleşme", "akışı"]
        );
        assert_eq!(
            heading_tokens("IV. Bölüm - 25 Kasım 2026 Pazartesi"),
            Vec::<String>::new()
        );
        assert_eq!(
            heading_tokens("O(n log n) karmaşıklığı"),
            vec!["karmaşıklığı"]
        );
        assert_eq!(heading_tokens("H₂O ve x²"), vec!["h2o"]);
        assert_eq!(heading_tokens("x² + y²"), Vec::<String>::new());
        assert_eq!(
            heading_tokens("1957 - FORTRAN 1959 - COBOL, ALGOL 1962 - SIMULA"),
            vec!["fortran", "cobol", "algol", "simula"]
        );
        assert_eq!(
            heading_tokens("B6.4 Bağlama kavramı"),
            vec!["bağlama", "kavramı"]
        );
    }

    #[test]
    fn corpus_is_global_unique_and_uses_all_headings() {
        let mut rows = vec![
            row("A", 1, "Alpha"),
            row("B", 1, " alpha "),
            row("A", 2, "Alpha Beta"),
            row("B", 2, "Gamma"),
        ];
        for index in 0..301 {
            rows.push(row("A", index + 3, &format!("Heading {index}")));
        }
        let corpus = HeadingCorpus::new(&rows);
        assert_eq!(corpus.documents.len(), 304);
        assert_eq!(corpus.document_frequency.get("alpha"), Some(&2));
        assert_eq!(corpus.document_frequency.get("beta"), Some(&1));
        assert_eq!(cluster_label(&rows, &[2], &corpus, "tr", 1), "beta, alpha");
    }

    #[test]
    fn labels_take_three_terms_with_alphabetical_ties() {
        let rows = vec![row("A", 1, "Zeta Beta Alpha Gamma")];
        let corpus = HeadingCorpus::new(&rows);
        assert_eq!(
            cluster_label(&rows, &[0], &corpus, "tr", 1),
            "alpha, beta, gamma"
        );
    }

    #[test]
    fn empty_term_clusters_use_localized_numbered_fallback() {
        let rows = vec![row("A", 1, "1. 25 Kasım 2026 [PD2, s. 6]")];
        let corpus = HeadingCorpus::new(&rows);
        assert_eq!(cluster_label(&rows, &[0], &corpus, "tr", 2), "Konu 2");
        assert_eq!(cluster_label(&rows, &[0], &corpus, "en", 3), "Topic 3");
    }

    #[test]
    fn heading_fallback_keeps_unlabelled_headings_in_a_localized_cluster() {
        let mut inventory = inventory();
        inventory.sources[0].headings = vec![
            Heading {
                heading: "1. 25 Kasım 2026 [PD2, s. 6]".to_string(),
                page: 1,
                level: Some(2),
                block_id: None,
            },
            Heading {
                heading: "λ = 2x + 3\u{E000}".to_string(),
                page: 2,
                level: Some(2),
                block_id: None,
            },
        ];
        let formula = "λ = 2x + 3\u{E000}";
        assert_eq!(formula_cut(formula), Some(0));
        assert_eq!(strip_citations_and_formulas(formula).trim(), "");
        assert_eq!(heading_tokens(formula), Vec::<String>::new());
        let report = topic_report(&inventory, 1, None).expect("report");
        assert_eq!(report.topics.len(), 1);
        assert_eq!(report.topics[0].term, "Konu 1");
        assert_eq!(report.topics[0].headings.len(), 2);
        let english =
            topic_report_with_language(&inventory, 1, None, Some("en")).expect("english report");
        assert_eq!(english.topics[0].term, "Topic 1");
    }

    #[test]
    fn model_cluster_membership_is_unchanged_by_labeling() {
        let rows = vec![
            row("A", 1, "Contract Terms"),
            row("B", 1, "Contract Remedies"),
            row("A", 2, "Data Structures"),
        ];
        let clusters = cluster_headings(&rows, 2, &FakeEmbedder).expect("clusters");
        assert_eq!(clusters, vec![vec![0, 1], vec![2]]);
        let corpus = HeadingCorpus::new(&rows);
        let topics = label_clusters(&rows, &clusters, &corpus, "en");
        assert_eq!(topics[0].headings, rows[..2]);
        assert_eq!(topics[1].headings, rows[2..]);
        assert_eq!(topics[0].term, "contract, remedies, terms");
    }

    #[test]
    fn explicit_language_overrides_detection() {
        let report = topic_report_with_language(&inventory(), 2, None, Some("en")).expect("report");
        assert_eq!(report.label_language, "en");
        let fallback = heading_term_report_with_language(&inventory(), 2, None, Some("EN"));
        assert_eq!(fallback.label_language, "en");
    }

    #[test]
    fn cache_rejects_old_versions_and_stale_model_or_k() {
        let value = serde_json::json!({
            "inventory_digest": "d",
            "model_signature": "m",
            "k": 2,
            "label_source": TOPIC_LABEL_SOURCE,
            "labeler_version": TOPIC_LABELER_VERSION,
            "tokenizer_version": TOPIC_TOKENIZER_VERSION,
            "stopwords_version": TOPIC_STOPWORDS_VERSION,
            "label_language": "tr",
            "cache_version": TOPIC_CACHE_VERSION,
        });
        assert!(cache_matches(&value, "d", Some("m"), 2));
        assert!(!cache_matches(&value, "d", Some("other"), 2));
        assert!(!cache_matches(&value, "d", Some("m"), 3));

        let mut old = value.clone();
        old.as_object_mut()
            .expect("object")
            .remove("labeler_version");
        assert!(!cache_matches(&old, "d", Some("m"), 2));
        for field in [
            "label_source",
            "labeler_version",
            "tokenizer_version",
            "stopwords_version",
            "cache_version",
        ] {
            let mut stale = value.clone();
            stale[field] = serde_json::json!("stale");
            assert!(!cache_matches(&stale, "d", Some("m"), 2), "{field}");
        }
    }
}
