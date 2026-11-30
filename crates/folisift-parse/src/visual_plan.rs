//! Shared visual plan, seed, apply and review workflow.
//!
//! CLI and MCP call these functions so a draft produced by one surface can be
//! applied or reviewed by the other. A seed is always evidence-derived and
//! un-reviewed: it never materializes an asset, executes D2 or claims a human
//! decision. Applying a seed preserves the `seed` origin and merges candidate
//! reviews; only an explicit review can mark a candidate as human-reviewed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use serde_json::{Value, json};

use crate::error::Result;
use crate::inventory::Inventory;
use crate::visual_audit::{
    CandidateReview, DECISIONS, ReviewUpdate, VISUAL_AUDIT_SCHEMA_VERSION, VisualAudit,
    VisualEntry, figure_gate,
};
use crate::visual_candidates::{CandidateStoreSnapshot, VisualCandidate};

pub const SEED_ORIGIN: &str = "seed";
pub const SEED_PAGE_SCOPE: &str = "page";
pub const SEED_CANDIDATE_SCOPE: &str = "candidate";
pub const SEED_REVIEW_STATUS: &str = "pending";
pub const DEFAULT_MIN_SCORE: u32 = 30;

/// Source-qualified page key used by the plan, seed and review surfaces.
pub fn page_key(source: &str, page: usize) -> String {
    format!("{source}:{page}")
}

fn split_page_key(key: &str) -> Option<(&str, usize)> {
    let (source, page) = key.rsplit_once(':')?;
    Some((source, page.parse().ok()?))
}

fn inventory_digest(inventory: &Inventory, source: &str) -> Option<String> {
    inventory
        .sources
        .iter()
        .find(|item| item.filename.trim_end_matches(".pdf") == source)
        .and_then(|item| item.source_digest.clone())
}

/// Decision suggested by the evidence attached to one candidate.
///
/// The v6 contract requires distinct drafts: text/low-text becomes `describe`,
/// a real table becomes `native_table`, an exact chart becomes `embed_crop`
/// without an invented asset, and a D2 schematic becomes `redraw` without an
/// invented asset.
pub fn suggested_decision(candidate: &VisualCandidate) -> &'static str {
    if candidate.reconstruction.kind == "table" || candidate.content_class == "table" {
        "native_table"
    } else if matches!(
        candidate.reconstruction.kind.as_str(),
        "d2_schematic" | "d2_concept"
    ) {
        "redraw"
    } else if candidate.content_class == "chart" && candidate.reconstruction.kind == "unique" {
        "embed_crop"
    } else if candidate.reconstruction.kind == "text" || candidate.content_class == "text" {
        "describe"
    } else {
        match candidate.suggested.as_str() {
            "native_table" => "native_table",
            "redraw" => "redraw",
            "embed_crop" => "embed_crop",
            "embed_image" => "embed_image",
            _ => "describe",
        }
    }
}

fn decision_rank(decision: &str) -> u8 {
    match decision {
        "native_table" => 4,
        "redraw" => 3,
        "embed_crop" | "embed_image" => 2,
        "describe" => 1,
        _ => 0,
    }
}

pub fn seed_reason(decision: &str) -> String {
    match decision {
        "native_table" => "native table evidence; transcribe the extracted rows".to_string(),
        "redraw" => "D2 schematic evidence; redraw qualitatively, invent no values".to_string(),
        "embed_crop" => {
            "exact chart evidence; embed a faithful source crop, no asset in seed".to_string()
        }
        "embed_image" => "native image evidence; verify the source image before use".to_string(),
        _ => "low-text or text reconstruction; describe from the source page".to_string(),
    }
}

fn candidate_extra(candidate: &VisualCandidate) -> BTreeMap<String, Value> {
    let mut extra = BTreeMap::new();
    extra.insert("content_class".to_string(), json!(candidate.content_class));
    extra.insert("relevance".to_string(), json!(candidate.relevance.label));
    extra.insert("score".to_string(), json!(candidate.score));
    extra.insert("native".to_string(), json!(candidate.native));
    extra
}

