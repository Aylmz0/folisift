//! Local, review-only semantic helpers: section links, topic labels and
//! opt-in hybrid source search.

mod link;
mod model;
mod search;
mod section;
mod store;
mod topics;

use std::path::{Path, PathBuf};

use link::Result;

pub use link::Result as LinkResult;
pub use link::{Embedder, Error as LinkError, Link, LinkIndex, LinkOptions, LinkReport};

pub const DEFAULT_MODEL: &str = "potion-multilingual-128M-int8";

/// Read every stored layout artifact in a directory, sorted by source.
pub fn read_layouts(dir: &Path) -> Result<Vec<folisift_parse::SourceLayout>> {
    let mut paths = Vec::new();
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) == Some("json") {
            paths.push(path);
        }
    }
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            folisift_parse::SourceLayout::read_json(&path)
                .map_err(|error| link::Error::Parse(error.to_string()))
        })
        .collect()
}

/// Resolve the bundled model directory without any network access.
pub fn find_model_dir(workspace_root: &Path) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("FOLISIFT_MODEL_DIR") {
        let path = PathBuf::from(path);
        if path.is_dir() {
            return Some(path);
        }
    }
    let mut candidates = vec![
        workspace_root.join("data/models").join(DEFAULT_MODEL),
        workspace_root.join("models").join(DEFAULT_MODEL),
    ];
    if let Some(exe) = std::env::current_exe().ok()
        && let Some(parent) = exe.parent()
    {
        candidates.push(parent.join("models").join(DEFAULT_MODEL));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        candidates.push(home.join(".local/lib/folisift/models").join(DEFAULT_MODEL));
        candidates.push(
            home.join(".local/share/folisift/models")
                .join(DEFAULT_MODEL),
        );
    }
    if let Some(data) = std::env::var_os("XDG_DATA_HOME") {
        candidates.push(
            PathBuf::from(data)
                .join("folisift/models")
                .join(DEFAULT_MODEL),
        );
    }
    candidates.into_iter().find(|path| path.is_dir())
}
pub use model::{Model2VecEmbedder, verify_model_dir};
pub use search::{
    HYBRID_LEXICAL_WEIGHT, HYBRID_MAX_PAGE_CHARS, HYBRID_MIN_SIMILARITY, HYBRID_RANKING,
    HYBRID_SEMANTIC_WEIGHT, LEXICAL_RANKING, MODEL_UNAVAILABLE_FALLBACK, search_source_hybrid,
    search_source_hybrid_cached,
};
pub use section::{
    Section, SectionCandidate, SectionResolution, SectionResolver, read_section_alias,
    resolve_section_alias, sections_from_layout,
};
pub use store::{LINKS_SCHEMA_VERSION, read_report, write_markdown_report, write_report};
pub use topics::{
    TOPIC_CACHE_VERSION, TOPIC_LABEL_SOURCE, TOPIC_LABELER_VERSION, TOPIC_STOPWORDS_VERSION,
    TOPIC_TOKENIZER_VERSION, TopicCluster, TopicHeading, TopicReport, cache_matches,
    heading_term_report, heading_term_report_with_language, inventory_digest, model_signature,
    topic_report, topic_report_with_language,
};