fn empty_entry(source: &str, page: usize, decision: &str, digest: Option<String>) -> VisualEntry {
    let mut entry = VisualEntry {
        source: source.to_string(),
        page,
        decision: decision.to_string(),
        reason: Some(seed_reason(decision)),
        asset: None,
        crop: None,
        caption: None,
        alt: None,
        hash: None,
        local_only: false,
        priority: None,
        candidate_id: None,
        asset_kind: None,
        image_id: None,
        bbox: None,
        dpi: None,
        pixel_width: None,
        pixel_height: None,
        effective_dpi: None,
        relevance: None,
        reconstruction: None,
        redraw_kind: None,
        schematic_of: None,
        source_digest: digest,
        renderer: None,
        quality: None,
        quality_exception: false,
        notes: None,
        extra: BTreeMap::new(),
    };
    entry.set_provenance(
        SEED_ORIGIN,
        false,
        SEED_REVIEW_STATUS,
        None,
        None,
        SEED_PAGE_SCOPE,
    );
    entry
}

/// The read-only expected/candidate report plus the evidence-derived drafts.
#[derive(Debug, Clone)]
pub struct VisualPlan {
    pub expected_pages: Vec<String>,
    pub page_drafts: Vec<VisualEntry>,
    pub candidate_reviews: Vec<CandidateReview>,
    /// Core/table candidate ids derived from a fresh manifest.
    pub candidate_ids: BTreeSet<String>,
    pub basis: &'static str,
    /// Stale scorer/schema/source digest or a corrupt canonical manifest.
    pub freshness_issues: Vec<String>,
    pub warnings: Vec<String>,
}

/// Build the expected set with the documented precedence: a fresh candidate
/// manifest supplies low-text ∪ core/table pages; a stale or absent manifest
/// falls back to layout figure/table pages. Intentional pages are page numbers
/// and are excluded on every source — they are never attributed to one source.
pub fn build_plan(
    guide_dir: &Path,
    inventory: &Inventory,
    store: &CandidateStoreSnapshot,
    intentional_pages: &[usize],
    min_score: u32,
) -> VisualPlan {
    let gate = figure_gate(guide_dir, inventory, intentional_pages, min_score);
    build_plan_inner(
        guide_dir,
        inventory,
        store,
        gate,
        &|_, page| intentional_pages.contains(&page),
        min_score,
    )
}

/// Build a plan with source-qualified intentional-page exemptions.
pub fn build_plan_with_keys(
    guide_dir: &Path,
    inventory: &Inventory,
    store: &CandidateStoreSnapshot,
    intentional_keys: &[String],
    min_score: u32,
) -> VisualPlan {
    let gate = crate::visual_audit::figure_gate_with_keys(
        guide_dir,
        inventory,
        intentional_keys,
        min_score,
    );
    build_plan_inner(
        guide_dir,
        inventory,
        store,
        gate,
        &|source, page| intentional_keys.contains(&page_key(source, page)),
        min_score,
    )
}

fn build_plan_inner(
    _guide_dir: &Path,
    inventory: &Inventory,
    store: &CandidateStoreSnapshot,
    gate: crate::visual_audit::FigureGate,
    intentional: &dyn Fn(&str, usize) -> bool,
    min_score: u32,
) -> VisualPlan {
    let mut expected = BTreeSet::new();
    for source in &inventory.sources {
        let id = source.filename.trim_end_matches(".pdf");
        for page in &source.low_text_pages {
            if intentional(id, *page) {
                continue;
            }
            expected.insert(page_key(id, *page));
        }
    }
    for (source, page) in &gate.pages {
        expected.insert(page_key(source, *page));
    }

    let mut freshness_issues = Vec::new();
    if let Some(stale) = &gate.stale {
        freshness_issues.push(stale.clone());
    }
    if let Some(error) = &gate.error {
        freshness_issues.push(format!("candidate manifest is corrupt: {error}"));
    }
    let mut warnings = Vec::new();
    if let Some(warning) = &gate.index_warning {
        warnings.push(warning.clone());
    }

    let mut page_evidence: HashMap<(String, usize), (String, &'static str)> = HashMap::new();
    let mut candidate_reviews = Vec::new();
    let mut candidate_ids = BTreeSet::new();
    if gate.basis == "candidates" {
        let gate_candidates: BTreeSet<_> = gate.candidates.iter().cloned().collect();
        for source in &store.manifest.sources {
            let digest = inventory_digest(inventory, &source.source)
                .or_else(|| Some(source.source_digest.clone()));
            for candidate in &source.candidates {
                if candidate.score < min_score {
                    continue;
                }
                let decision = suggested_decision(candidate);
                let key = (candidate.source.clone(), candidate.page);
                let replace = page_evidence
                    .get(&key)
                    .is_none_or(|(_, previous)| decision_rank(decision) > decision_rank(previous));
                if replace {
                    page_evidence.insert(key, (candidate.id.clone(), decision));
                }
                if gate_candidates.contains(&(
                    source.source.clone(),
                    candidate.page,
                    candidate.id.clone(),
                )) {
                    candidate_ids.insert(candidate.id.clone());
                    candidate_reviews.push(CandidateReview {
                        source: candidate.source.clone(),
                        page: candidate.page,
                        candidate_id: candidate.id.clone(),
                        bbox: candidate.bbox,
                        reconstruction: candidate.reconstruction.kind.clone(),
                        suggested_decision: decision.to_string(),
                        decision: None,
                        reason: seed_reason(decision),
                        origin: SEED_ORIGIN.to_string(),
                        reviewed: false,
                        review_status: SEED_REVIEW_STATUS.to_string(),
                        reviewed_by: None,
                        reviewed_at: None,
                        source_digest: digest.clone(),
                        candidate_scope: SEED_CANDIDATE_SCOPE.to_string(),
                        asset: None,
                        hash: None,
                        quality: None,
                        extra: candidate_extra(candidate),
                    });
                }
            }
        }
    }

    let keys = expected.into_iter().collect::<Vec<_>>();
    let page_drafts = keys
        .iter()
        .filter_map(|key| {
            let (source, page) = split_page_key(key)?;
            let decision = page_evidence
                .get(&(source.to_string(), page))
                .map(|(_, decision)| *decision)
                .unwrap_or("describe");
            Some(empty_entry(
                source,
                page,
                decision,
                inventory_digest(inventory, source),
            ))
        })
        .collect();

    VisualPlan {
        expected_pages: keys,
        page_drafts,
        candidate_reviews,
        candidate_ids,
        basis: gate.basis,
        freshness_issues,
        warnings,
    }
}

/// A read-only report for the `plan` action.
pub fn plan_report(guide: &str, plan: &VisualPlan) -> Value {
    json!({
        "guide": guide,
        "expected_pages": plan.expected_pages.len(),
        "candidate_reviews": plan.candidate_reviews.len(),
        "basis": plan.basis,
        "freshness_issues": plan.freshness_issues,
        "warnings": plan.warnings,
        "pages": plan.expected_pages.iter().take(20).collect::<Vec<_>>(),
    })
}

/// The schema-2 seed draft written by the `seed` action.
pub fn seed_audit(plan: &VisualPlan) -> VisualAudit {
    VisualAudit {
        schema_version: VISUAL_AUDIT_SCHEMA_VERSION,
        source_pages: plan.page_drafts.clone(),
        candidate_reviews: plan.candidate_reviews.clone(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyOutcome {
    pub applied: bool,
    pub pages: usize,
    pub candidate_reviews: usize,
    /// Drafts that need an asset before they can become official entries.
    pub pending: Vec<String>,
    pub issues: Vec<String>,
}

impl ApplyOutcome {
    fn rejected(issues: Vec<String>) -> Self {
        Self {
            applied: false,
            pages: 0,
            candidate_reviews: 0,
            pending: Vec::new(),
            issues,
        }
    }
}

fn draft_needs_asset(decision: &str, entry: &VisualEntry) -> bool {
    if entry
        .asset
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
    {
        return false;
    }
    match decision {
        "embed_crop" | "embed_image" => entry.hash.is_none(),
        "redraw" | "redraw_figure" | "redraw_table" => true,
        _ => false,
    }
}

/// Validate and merge a seed into the official audit.
///
/// Freshness (scorer/schema/source digest and expected-set membership) and
/// provenance are hard failures. Drafts whose asset is not materialized stay
/// pending in the seed and are never copied into the official audit.
pub fn apply_seed(
    official_path: &Path,
    seed: &VisualAudit,
    inventory: &Inventory,
    plan: &VisualPlan,
    dry_run: bool,
) -> Result<ApplyOutcome> {
    let mut issues = plan.freshness_issues.clone();
    let expected: BTreeSet<_> = plan.expected_pages.iter().cloned().collect();
    for entry in &seed.source_pages {
        let key = page_key(&entry.source, entry.page);
        if !expected.contains(&key) {
            issues.push(format!("stale seed page: {key}"));
        }
        if entry.candidate_scope() != Some(SEED_PAGE_SCOPE) {
            issues.push(format!("{key}: seed page needs page candidate_scope"));
        }
        if entry.origin() != Some(SEED_ORIGIN) && entry.origin() != Some("manual") {
            issues.push(format!("{key}: seed page needs seed provenance origin"));
        }
        let Some(digest) = entry.source_digest.as_deref() else {
            issues.push(format!("{key}: seed page needs source_digest"));
            continue;
        };
        if let Some(actual) = inventory_digest(inventory, &entry.source)
            && actual != digest
        {
            issues.push(format!("{key}: seed page has a stale source digest"));
        }
    }
    for review in &seed.candidate_reviews {
        let key = format!("{}:{}:{}", review.source, review.page, review.candidate_id);
        if !plan.candidate_ids.contains(&review.candidate_id) {
            issues.push(format!("stale seed candidate: {key}"));
        }
        if review.origin != SEED_ORIGIN {
            issues.push(format!(
                "{key}: seed candidate needs seed provenance origin"
            ));
        }
        if review.candidate_scope != SEED_CANDIDATE_SCOPE {
            issues.push(format!("{key}: seed candidate needs candidate scope"));
        }
        let Some(digest) = review.source_digest.as_deref() else {
            issues.push(format!("{key}: seed candidate needs source_digest"));
            continue;
        };
        if let Some(actual) = inventory_digest(inventory, &review.source)
            && actual != digest
        {
            issues.push(format!("{key}: seed candidate has a stale source digest"));
        }
        if !DECISIONS.contains(&review.suggested_decision.as_str()) {
            issues.push(format!("{key}: unknown suggested decision"));
        }
    }
    if !issues.is_empty() {
        return Ok(ApplyOutcome::rejected(issues));
    }

    let mut pending = Vec::new();
    let mut ready = Vec::new();
    for entry in &seed.source_pages {
        if draft_needs_asset(&entry.decision, entry) {
            pending.push(page_key(&entry.source, entry.page));
        } else {
            ready.push(entry.clone());
        }
    }
    if !dry_run {
        VisualAudit::merge_drafts(official_path, &ready, &seed.candidate_reviews)?;
    }
    Ok(ApplyOutcome {
        applied: !dry_run,
        pages: ready.len(),
        candidate_reviews: seed.candidate_reviews.len(),
        pending,
        issues: Vec::new(),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewOutcome {
    pub reviewed: usize,
    pub issues: Vec<String>,
}

impl ReviewOutcome {
    fn rejected(issues: Vec<String>) -> Self {
        Self {
            reviewed: 0,
            issues,
        }
    }
}

/// Convert a review item from CLI/MCP input into a typed update.
pub fn review_update(item: &Value, reviewer: &str, reviewed_at: &str) -> Option<ReviewUpdate> {
    let candidate_id = item["candidate_id"]
        .as_str()
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);
    let decision = item["decision"].as_str().unwrap_or_default();
    let reason = item["reason"].as_str().unwrap_or_default();
    if decision.is_empty() || reason.is_empty() {
        return None;
    }
    let key = item["page_key"].as_str().unwrap_or_default();
    let (from_key_source, from_key_page) = split_page_key(key).unwrap_or(("", 0));
    let source = item["source"]
        .as_str()
        .filter(|value| !value.is_empty())
        .unwrap_or(from_key_source);
    let page = item["page"]
        .as_u64()
        .map(|value| value as usize)
        .unwrap_or(from_key_page);
    if source.is_empty() || page == 0 {
        return None;
    }
    Some(ReviewUpdate {
        source: source.to_string(),
        page,
        candidate_id,
        decision: decision.to_string(),
        reason: reason.to_string(),
        reviewed_by: reviewer.to_string(),
        reviewed_at: reviewed_at.to_string(),
    })
}

/// Review must carry explicit human provenance and must never operate on a
/// stale inventory, scorer or source digest.
pub fn review_candidates(
    official_path: &Path,
    items: &[Value],
    reviewer: &str,
    reviewed_at: &str,
    inventory: &Inventory,
    plan: &VisualPlan,
    dry_run: bool,
) -> Result<ReviewOutcome> {
    if items.is_empty() || reviewer.trim().is_empty() || reviewed_at.trim().is_empty() {
        return Ok(ReviewOutcome::rejected(vec![
            "review needs items, reviewer and reviewed_at provenance".to_string(),
        ]));
    }
    let mut issues = plan.freshness_issues.clone();
    if !official_path.is_file() {
        issues.push("visual audit missing; seed and apply it before review".to_string());
    }
    let updates = items
        .iter()
        .filter_map(|item| review_update(item, reviewer, reviewed_at))
        .collect::<Vec<_>>();
    if updates.len() != items.len() {
        issues.push(
            "every review item needs source/page, decision and reason; candidate_id is optional for page entries".to_string(),
        );
    }
    if !issues.is_empty() {
        return Ok(ReviewOutcome::rejected(issues));
    }
    let audit = VisualAudit::load(official_path)?;
    for update in &updates {
        let label = update
            .candidate_id
            .clone()
            .unwrap_or_else(|| page_key(&update.source, update.page));
        let digest = match &update.candidate_id {
            Some(candidate_id) => {
                let Some(review) = audit.candidate_reviews.iter().find(|review| {
                    review.source == update.source
                        && review.page == update.page
                        && &review.candidate_id == candidate_id
                }) else {
                    issues.push(format!("candidate not found: {label}"));
                    continue;
                };
                review.source_digest.as_deref()
            }
            None => {
                let Some(entry) = audit
                    .source_pages
                    .iter()
                    .find(|entry| entry.source == update.source && entry.page == update.page)
                else {
                    issues.push(format!("page entry not found: {label}"));
                    continue;
                };
                entry.source_digest.as_deref()
            }
        };
        if let Some(digest) = digest
            && let Some(actual) = inventory_digest(inventory, &update.source)
            && actual != digest
        {
            issues.push(format!("{label}: stale review source digest"));
        }
        if !DECISIONS.contains(&update.decision.as_str()) {
            issues.push(format!("{label}: unknown decision"));
        }
    }
    if !issues.is_empty() {
        return Ok(ReviewOutcome::rejected(issues));
    }
    let reviewed = if dry_run {
        updates.len()
    } else {
        VisualAudit::apply_reviews(official_path, &updates)?
    };
    Ok(ReviewOutcome {
        reviewed,
        issues: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::{Inventory, PageRow, SourceInventory, Totals};
    use crate::visual_audit::manifest_stale_reason;
    use crate::visual_candidates::SCORER_VERSION;
    use crate::visual_candidates::{
        CandidateContext, CandidateManifest, CandidateSource, Reconstruction, Relevance,
    };

    fn rect() -> crate::layout::Rect {
        crate::layout::Rect {
            x: 10.0,
            y: 10.0,
            width: 100.0,
            height: 80.0,
        }
    }

    fn candidate(
        id: &str,
        page: usize,
        class: &str,
        reconstruction: &str,
        suggested: &str,
    ) -> VisualCandidate {
        VisualCandidate {
            id: id.to_string(),
            source: "PD0".to_string(),
            page,
            kind: "figure".to_string(),
            bbox: rect(),
            page_width: 595.0,
            page_height: 842.0,
            area_ratio: 0.2,
            native: false,
            image_id: None,
            pixel_width: None,
            pixel_height: None,
            format: None,
            vector_primitives: 4,
            text_inside_chars: 0,
            heading: None,
            caption_seed: None,
            context: CandidateContext {
                before: String::new(),
                after: String::new(),
                inside: String::new(),
            },
            group_id: None,
            group_members: 1,
            series: None,
            series_index: None,
            content_class: class.to_string(),
            relevance: Relevance {
                label: "core".to_string(),
                confidence: "high".to_string(),
            },
            reconstruction: Reconstruction {
                kind: reconstruction.to_string(),
                confidence: "high".to_string(),
                reasons: Vec::new(),
            },
            score: 90,
            score_parts: BTreeMap::new(),
            signals: Vec::new(),
            penalties: Vec::new(),
            suggested: suggested.to_string(),
            confidence: "high".to_string(),
            recommended_width_percent: 90,
            effective_dpi: None,
            review_mode: "inspect".to_string(),
            reason: "test".to_string(),
        }
    }

    fn inventory(pages: usize, low: &[usize]) -> Inventory {
        Inventory {
            generated_at: String::new(),
            low_text_threshold: 120,
            sources: vec![SourceInventory {
                path: "sources/PD0.pdf".to_string(),
                filename: "PD0.pdf".to_string(),
                title: "PD0".to_string(),
                pages,
                chars: 0,
                words: 0,
                low_text_threshold: 120,
                source_digest: Some("digest-v1".to_string()),
                low_text_pages: low.to_vec(),
                headings: Vec::new(),
                layout: None,
                sections: Vec::new(),
                page_map: low
                    .iter()
                    .map(|page| PageRow {
                        page: *page,
                        first_line: String::new(),
                        chars: 0,
                        low_text: true,
                        blocks: 0,
                        headings: 0,
                        tables: 0,
                    })
                    .collect(),
            }],
            totals: Totals {
                pages,
                words: 0,
                low_text_pages: low.len(),
            },
        }
    }

    fn store(candidates: Vec<VisualCandidate>) -> CandidateStoreSnapshot {
        CandidateStoreSnapshot {
            manifest: CandidateManifest {
                schema_version: crate::visual_candidates::CANDIDATE_MANIFEST_SCHEMA_VERSION,
                scorer_version: SCORER_VERSION,
                generated_from: "test".to_string(),
                sources: vec![CandidateSource {
                    source: "PD0".to_string(),
                    source_digest: "digest-v1".to_string(),
                    pages: 10,
                    candidates,
                }],
            },
            storage: crate::visual_candidates::CandidateStorage::LegacyIndex,
            index_status: crate::visual_candidates::CandidateIndexStatus::Current,
        }
    }

    fn write_store(root: &Path, store: &CandidateStoreSnapshot) {
        let path = root.join("data/visual-candidates.json");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("data dir");
        store.manifest.write(&path).expect("write candidate index");
    }

    #[test]
    fn seed_decisions_follow_evidence() {
        assert_eq!(
            suggested_decision(&candidate("t", 1, "table", "table", "native_table")),
            "native_table"
        );
        assert_eq!(
            suggested_decision(&candidate("s", 2, "diagram", "d2_schematic", "redraw")),
            "redraw"
        );
        assert_eq!(
            suggested_decision(&candidate("c", 3, "chart", "unique", "embed_crop")),
            "embed_crop"
        );
        assert_eq!(
            suggested_decision(&candidate("x", 4, "text", "text", "skip")),
            "describe"
        );
    }

    #[test]
    fn plan_builds_distinct_page_drafts_and_candidate_reviews() {
        let dir = tempfile::tempdir().expect("tempdir");
        let inv = inventory(10, &[1, 5]);
        let candidates = vec![
            candidate("PD0:p1:b0", 1, "table", "table", "native_table"),
            candidate("PD0:p2:b0", 2, "chart", "unique", "embed_crop"),
            candidate("PD0:p2:b1", 2, "diagram", "d2_schematic", "redraw"),
            candidate("PD0:p3:b0", 3, "text", "text", "describe"),
        ];
        let store = store(candidates);
        write_store(dir.path(), &store);
        let plan = build_plan(dir.path(), &inv, &store, &[], DEFAULT_MIN_SCORE);
        assert_eq!(plan.basis, "candidates");
        assert!(
            plan.freshness_issues.is_empty(),
            "{:?}",
            plan.freshness_issues
        );
        let by_page = |page: usize| {
            plan.page_drafts
                .iter()
                .find(|entry| entry.page == page)
                .expect("page draft")
        };
        assert_eq!(by_page(1).decision, "native_table");
        assert_eq!(by_page(2).decision, "redraw");
        assert_eq!(by_page(3).decision, "describe");
        assert_eq!(by_page(5).decision, "describe");
        assert_eq!(plan.candidate_reviews.len(), 4);
        assert!(plan.candidate_reviews.iter().all(|review| {
            review.origin == SEED_ORIGIN
                && review.candidate_scope == SEED_CANDIDATE_SCOPE
                && !review.reviewed
                && review.source_digest.as_deref() == Some("digest-v1")
                && matches!(
                    review.suggested_decision.as_str(),
                    "native_table" | "embed_crop" | "redraw" | "describe"
                )
        }));
        assert!(plan.page_drafts.iter().all(|entry| {
            entry.origin() == Some(SEED_ORIGIN)
                && entry.candidate_scope() == Some(SEED_PAGE_SCOPE)
                && !entry.reviewed()
                && entry.source_digest.as_deref() == Some("digest-v1")
        }));
    }

    #[test]
    fn intentional_pages_are_excluded_on_every_source() {
        let dir = tempfile::tempdir().expect("tempdir");
        let inv = inventory(10, &[1, 2]);
        let store = store(vec![candidate(
            "PD0:p2:b0",
            2,
            "chart",
            "unique",
            "embed_crop",
        )]);
        write_store(dir.path(), &store);
        let plan = build_plan(dir.path(), &inv, &store, &[2], DEFAULT_MIN_SCORE);
        assert!(!plan.expected_pages.contains(&"PD0:2".to_string()));
        assert!(plan.expected_pages.contains(&"PD0:1".to_string()));
        assert!(plan.candidate_reviews.is_empty());
    }

    #[test]
    fn apply_preserves_seed_origin_merges_reviews_and_skips_incomplete_embeds() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("visual-audit.json");
        let inv = inventory(10, &[1, 2, 3]);
        let store = store(vec![
            candidate("PD0:p1:b0", 1, "table", "table", "native_table"),
            candidate("PD0:p2:b0", 2, "chart", "unique", "embed_crop"),
            candidate("PD0:p3:b0", 3, "text", "text", "describe"),
        ]);
        write_store(dir.path(), &store);
        let plan = build_plan(dir.path(), &inv, &store, &[], DEFAULT_MIN_SCORE);
        let seed = seed_audit(&plan);
        let outcome = apply_seed(&path, &seed, &inv, &plan, false).expect("apply");
        assert!(outcome.applied, "{:?}", outcome);
        assert_eq!(outcome.pending, vec!["PD0:2"]);
        assert_eq!(outcome.candidate_reviews, 3);
        let official = VisualAudit::load(&path).expect("official");
        assert_eq!(official.source_pages.len(), 2);
        assert!(
            official
                .source_pages
                .iter()
                .all(|entry| { entry.origin() == Some(SEED_ORIGIN) && !entry.reviewed() })
        );
        assert_eq!(official.candidate_reviews.len(), 3);
        assert!(
            official
                .candidate_reviews
                .iter()
                .all(|review| review.origin == SEED_ORIGIN && !review.reviewed)
        );
    }

    #[test]
    fn apply_rejects_stale_source_digest_and_stale_pages() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("visual-audit.json");
        let inv = inventory(10, &[1]);
        let store = store(vec![candidate(
            "PD0:p1:b0",
            1,
            "table",
            "table",
            "native_table",
        )]);
        write_store(dir.path(), &store);
        let plan = build_plan(dir.path(), &inv, &store, &[], DEFAULT_MIN_SCORE);
        let mut seed = seed_audit(&plan);
        seed.source_pages[0].source_digest = Some("old-digest".to_string());
        let outcome = apply_seed(&path, &seed, &inv, &plan, false).expect("apply");
        assert!(!outcome.applied);
        assert!(
            outcome
                .issues
                .iter()
                .any(|issue| issue.contains("stale source digest"))
        );
        assert!(!path.exists());

        let mut seed = seed_audit(&plan);
        seed.source_pages.push(empty_entry(
            "PD0",
            4,
            "describe",
            Some("digest-v1".to_string()),
        ));
        let outcome = apply_seed(&path, &seed, &inv, &plan, false).expect("apply");
        assert!(!outcome.applied);
        assert!(
            outcome
                .issues
                .iter()
                .any(|issue| issue.contains("stale seed page"))
        );
    }

    #[test]
    fn apply_rejects_stale_scorer_and_inventory() {
        let dir = tempfile::tempdir().expect("tempdir");
        let inv = inventory(10, &[1]);
        let mut store = store(vec![candidate(
            "PD0:p1:b0",
            1,
            "table",
            "table",
            "native_table",
        )]);
        store.manifest.scorer_version = SCORER_VERSION + 1;
        assert!(manifest_stale_reason(&store.manifest, &inv).is_some());
        write_store(dir.path(), &store);
        let plan = build_plan(dir.path(), &inv, &store, &[], DEFAULT_MIN_SCORE);
        assert!(!plan.freshness_issues.is_empty());
        let outcome = apply_seed(
            &dir.path().join("visual-audit.json"),
            &seed_audit(&plan),
            &inv,
            &plan,
            false,
        )
        .expect("apply");
        assert!(!outcome.applied);
        assert!(outcome.issues.iter().any(|issue| issue.contains("scorer")));
    }

    #[test]
    fn review_requires_provenance_is_stale_safe_and_marks_reviewed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("visual-audit.json");
        let inv = inventory(10, &[1, 2]);
        let store = store(vec![
            candidate("PD0:p1:b0", 1, "table", "table", "native_table"),
            candidate("PD0:p2:b0", 2, "text", "text", "describe"),
        ]);
        write_store(dir.path(), &store);
        let plan = build_plan(dir.path(), &inv, &store, &[], DEFAULT_MIN_SCORE);
        apply_seed(&path, &seed_audit(&plan), &inv, &plan, false).expect("apply");

        let item = json!({
            "source": "PD0",
            "page": 2,
            "candidate_id": "PD0:p2:b0",
            "decision": "describe",
            "reason": "human verified the text block",
        });
        let missing = review_candidates(
            &path,
            std::slice::from_ref(&item),
            "",
            "",
            &inv,
            &plan,
            false,
        )
        .expect("review");
        assert_eq!(missing.reviewed, 0);
        assert!(
            missing
                .issues
                .iter()
                .any(|issue| issue.contains("provenance"))
        );

        let reviewed = review_candidates(
            &path,
            &[item],
            "reviewer",
            "2026-11-27T00:00:00Z",
            &inv,
            &plan,
            false,
        )
        .expect("review");
        assert_eq!(reviewed.reviewed, 1, "{:?}", reviewed);
        let official = VisualAudit::load(&path).expect("official");
        let review = official
            .candidate_reviews
            .iter()
            .find(|review| review.candidate_id == "PD0:p2:b0")
            .expect("review");
        assert!(review.reviewed);
        assert_eq!(review.origin, SEED_ORIGIN);
        assert_eq!(review.reviewed_by.as_deref(), Some("reviewer"));
        let validation = official.validate_with_gate(
            std::path::Path::new(""),
            &inv,
            dir.path(),
            "required",
            &[],
            DEFAULT_MIN_SCORE,
        );
        assert!(
            !validation
                .unresolved
                .iter()
                .any(|issue| issue.contains("provenance origin")),
            "{:?}",
            validation.unresolved
        );
        assert!(
            !validation
                .unresolved
                .iter()
                .any(|issue| issue.contains("PD0:2:PD0:p2:b0")),
            "{:?}",
            validation.unresolved
        );

        let mut stale = inventory(10, &[1, 2]);
        stale.sources[0].source_digest = Some("new-digest".to_string());
        write_store(dir.path(), &store);
        let stale_plan = build_plan(dir.path(), &stale, &store, &[], DEFAULT_MIN_SCORE);
        let rejected = review_candidates(
            &path,
            &[json!({
                "source": "PD0",
                "page": 1,
                "candidate_id": "PD0:p1:b0",
                "decision": "native_table",
                "reason": "ok",
            })],
            "reviewer",
            "2026-11-27T00:00:00Z",
            &inv,
            &stale_plan,
            false,
        )
        .expect("review");
        assert_eq!(rejected.reviewed, 0);
        assert!(!rejected.issues.is_empty());
    }

    #[test]
    fn source_qualified_intentional_page_exempts_only_its_source() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut inv = inventory(10, &[1, 2]);
        let mut second = inv.sources[0].clone();
        second.filename = "PD1.pdf".to_string();
        second.title = "PD1".to_string();
        second.path = "sources/PD1.pdf".to_string();
        inv.sources.push(second);
        let store = store(Vec::new());
        write_store(dir.path(), &store);
        let plan = build_plan_with_keys(
            dir.path(),
            &inv,
            &store,
            &["PD1:2".to_string()],
            DEFAULT_MIN_SCORE,
        );
        assert!(plan.expected_pages.contains(&"PD0:2".to_string()));
        assert!(!plan.expected_pages.contains(&"PD1:2".to_string()));
    }

    #[test]
    fn page_only_review_marks_the_page_entry_reviewed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("visual-audit.json");
        let inv = inventory(10, &[1]);
        let store = store(vec![candidate("PD0:p1:b0", 1, "text", "text", "describe")]);
        write_store(dir.path(), &store);
        let plan = build_plan(dir.path(), &inv, &store, &[], DEFAULT_MIN_SCORE);
        apply_seed(&path, &seed_audit(&plan), &inv, &plan, false).expect("apply");

        let outcome = review_candidates(
            &path,
            &[json!({
                "page_key": "PD0:1",
                "decision": "describe",
                "reason": "page disposition verified against the source",
            })],
            "reviewer",
            "2026-11-27T00:00:00Z",
            &inv,
            &plan,
            false,
        )
        .expect("review");
        assert_eq!(outcome.reviewed, 1, "{:?}", outcome);
        let audit = VisualAudit::load(&path).expect("official");
        let entry = audit
            .source_pages
            .iter()
            .find(|entry| entry.source == "PD0" && entry.page == 1)
            .expect("page entry");
        assert!(entry.reviewed());
        assert_eq!(entry.reviewed_by(), Some("reviewer"));
        assert_eq!(entry.review_status(), Some("reviewed"));
    }
}
