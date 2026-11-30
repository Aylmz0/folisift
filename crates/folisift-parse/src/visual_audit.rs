//! Visual-audit manifest: every low-text page needs a recorded disposition.
//!
//! The manifest is host-authored. Coverage of headings is not evidence that a
//! visual page was inspected, so the build gate requires this file for guides
//! that contain low-text pages.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use folisift_core::artifact_lock::{ArtifactLock, atomic_write};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result, io};
use crate::inventory::Inventory;
use crate::layout::Rect;
use crate::visual_candidates::{
    CANDIDATE_INDEX_PATH, CANDIDATE_MANIFEST_SCHEMA_VERSION, CANDIDATE_STORAGE_DIR,
    CandidateIndexStatus, CandidateManifest, CandidateStorage, SCORER_VERSION,
};
use crate::visual_quality::{QualityReport, inspect};

pub const VISUAL_AUDIT_SCHEMA_VERSION: u32 = 2;
pub const LEGACY_VISUAL_AUDIT_SCHEMA_VERSION: u32 = 1;
pub const DECISIONS: &[&str] = &[
    "redraw",
    "redraw_figure",
    "redraw_table",
    "native_table",
    "table",
    "embed_crop",
    "embed_image",
    "describe",
    "text",
    "decorative",
    "unreadable",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VisualAudit {
    #[serde(default = "default_schema")]
    pub schema_version: u32,
    #[serde(default)]
    pub source_pages: Vec<VisualEntry>,
    #[serde(default)]
    pub candidate_reviews: Vec<CandidateReview>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VisualEntry {
    pub source: String,
    pub page: usize,
    pub decision: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub asset: Option<String>,
    #[serde(default)]
    pub crop: Option<String>,
    #[serde(default)]
    pub caption: Option<String>,
    #[serde(default)]
    pub alt: Option<String>,
    #[serde(default)]
    pub hash: Option<String>,
    #[serde(default)]
    pub local_only: bool,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpi: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixel_width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixel_height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_dpi: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relevance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconstruction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redraw_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schematic_of: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renderer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<QualityReport>,
    #[serde(default)]
    pub quality_exception: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Candidate-level provenance is separate from the page disposition. Schema 2
/// can therefore require one review for every core/table candidate without
/// pretending that one page-level decision reviewed every visual on that page.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CandidateReview {
    pub source: String,
    pub page: usize,
    pub candidate_id: String,
    pub bbox: Rect,
    pub reconstruction: String,
    pub suggested_decision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    pub reason: String,
    #[serde(default = "default_candidate_origin")]
    pub origin: String,
    #[serde(default)]
    pub reviewed: bool,
    #[serde(default = "default_pending_status")]
    pub review_status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_digest: Option<String>,
    #[serde(default = "default_candidate_scope")]
    pub candidate_scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<QualityReport>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// An explicit human decision for one candidate review. Provenance is always
/// supplied by the caller; seed drafts never carry a reviewer identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewUpdate {
    pub source: String,
    pub page: usize,
    /// `None` targets the page entry; `Some` targets one candidate review.
    pub candidate_id: Option<String>,
    pub decision: String,
    pub reason: String,
    pub reviewed_by: String,
    pub reviewed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VisualAuditMigration {
    pub from_schema: u32,
    pub to_schema: u32,
    pub migrated_entries: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VisualAuditLoad {
    pub audit: VisualAudit,
    pub migration: Option<VisualAuditMigration>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct VisualAuditWriteReport {
    pub migration: Option<VisualAuditMigration>,
    pub backup_path: Option<PathBuf>,
}

impl VisualEntry {
    pub fn origin(&self) -> Option<&str> {
        self.extra.get("origin").and_then(Value::as_str)
    }

    pub fn reviewed(&self) -> bool {
        self.extra
            .get("reviewed")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn review_status(&self) -> Option<&str> {
        self.extra.get("review_status").and_then(Value::as_str)
    }

    pub fn reviewed_by(&self) -> Option<&str> {
        self.extra.get("reviewed_by").and_then(Value::as_str)
    }

    pub fn reviewed_at(&self) -> Option<&str> {
        self.extra.get("reviewed_at").and_then(Value::as_str)
    }

    pub fn candidate_scope(&self) -> Option<&str> {
        self.extra.get("candidate_scope").and_then(Value::as_str)
    }

    /// Set schema-2 page provenance. Legacy callers that do not supply a
    /// reviewer are normalized to pending, never silently marked reviewed.
    pub fn set_provenance(
        &mut self,
        origin: &str,
        reviewed: bool,
        review_status: &str,
        reviewed_by: Option<&str>,
        reviewed_at: Option<&str>,
        candidate_scope: &str,
    ) {
        self.extra.insert("origin".to_string(), Value::from(origin));
        self.extra
            .insert("reviewed".to_string(), Value::from(reviewed));
        self.extra
            .insert("review_status".to_string(), Value::from(review_status));
        self.extra
            .insert("candidate_scope".to_string(), Value::from(candidate_scope));
        set_optional_provenance(&mut self.extra, "reviewed_by", reviewed_by);
        set_optional_provenance(&mut self.extra, "reviewed_at", reviewed_at);
    }

    pub fn mark_reviewed(&mut self, reviewer: &str, reviewed_at: &str) {
        let scope = if self.candidate_id.is_some() {
            "candidate"
        } else {
            "page"
        };
        let origin = self.origin().unwrap_or("manual").to_string();
        self.set_provenance(
            &origin,
            true,
            "reviewed",
            Some(reviewer),
            Some(reviewed_at),
            scope,
        );
    }
}

fn set_optional_provenance(extra: &mut BTreeMap<String, Value>, key: &str, value: Option<&str>) {
    if let Some(value) = value {
        extra.insert(key.to_string(), Value::from(value));
    } else {
        extra.remove(key);
    }
}

fn default_candidate_origin() -> String {
    "candidate".to_string()
}

fn default_pending_status() -> String {
    "pending".to_string()
}

fn default_candidate_scope() -> String {
    "candidate".to_string()
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct VisualReport {
    pub low_text_pages: usize,
    pub entries: usize,
    pub redrawn: usize,
    pub redraw_figures: usize,
    pub redraw_tables: usize,
    pub native_tables: usize,
    pub tables: usize,
    pub embedded_crops: usize,
    pub embedded_images: usize,
    pub concept_diagrams: usize,
    pub schematic_diagrams: usize,
    pub text: usize,
    pub decorative: usize,
    pub unreadable: usize,
    pub figure_pages: usize,
    pub visual_gate: String,
    pub basis: String,
    pub advisory: bool,
    pub candidate_manifest: Option<String>,
    pub expected_pages: usize,
    pub missing_candidates: Vec<String>,
    pub missing: Vec<String>,
    pub missing_low_text: Vec<String>,
    pub missing_figures: Vec<String>,
    pub unresolved: Vec<String>,
    pub warnings: Vec<String>,
    pub status: String,
    /// Verdict for the configured gate: pass, warn or fail.
    pub gate_result: String,
    pub passed: bool,
}

impl VisualReport {
    /// A report for a guide where the visual gate is off and no audit exists.
    pub fn skipped(gate: &str) -> Self {
        Self {
            low_text_pages: 0,
            entries: 0,
            redrawn: 0,
            redraw_figures: 0,
            redraw_tables: 0,
            native_tables: 0,
            tables: 0,
            embedded_crops: 0,
            embedded_images: 0,
            concept_diagrams: 0,
            schematic_diagrams: 0,
            text: 0,
            decorative: 0,
            unreadable: 0,
            figure_pages: 0,
            visual_gate: gate.to_string(),
            basis: "none".to_string(),
            advisory: true,
            candidate_manifest: None,
            expected_pages: 0,
            missing_candidates: Vec::new(),
            missing: Vec::new(),
            missing_low_text: Vec::new(),
            missing_figures: Vec::new(),
            unresolved: Vec::new(),
            warnings: Vec::new(),
            status: "skipped".to_string(),
            gate_result: "warn".to_string(),
            passed: true,
        }
    }
}

impl VisualAudit {
    pub fn load(path: &Path) -> Result<Self> {
        Ok(Self::load_with_migration(path)?.audit)
    }

    /// Load schema 1 or 2. Schema 1 is migrated in memory and every migrated
    /// disposition is explicitly `legacy-unverified`; reading never writes.
    pub fn load_with_migration(path: &Path) -> Result<VisualAuditLoad> {
        let bytes = std::fs::read(path).map_err(|error| io(path, error))?;
        let mut audit: Self = serde_json::from_slice(&bytes).map_err(|source| Error::Parse {
            path: path.to_path_buf(),
            message: format!("visual audit JSON: {source}"),
        })?;
        if !matches!(
            audit.schema_version,
            LEGACY_VISUAL_AUDIT_SCHEMA_VERSION | VISUAL_AUDIT_SCHEMA_VERSION
        ) {
            return Err(Error::Parse {
                path: path.to_path_buf(),
                message: format!(
                    "visual audit schema {} is not supported; expected 1 or {VISUAL_AUDIT_SCHEMA_VERSION}",
                    audit.schema_version
                ),
            });
        }
        let migration = audit.migrate_legacy();
        Ok(VisualAuditLoad { audit, migration })
    }

    fn migrate_legacy(&mut self) -> Option<VisualAuditMigration> {
        if self.schema_version != LEGACY_VISUAL_AUDIT_SCHEMA_VERSION {
            return None;
        }
        let mut migrated_entries = 0;
        for entry in &mut self.source_pages {
            let scope = if entry.candidate_id.is_some() {
                "candidate"
            } else {
                "page"
            };
            entry.set_provenance("legacy", false, "legacy-unverified", None, None, scope);
            migrated_entries += 1;
        }
        for review in &mut self.candidate_reviews {
            review.origin = "legacy".to_string();
            review.reviewed = false;
            review.review_status = "legacy-unverified".to_string();
            review.reviewed_by = None;
            review.reviewed_at = None;
            review.candidate_scope = "candidate".to_string();
            migrated_entries += 1;
        }
        self.schema_version = VISUAL_AUDIT_SCHEMA_VERSION;
        Some(VisualAuditMigration {
            from_schema: LEGACY_VISUAL_AUDIT_SCHEMA_VERSION,
            to_schema: VISUAL_AUDIT_SCHEMA_VERSION,
            migrated_entries,
        })
    }

    /// Load and validate a manifest, with a single error surface for build
    /// gates. The caller supplies the guide directory so asset containment is
    /// resolved against the actual bundle.
    pub fn load_and_validate(
        path: &Path,
        inventory: &Inventory,
        guide_dir: &Path,
    ) -> Result<VisualReport> {
        Self::load_and_validate_with(path, inventory, guide_dir, false)
    }

    pub fn load_and_validate_with(
        path: &Path,
        inventory: &Inventory,
        guide_dir: &Path,
        include_figures: bool,
    ) -> Result<VisualReport> {
        if !path.is_file() {
            return Err(Error::Parse {
                path: path.to_path_buf(),
                message: "visual audit missing; create it with one decision per low-text page"
                    .to_string(),
            });
        }
        let audit = Self::load(path)?;
        let report = audit.validate_with(path, inventory, guide_dir, include_figures);
        if report.passed {
            Ok(report)
        } else {
            Err(Error::Parse {
                path: path.to_path_buf(),
                message: format!(
                    "visual audit failed: missing {:?}, unresolved {:?}",
                    report.missing, report.unresolved
                ),
            })
        }
    }

    /// Validate dispositions against the source inventory and guide assets.
    pub fn validate(&self, inventory: &Inventory, guide_dir: &Path) -> VisualReport {
        self.validate_with(Path::new(""), inventory, guide_dir, false)
    }

    pub fn validate_with(
        &self,
        _path: &Path,
        inventory: &Inventory,
        guide_dir: &Path,
        include_figures: bool,
    ) -> VisualReport {
        self.validate_with_policy(_path, inventory, guide_dir, include_figures, &[])
    }

    /// Validate with explicit intentional-page exemptions. Intentional pages
    /// are configured page numbers, not source-specific exceptions.
    pub fn validate_with_policy(
        &self,
        path: &Path,
        inventory: &Inventory,
        guide_dir: &Path,
        include_figures: bool,
        intentional_pages: &[usize],
    ) -> VisualReport {
        let gate = if include_figures { "required" } else { "off" };
        self.validate_with_gate(path, inventory, guide_dir, gate, intentional_pages, 50)
    }

    /// Validate with an explicit visual gate and candidate score floor.
    pub fn validate_with_gate(
        &self,
        _path: &Path,
        inventory: &Inventory,
        guide_dir: &Path,
        gate: &str,
        intentional_pages: &[usize],
        min_score: u32,
    ) -> VisualReport {
        let include_figures = gate != "off";
        let mut low_text = Vec::new();
        for source in &inventory.sources {
            let id = source.filename.trim_end_matches(".pdf");
            for page in &source.low_text_pages {
                low_text.push(format!("{id}:{page}"));
            }
        }
        low_text.sort();
        low_text.dedup();
        let figure_gate = if include_figures {
            figure_gate(guide_dir, inventory, intentional_pages, min_score)
        } else {
            FigureGate::none()
        };
        let figure_pages = figure_gate.pages.clone();
        let mut expected = low_text.clone();
        for (source, page) in &figure_pages {
            expected.push(format!("{source}:{page}"));
        }
        expected.sort();
        expected.dedup();

        let mut seen_keys = HashSet::new();
        let mut seen_pages = HashSet::new();
        let mut missing = Vec::new();
        let mut unresolved = Vec::new();
        let mut warnings = Vec::new();
        if let Some(stale) = &figure_gate.stale {
            warnings.push(stale.clone());
        }
        if let Some(warning) = &figure_gate.index_warning {
            warnings.push(warning.clone());
        }
        if let Some(error) = &figure_gate.error {
            unresolved.push(format!("candidate manifest is corrupt: {error}"));
        }
        let mut asset_hashes = HashMap::<String, String>::new();
        let mut counts = HashMap::<&str, usize>::new();
        for entry in &self.source_pages {
            let page_key = format!("{}:{}", entry.source, entry.page);
            let candidate_key = entry.candidate_id.as_deref().unwrap_or("-");
            let key = format!("{page_key}:{candidate_key}");
            if !seen_keys.insert(key.clone()) {
                unresolved.push(format!("{key}: duplicate entry"));
                continue;
            }
            if !expected.contains(&page_key) {
                unresolved.push(format!("{key}: not an expected visual page"));
                continue;
            }
            seen_pages.insert(page_key.clone());
            validate_page_provenance(entry, &key, &mut unresolved);
            if !DECISIONS.contains(&entry.decision.as_str()) {
                unresolved.push(format!("{key}: unknown decision {:?}", entry.decision));
                continue;
            }
            if entry
                .priority
                .as_deref()
                .is_some_and(|priority| !matches!(priority, "low" | "medium" | "high"))
            {
                unresolved.push(format!("{key}: unknown priority {:?}", entry.priority));
            }
            if let Some(relevance) = entry.relevance.as_deref()
                && !matches!(
                    relevance,
                    "core" | "supporting" | "decorative" | "seductive"
                )
            {
                unresolved.push(format!("{key}: unknown relevance {relevance:?}"));
            }
            if let Some(reconstruction) = entry.reconstruction.as_deref()
                && !matches!(
                    reconstruction,
                    "d2_concept" | "d2_schematic" | "table" | "text" | "unique"
                )
            {
                unresolved.push(format!("{key}: unknown reconstruction {reconstruction:?}"));
            }
            *counts.entry(entry.decision.as_str()).or_default() += 1;

            if matches!(
                entry.decision.as_str(),
                "text" | "decorative" | "unreadable" | "describe"
            ) && entry
                .reason
                .as_deref()
                .is_none_or(|reason| reason.trim().is_empty())
            {
                unresolved.push(format!("{key}: {} needs a reason", entry.decision));
            }

            if matches!(entry.decision.as_str(), "embed_crop" | "embed_image") {
                validate_embed_entry(
                    entry,
                    &key,
                    guide_dir,
                    &mut unresolved,
                    &mut warnings,
                    &mut asset_hashes,
                );
                if matches!(entry.relevance.as_deref(), Some("decorative" | "seductive"))
                    && !entry.quality_exception
                    && !entry
                        .notes
                        .as_deref()
                        .is_some_and(|notes| notes.to_lowercase().contains("override"))
                {
                    unresolved.push(format!(
                        "{key}: decorative/seductive embed needs a quality_exception or an explicit override note"
                    ));
                }
            }

            if entry.priority.as_deref() == Some("high") && entry.decision == "decorative" {
                let reason = entry.reason.as_deref().unwrap_or_default().to_lowercase();
                let notes = entry.notes.as_deref().unwrap_or_default().to_lowercase();
                let cover = ["kapak", "ön söz", "on soz", "cover", "front-matter"]
                    .iter()
                    .any(|marker| reason.contains(marker) || notes.contains(marker));
                if reason.trim().is_empty() {
                    // The generic decorative-needs-reason check already
                    // records this; do not add a second error.
                } else if !cover {
                    warnings.push(format!(
                        "{key}: high-priority decorative entry needs a cover/front-matter reason"
                    ));
                }
            }

            if entry.decision == "redraw" {
                let Some(asset) = entry.asset.as_deref() else {
                    unresolved.push(format!("{key}: redraw needs an asset"));
                    continue;
                };
                if !safe_asset_path(guide_dir, asset) {
                    unresolved.push(format!("{key}: asset {asset:?} is missing or unsafe"));
                }
                if let Some(kind) = entry.redraw_kind.as_deref() {
                    if !matches!(kind, "concept" | "schematic") {
                        unresolved.push(format!("{key}: unknown redraw_kind {kind:?}"));
                    }
                    if kind == "schematic"
                        && !entry.caption.as_deref().is_some_and(|caption| {
                            let caption = caption.to_lowercase();
                            caption.contains("şematik") || caption.contains("schematic")
                        })
                    {
                        unresolved.push(format!(
                            "{key}: schematic redraw caption must contain “şematik” or “schematic”"
                        ));
                    }
                }
                if let Some(reference) = entry.schematic_of.as_deref()
                    && reference.starts_with("data/")
                    && !safe_asset_path(guide_dir, reference)
                {
                    unresolved.push(format!(
                        "{key}: schematic_of asset {reference:?} is missing or unsafe"
                    ));
                }
            }

            if let Some(expected_digest) = entry.source_digest.as_deref()
                && let Some(source) = inventory
                    .sources
                    .iter()
                    .find(|source| source.filename.trim_end_matches(".pdf") == entry.source)
                && let Some(actual) = source.source_digest.as_deref()
                && actual != expected_digest
            {
                warnings.push(format!(
                    "{key}: source digest changed; run visual assets --materialize --refresh"
                ));
            }
        }

        let mut seen_reviews = HashSet::new();
        for review in &self.candidate_reviews {
            let key = format!("{}:{}:{}", review.source, review.page, review.candidate_id);
            if !seen_reviews.insert(key.clone()) {
                unresolved.push(format!("{key}: duplicate candidate review"));
                continue;
            }
            if !figure_gate.candidates.contains(&(
                review.source.clone(),
                review.page,
                review.candidate_id.clone(),
            )) {
                unresolved.push(format!("{key}: not an expected core/table candidate"));
            }
            if !valid_bbox(review.bbox) {
                unresolved.push(format!("{key}: invalid candidate bbox"));
            }
            if !matches!(
                review.reconstruction.as_str(),
                "d2_concept" | "d2_schematic" | "table" | "text" | "unique"
            ) {
                unresolved.push(format!(
                    "{key}: unknown reconstruction {:?}",
                    review.reconstruction
                ));
            }
            if !DECISIONS.contains(&review.suggested_decision.as_str()) {
                unresolved.push(format!(
                    "{key}: unknown suggested decision {:?}",
                    review.suggested_decision
                ));
            }
            if review
                .decision
                .as_deref()
                .is_some_and(|decision| !DECISIONS.contains(&decision))
            {
                unresolved.push(format!("{key}: unknown decision {:?}", review.decision));
            }
            if review.reason.trim().is_empty() {
                unresolved.push(format!("{key}: candidate review needs a reason"));
            }
            if review.decision.is_none() {
                unresolved.push(format!("{key}: candidate review has no decision"));
            }
            validate_review_provenance(review, &key, &mut unresolved);
            if let Some(expected) = review.source_digest.as_deref()
                && let Some(source) = inventory
                    .sources
                    .iter()
                    .find(|source| source.filename.trim_end_matches(".pdf") == review.source)
                && let Some(actual) = source.source_digest.as_deref()
                && actual != expected
            {
                warnings.push(format!(
                    "{key}: source digest changed; rerun visual candidates and review"
                ));
            }
        }

        let mut missing_candidates = Vec::new();
        for (source, page, candidate) in &figure_gate.candidates {
            let candidate_review = self.candidate_reviews.iter().any(|review| {
                review.source == *source
                    && review.page == *page
                    && review.candidate_id == *candidate
            });
            if !candidate_review {
                missing_candidates.push(format!("{source}:{page}:{candidate}"));
            }
        }
        missing_candidates.sort();
        missing_candidates.dedup();

        let mut missing_low_text = Vec::new();
        let mut missing_figures = Vec::new();
        for key in &expected {
            if seen_pages.contains(key) {
                continue;
            }
            missing.push(key.clone());
            if low_text.contains(key) {
                missing_low_text.push(key.clone());
            } else {
                missing_figures.push(key.clone());
            }
        }
        let advisory = gate != "required";
        // Low-text pages and unresolved entries always block. Candidate/figure
        // pages block only when the gate is required; under warn they are
        // advisory, not a failed build.
        let passed = missing_low_text.is_empty()
            && unresolved.is_empty()
            && (gate != "required"
                || (missing_figures.is_empty() && missing_candidates.is_empty()));
        // `passed` is the blocking signal. `status` describes the gate policy
        // that produced it; `passed` is true only for a required, clean gate.
        let status = if !passed {
            "failed"
        } else if gate == "required" {
            "passed"
        } else {
            "advisory"
        };
        let gate_result = if !passed {
            "fail"
        } else if gate == "required" {
            "pass"
        } else {
            "warn"
        };
        VisualReport {
            low_text_pages: low_text.len(),
            entries: seen_keys.len(),
            redrawn: counts.get("redraw").copied().unwrap_or(0),
            redraw_figures: counts.get("redraw_figure").copied().unwrap_or(0),
            redraw_tables: counts.get("redraw_table").copied().unwrap_or(0)
                + counts.get("table").copied().unwrap_or(0),
            native_tables: counts.get("native_table").copied().unwrap_or(0),
            tables: counts.get("table").copied().unwrap_or(0),
            embedded_crops: counts.get("embed_crop").copied().unwrap_or(0),
            embedded_images: counts.get("embed_image").copied().unwrap_or(0),
            concept_diagrams: self
                .source_pages
                .iter()
                .filter(|entry| entry.redraw_kind.as_deref() == Some("concept"))
                .count(),
            schematic_diagrams: self
                .source_pages
                .iter()
                .filter(|entry| entry.redraw_kind.as_deref() == Some("schematic"))
                .count(),
            text: counts.get("text").copied().unwrap_or(0),
            decorative: counts.get("decorative").copied().unwrap_or(0),
            unreadable: counts.get("unreadable").copied().unwrap_or(0),
            figure_pages: figure_pages.len(),
            visual_gate: gate.to_string(),
            basis: figure_gate.basis.to_string(),
            advisory,
            candidate_manifest: figure_gate.manifest,
            expected_pages: expected.len(),
            missing_candidates,
            missing,
            missing_low_text,
            missing_figures,
            unresolved,
            warnings,
            status: status.to_string(),
            gate_result: gate_result.to_string(),
            passed,
        }
    }

    pub fn load_or_default(path: &Path) -> Result<Self> {
        if path.is_file() {
            Self::load(path)
        } else {
            Ok(Self {
                schema_version: VISUAL_AUDIT_SCHEMA_VERSION,
                source_pages: Vec::new(),
                candidate_reviews: Vec::new(),
            })
        }
    }

    /// Write schema 2 atomically under the guide lock. Existing schema-1 data
    /// is validated and backed up before the first schema-2 replacement.
    pub fn save(&self, path: &Path) -> Result<VisualAuditWriteReport> {
        let guide_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let _lock =
            ArtifactLock::guide(guide_dir).map_err(|error| audit_artifact_error(path, error))?;
        let existing = path
            .exists()
            .then(|| Self::load_with_migration(path))
            .transpose()?;
        let original_bytes = if existing
            .as_ref()
            .is_some_and(|loaded| loaded.migration.is_some())
        {
            Some(std::fs::read(path).map_err(|error| io(path, error))?)
        } else {
            None
        };
        let existing_migration = existing
            .as_ref()
            .and_then(|loaded| loaded.migration.clone());
        let mut normalized = self.clone();
        let self_migration = normalized.migrate_legacy();
        normalized.normalize_provenance();
        normalized.sort();
        let migration = existing_migration.or(self_migration);
        Self::save_locked(path, &normalized, migration, original_bytes.as_deref())
    }

    /// Insert or replace one page/candidate decision in a guide-locked
    /// read-modify-write transaction. Concurrent processes cannot lose entries.
    pub fn upsert(path: &Path, entry: VisualEntry) -> Result<VisualAuditWriteReport> {
        let guide_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let _lock =
            ArtifactLock::guide(guide_dir).map_err(|error| audit_artifact_error(path, error))?;
        let loaded = if path.exists() {
            Some(Self::load_with_migration(path)?)
        } else {
            None
        };
        let original_bytes = if loaded
            .as_ref()
            .is_some_and(|loaded| loaded.migration.is_some())
        {
            Some(std::fs::read(path).map_err(|error| io(path, error))?)
        } else {
            None
        };
        let migration = loaded.as_ref().and_then(|loaded| loaded.migration.clone());
        let mut audit = loaded.map(|loaded| loaded.audit).unwrap_or_else(|| Self {
            schema_version: VISUAL_AUDIT_SCHEMA_VERSION,
            source_pages: Vec::new(),
            candidate_reviews: Vec::new(),
        });
        let mut entry = entry;
        normalize_entry_provenance(&mut entry);
        let key = (entry.source.clone(), entry.page, entry.candidate_id.clone());
        if let Some(existing) = audit.source_pages.iter_mut().find(|existing| {
            (
                existing.source.clone(),
                existing.page,
                existing.candidate_id.clone(),
            ) == key
        }) {
            *existing = entry;
        } else {
            audit.source_pages.push(entry);
        }
        audit.normalize_provenance();
        audit.sort();
        Self::save_locked(path, &audit, migration, original_bytes.as_deref())
    }

    /// Atomically merge validated seed drafts under one guide lock. Human
    /// reviewed entries and candidate reviews are never overwritten by a seed.
    pub fn merge_drafts(
        path: &Path,
        entries: &[VisualEntry],
        reviews: &[CandidateReview],
    ) -> Result<VisualAuditWriteReport> {
        let guide_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let _lock =
            ArtifactLock::guide(guide_dir).map_err(|error| audit_artifact_error(path, error))?;
        let loaded = if path.exists() {
            Some(Self::load_with_migration(path)?)
        } else {
            None
        };
        let original_bytes = if loaded
            .as_ref()
            .is_some_and(|loaded| loaded.migration.is_some())
        {
            Some(std::fs::read(path).map_err(|error| io(path, error))?)
        } else {
            None
        };
        let migration = loaded.as_ref().and_then(|loaded| loaded.migration.clone());
        let mut audit = loaded.map(|loaded| loaded.audit).unwrap_or_else(|| Self {
            schema_version: VISUAL_AUDIT_SCHEMA_VERSION,
            source_pages: Vec::new(),
            candidate_reviews: Vec::new(),
        });
        for mut entry in entries.iter().cloned() {
            normalize_entry_provenance(&mut entry);
            let key = (entry.source.clone(), entry.page, entry.candidate_id.clone());
            match audit.source_pages.iter_mut().find(|existing| {
                (
                    existing.source.clone(),
                    existing.page,
                    existing.candidate_id.clone(),
                ) == key
            }) {
                Some(existing) if !existing.reviewed() => *existing = entry,
                Some(_) => {}
                None => audit.source_pages.push(entry),
            }
        }
        for review in reviews {
            let key = (
                review.source.clone(),
                review.page,
                review.candidate_id.clone(),
            );
            match audit.candidate_reviews.iter_mut().find(|existing| {
                (
                    existing.source.clone(),
                    existing.page,
                    existing.candidate_id.clone(),
                ) == key
            }) {
                Some(existing) if !existing.reviewed => *existing = review.clone(),
                Some(_) => {}
                None => audit.candidate_reviews.push(review.clone()),
            }
        }
        audit.normalize_provenance();
        audit.sort();
        Self::save_locked(path, &audit, migration, original_bytes.as_deref())
    }

    /// Apply explicit human reviews under one guide lock. Only pending or
    /// seed-origin candidate reviews are updated; an already reviewed decision
    /// needs an explicit new review rather than a silent overwrite.
    pub fn apply_reviews(path: &Path, updates: &[ReviewUpdate]) -> Result<usize> {
        let guide_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let _lock =
            ArtifactLock::guide(guide_dir).map_err(|error| audit_artifact_error(path, error))?;
        if !path.is_file() {
            return Err(Error::Parse {
                path: path.to_path_buf(),
                message: "visual audit missing; seed and apply it before review".to_string(),
            });
        }
        let loaded = Self::load_with_migration(path)?;
        let original_bytes = if loaded.migration.is_some() {
            Some(std::fs::read(path).map_err(|error| io(path, error))?)
        } else {
            None
        };
        let migration = loaded.migration.clone();
        let mut audit = loaded.audit;
        let mut applied = 0usize;
        for update in updates {
            match &update.candidate_id {
                Some(candidate_id) => {
                    if let Some(review) = audit.candidate_reviews.iter_mut().find(|review| {
                        review.source == update.source
                            && review.page == update.page
                            && &review.candidate_id == candidate_id
                    }) {
                        review.decision = Some(update.decision.clone());
                        review.reason = update.reason.clone();
                        review.reviewed = true;
                        review.review_status = "reviewed".to_string();
                        review.reviewed_by = Some(update.reviewed_by.clone());
                        review.reviewed_at = Some(update.reviewed_at.clone());
                        applied += 1;
                    }
                }
                None => {
                    if let Some(entry) = audit
                        .source_pages
                        .iter_mut()
                        .find(|entry| entry.source == update.source && entry.page == update.page)
                    {
                        entry.decision = update.decision.clone();
                        entry.reason = Some(update.reason.clone());
                        entry.set_provenance(
                            "manual",
                            true,
                            "reviewed",
                            Some(&update.reviewed_by),
                            Some(&update.reviewed_at),
                            "page",
                        );
                        applied += 1;
                    }
                }
            }
        }
        audit.normalize_provenance();
        audit.sort();
        Self::save_locked(path, &audit, migration, original_bytes.as_deref())?;
        Ok(applied)
    }

    fn save_locked(
        path: &Path,
        audit: &Self,
        migration: Option<VisualAuditMigration>,
        original_bytes: Option<&[u8]>,
    ) -> Result<VisualAuditWriteReport> {
        let mut bytes = serde_json::to_vec_pretty(audit).map_err(|error| Error::Parse {
            path: path.to_path_buf(),
            message: format!("serialize visual audit: {error}"),
        })?;
        bytes.push(b'\n');
        let backup_path =
            if let (Some(migration), Some(original)) = (migration.as_ref(), original_bytes) {
                let guide_dir = path.parent().unwrap_or_else(|| Path::new("."));
                let timestamp = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                let backup = guide_dir.join("data/visual-audit.backups").join(format!(
                    "visual-audit.schema-{}.{timestamp}.{}.{}.json",
                    migration.from_schema,
                    std::process::id(),
                    VISUAL_BACKUP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                ));
                atomic_write(&backup, original)
                    .map_err(|error| audit_artifact_error(&backup, error))?;
                Some(backup)
            } else {
                None
            };
        atomic_write(path, &bytes).map_err(|error| audit_artifact_error(path, error))?;
        Ok(VisualAuditWriteReport {
            migration,
            backup_path,
        })
    }

    fn normalize_provenance(&mut self) {
        for entry in &mut self.source_pages {
            normalize_entry_provenance(entry);
        }
    }

    fn sort(&mut self) {
        self.source_pages.sort_by(|left, right| {
            left.source
                .cmp(&right.source)
                .then_with(|| left.page.cmp(&right.page))
                .then_with(|| left.candidate_id.cmp(&right.candidate_id))
        });
        self.candidate_reviews.sort_by(|left, right| {
            left.source
                .cmp(&right.source)
                .then_with(|| left.page.cmp(&right.page))
                .then_with(|| left.candidate_id.cmp(&right.candidate_id))
        });
    }
}

static VISUAL_BACKUP_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn normalize_entry_provenance(entry: &mut VisualEntry) {
    if entry.origin().is_none() {
        let scope = if entry.candidate_id.is_some() {
            "candidate"
        } else {
            "page"
        };
        entry.set_provenance("manual", false, "pending", None, None, scope);
    }
}

fn audit_artifact_error(path: &Path, error: folisift_core::Error) -> Error {
    match error {
        folisift_core::Error::Io { source, .. } => io(path, source),
        other => Error::Parse {
            path: path.to_path_buf(),
            message: format!("artifact transaction: {other}"),
        },
    }
}

fn validate_page_provenance(entry: &VisualEntry, key: &str, unresolved: &mut Vec<String>) {
    let expected_scope = if entry.candidate_id.is_some() {
        "candidate"
    } else {
        "page"
    };
    validate_provenance(
        key,
        entry.origin(),
        entry.reviewed(),
        entry.review_status(),
        entry.reviewed_by(),
        entry.reviewed_at(),
        entry.candidate_scope(),
        Some(expected_scope),
        unresolved,
    );
}

fn validate_review_provenance(review: &CandidateReview, key: &str, unresolved: &mut Vec<String>) {
    validate_provenance(
        key,
        Some(&review.origin),
        review.reviewed,
        Some(&review.review_status),
        review.reviewed_by.as_deref(),
        review.reviewed_at.as_deref(),
        Some(&review.candidate_scope),
        Some("candidate"),
        unresolved,
    );
}

#[allow(clippy::too_many_arguments)]
fn validate_provenance(
    key: &str,
    origin: Option<&str>,
    reviewed: bool,
    review_status: Option<&str>,
    reviewed_by: Option<&str>,
    reviewed_at: Option<&str>,
    candidate_scope: Option<&str>,
    expected_scope: Option<&str>,
    unresolved: &mut Vec<String>,
) {
    if !origin.is_some_and(|origin| {
        matches!(
            origin,
            "legacy" | "manual" | "candidate" | "low-text" | "layout" | "seed"
        )
    }) {
        unresolved.push(format!("{key}: missing or unknown provenance origin"));
    }
    if candidate_scope != expected_scope {
        unresolved.push(format!(
            "{key}: candidate_scope must be {:?}",
            expected_scope
        ));
    }
    match review_status {
        Some("legacy-unverified") => {
            unresolved.push(format!(
                "{key}: legacy-unverified; explicit review required"
            ));
        }
        Some("pending") => {
            unresolved.push(format!("{key}: pending human review"));
        }
        Some("reviewed") if reviewed => {
            if reviewed_by.is_none_or(|value| value.trim().is_empty()) {
                unresolved.push(format!("{key}: reviewed entry needs reviewed_by"));
            }
            match reviewed_at {
                Some(value)
                    if !value.trim().is_empty()
                        && chrono::DateTime::parse_from_rfc3339(value).is_ok() => {}
                _ => unresolved.push(format!(
                    "{key}: reviewed entry needs an RFC3339 reviewed_at"
                )),
            }
        }
        Some("reviewed") => unresolved.push(format!(
            "{key}: review_status reviewed requires reviewed:true"
        )),
        _ => unresolved.push(format!("{key}: missing or unknown review_status")),
    }
    if reviewed && review_status != Some("reviewed") {
        unresolved.push(format!(
            "{key}: reviewed:true requires review_status reviewed"
        ));
    }
    if origin == Some("legacy") && (reviewed || review_status != Some("legacy-unverified")) {
        unresolved.push(format!("{key}: legacy origin cannot be human-reviewed"));
    }
    if !reviewed && (reviewed_by.is_some() || reviewed_at.is_some()) {
        unresolved.push(format!(
            "{key}: unreviewed entry cannot carry reviewer provenance"
        ));
    }
}

fn valid_bbox(bbox: Rect) -> bool {
    [bbox.x, bbox.y, bbox.width, bbox.height]
        .iter()
        .all(|value| value.is_finite())
        && bbox.width > 0.0
        && bbox.height > 0.0
}

fn validate_embed_entry(
    entry: &VisualEntry,
    key: &str,
    guide_dir: &Path,
    unresolved: &mut Vec<String>,
    warnings: &mut Vec<String>,
    asset_hashes: &mut HashMap<String, String>,
) {
    let image = entry.decision == "embed_image";
    for (name, value) in [
        ("reason", entry.reason.as_deref()),
        ("caption", entry.caption.as_deref()),
        ("alt", entry.alt.as_deref()),
        ("asset", entry.asset.as_deref()),
        ("hash", entry.hash.as_deref()),
    ] {
        if value.is_none_or(|value| value.trim().is_empty()) {
            unresolved.push(format!("{key}: {} needs {name}", entry.decision));
        }
    }
    if image {
        if entry
            .image_id
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
        {
            unresolved.push(format!("{key}: embed_image needs image_id"));
        }
    } else if entry
        .crop
        .as_deref()
        .is_none_or(|value| value.trim().is_empty())
    {
        unresolved.push(format!("{key}: embed_crop needs crop"));
    }
    if !entry.local_only {
        unresolved.push(format!(
            "{key}: {} must be local_only; source assets are not committed",
            entry.decision
        ));
    }
    if !image
        && let Some(crop) = entry.crop.as_deref()
        && !valid_crop(crop)
    {
        unresolved.push(format!(
            "{key}: crop must be four normalized 0..1 values left,top,width,height"
        ));
    }
    let Some(asset) = entry.asset.as_deref() else {
        return;
    };
    if image && !asset.starts_with("data/figures/") {
        unresolved.push(format!(
            "{key}: native image asset {asset:?} must live under data/figures/"
        ));
    }
    if !image && !asset.starts_with("data/crops/") {
        unresolved.push(format!(
            "{key}: source crop asset {asset:?} must live under data/crops/"
        ));
    }
    if !safe_asset_path(guide_dir, asset) {
        unresolved.push(format!("{key}: asset {asset:?} is missing or unsafe"));
        return;
    }
    let bytes = match std::fs::read(guide_dir.join(asset)) {
        Ok(bytes) => bytes,
        Err(error) => {
            unresolved.push(format!("{key}: cannot read asset {asset:?}: {error}"));
            return;
        }
    };
    if let Some(expected) = entry.hash.as_deref()
        && blake3::hash(&bytes).to_hex().to_string() != expected
    {
        unresolved.push(format!("{key}: asset hash mismatch"));
    }
    if let Some(caption) = entry.caption.as_deref() {
        validate_caption(entry, key, caption, unresolved);
    }
    if let Some(hash) = entry.hash.as_deref()
        && let Some(previous) = asset_hashes.insert(hash.to_string(), key.to_string())
        && previous != key
    {
        warnings.push(format!(
            "{key}: same asset hash is also used by {previous}; verify intentional reuse"
        ));
    }
    match inspect(&bytes, entry.effective_dpi) {
        Ok(quality) => {
            for failure in quality.hard_failures(entry.quality_exception) {
                unresolved.push(format!("{key}: {failure}"));
            }
            for warning in quality.warnings() {
                warnings.push(format!("{key}: {warning}"));
            }
        }
        Err(error) => unresolved.push(format!("{key}: quality check failed: {error}")),
    }
}

fn validate_caption(entry: &VisualEntry, key: &str, caption: &str, unresolved: &mut Vec<String>) {
    let length = caption.trim().chars().count();
    if !(8..=200).contains(&length) {
        unresolved.push(format!("{key}: caption must be 8–200 characters"));
    }
    if caption.to_lowercase().contains("lorem")
        || caption.contains("TODO")
        || caption.contains("...")
    {
        unresolved.push(format!("{key}: caption looks like a placeholder"));
    }
    if label_only_regex().is_match(caption.trim()) {
        unresolved.push(format!(
            "{key}: caption must state a takeaway, not only a figure/table label"
        ));
    }
    if let Some(alt) = entry.alt.as_deref() {
        let alt_length = alt.trim().chars().count();
        if !(12..=300).contains(&alt_length) {
            unresolved.push(format!("{key}: alt must be 12–300 characters"));
        }
        if alt.trim() == caption.trim() {
            unresolved.push(format!("{key}: alt must differ from the caption"));
        }
    }
}

fn label_only_regex() -> &'static Regex {
    static CAPTION: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    CAPTION.get_or_init(|| {
        Regex::new(r"(?i)^(şekil|sekil|figure|tablo|table)\s*\d+[.:]?$")
            .expect("label-only caption regex")
    })
}

/// Expected visual evidence shared by the gate and the seed workflow.
///
/// `pages` are source-qualified `source:page` pairs that carry figure/table
/// evidence; expected low-text pages are added by the caller. `candidates`
/// lists core/table candidate ids that each need a candidate review.
#[derive(Debug, Clone)]
pub(crate) struct FigureGate {
    pub(crate) pages: Vec<(String, usize)>,
    pub(crate) candidates: Vec<(String, usize, String)>,
    pub(crate) basis: &'static str,
    pub(crate) manifest: Option<String>,
    pub(crate) stale: Option<String>,
    pub(crate) index_warning: Option<String>,
    pub(crate) error: Option<String>,
}

impl FigureGate {
    fn none() -> Self {
        Self {
            pages: Vec::new(),
            candidates: Vec::new(),
            basis: "none",
            manifest: None,
            stale: None,
            index_warning: None,
            error: None,
        }
    }
}

pub(crate) fn figure_gate(
    guide_dir: &Path,
    inventory: &Inventory,
    intentional_pages: &[usize],
    min_score: u32,
) -> FigureGate {
    figure_gate_inner(guide_dir, inventory, min_score, &|_, page| {
        intentional_pages.contains(&page)
    })
}

/// Source-qualified variant of [`figure_gate`].
pub(crate) fn figure_gate_with_keys(
    guide_dir: &Path,
    inventory: &Inventory,
    intentional_keys: &[String],
    min_score: u32,
) -> FigureGate {
    figure_gate_inner(guide_dir, inventory, min_score, &|source, page| {
        intentional_keys.contains(&crate::visual_plan::page_key(source, page))
    })
}

fn figure_gate_inner(
    guide_dir: &Path,
    inventory: &Inventory,
    min_score: u32,
    intentional: &dyn Fn(&str, usize) -> bool,
) -> FigureGate {
    let index_path = guide_dir.join(CANDIDATE_INDEX_PATH);
    let canonical_path = guide_dir.join(CANDIDATE_STORAGE_DIR);
    let snapshot = match CandidateManifest::load_store(guide_dir) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            let mut pages = raw_figure_pages(guide_dir, inventory, &[]);
            pages.retain(|(source, page)| !intentional(source, *page));
            pages.sort();
            pages.dedup();
            return FigureGate {
                pages,
                candidates: Vec::new(),
                basis: "candidate-error",
                manifest: Some(canonical_path.display().to_string()),
                stale: None,
                index_warning: None,
                error: Some(error.to_string()),
            };
        }
    };
    let manifest_path = if snapshot.storage == CandidateStorage::CanonicalDirectory {
        canonical_path
    } else {
        index_path
    };
    let manifest_display = manifest_path.display().to_string();
    let index_warning = match &snapshot.index_status {
        CandidateIndexStatus::Stale => Some(
            "derived visual candidate index is stale; rebuild it from the canonical source manifests"
                .to_string(),
        ),
        CandidateIndexStatus::Corrupt(message) => Some(format!(
            "derived visual candidate index is corrupt ({message}); canonical files remain authoritative; quarantine and rebuild the index explicitly"
        )),
        CandidateIndexStatus::Missing | CandidateIndexStatus::Current => None,
    };
    if snapshot.storage == CandidateStorage::Empty {
        let mut pages = raw_figure_pages(guide_dir, inventory, &[]);
        pages.retain(|(source, page)| !intentional(source, *page));
        pages.sort();
        pages.dedup();
        return FigureGate {
            pages,
            candidates: Vec::new(),
            basis: "layout-blocks",
            manifest: None,
            stale: None,
            index_warning,
            error: None,
        };
    }
    let manifest = snapshot.manifest;
    let stale = manifest_stale_reason(&manifest, inventory);
    if stale.is_some() {
        let mut pages = raw_figure_pages(guide_dir, inventory, &[]);
        pages.retain(|(source, page)| !intentional(source, *page));
        pages.sort();
        pages.dedup();
        return FigureGate {
            pages,
            candidates: Vec::new(),
            basis: "layout-blocks",
            manifest: Some(manifest_display),
            stale,
            index_warning,
            error: None,
        };
    }
    let mut pages = manifest
        .gate_pages(min_score)
        .into_iter()
        .collect::<Vec<_>>();
    pages.retain(|(source, page)| !intentional(source, *page));
    pages.sort();
    pages.dedup();
    let mut candidates = Vec::new();
    for source in &manifest.sources {
        for candidate in &source.candidates {
            if candidate.score < min_score || intentional(&candidate.source, candidate.page) {
                continue;
            }
            let decorative = matches!(
                candidate.relevance.label.as_str(),
                "decorative" | "seductive"
            );
            if candidate.relevance.label == "core"
                || (candidate.reconstruction.kind == "table" && !decorative)
            {
                candidates.push((source.source.clone(), candidate.page, candidate.id.clone()));
            }
        }
    }
    candidates.sort();
    candidates.dedup();
    FigureGate {
        pages,
        candidates,
        basis: "candidates",
        manifest: Some(manifest_display),
        stale: None,
        index_warning,
        error: None,
    }
}

pub(crate) fn manifest_stale_reason(
    manifest: &CandidateManifest,
    inventory: &Inventory,
) -> Option<String> {
    if manifest.schema_version != CANDIDATE_MANIFEST_SCHEMA_VERSION {
        return Some(format!(
            "candidate manifest schema {} is stale; expected {CANDIDATE_MANIFEST_SCHEMA_VERSION}",
            manifest.schema_version
        ));
    }
    if manifest.scorer_version != SCORER_VERSION {
        return Some(format!(
            "candidate manifest scorer {} is stale; expected {SCORER_VERSION}",
            manifest.scorer_version
        ));
    }
    for source in &manifest.sources {
        if !inventory
            .sources
            .iter()
            .any(|item| item.filename.trim_end_matches(".pdf") == source.source)
        {
            return Some(format!(
                "candidate manifest source {} is not in the inventory; run visual candidates --write",
                source.source
            ));
        }
    }
    for source in &inventory.sources {
        let id = source.filename.trim_end_matches(".pdf");
        let Some(candidate_source) = manifest
            .sources
            .iter()
            .find(|candidate_source| candidate_source.source == id)
        else {
            return Some(format!(
                "candidate manifest has no entry for {id}; run visual candidates --write"
            ));
        };
        if candidate_source.pages != source.pages {
            return Some(format!(
                "candidate manifest page count for {id} is {}; inventory has {}; run visual candidates --write",
                candidate_source.pages, source.pages
            ));
        }
        if let Some(expected) = source.source_digest.as_deref()
            && candidate_source.source_digest != expected
        {
            return Some(format!(
                "candidate manifest digest for {id} is stale; run visual candidates --write"
            ));
        }
    }
    None
}

fn raw_figure_pages(
    guide_dir: &Path,
    inventory: &Inventory,
    intentional_pages: &[usize],
) -> Vec<(String, usize)> {
    let mut pages = Vec::new();
    let blocks = guide_dir.join("data/blocks");
    let Ok(entries) = std::fs::read_dir(blocks) else {
        return pages;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(layout) = crate::layout::SourceLayout::read_json(&path) else {
            continue;
        };
        let source = layout.source.trim_end_matches(".pdf").to_string();
        if !inventory
            .sources
            .iter()
            .any(|item| item.filename.trim_end_matches(".pdf") == source)
        {
            continue;
        }
        for page in &layout.pages {
            if intentional_pages.contains(&page.page) {
                continue;
            }
            if page.blocks.iter().any(|block| {
                block.kind == crate::layout::LayoutBlockKind::Figure || block.kind.is_table()
            }) {
                pages.push((source.clone(), page.page));
            }
        }
    }
    pages
}

/// Asset paths must resolve inside the guide and point to an existing file.
/// `canonicalize` also rejects symlink escapes; a lexical `..` check is not
/// enough for a workspace boundary.
fn safe_asset_path(guide_dir: &Path, asset: &str) -> bool {
    let path = PathBuf::from(asset);
    if path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return false;
    }
    let Ok(root) = guide_dir.canonicalize() else {
        return false;
    };
    let Ok(candidate) = guide_dir.join(path).canonicalize() else {
        return false;
    };
    candidate.starts_with(&root) && candidate.is_file()
}

fn valid_crop(value: &str) -> bool {
    let parts = value
        .split(',')
        .map(str::trim)
        .map(str::parse::<f32>)
        .collect::<std::result::Result<Vec<_>, _>>();
    let Ok(parts) = parts else {
        return false;
    };
    if parts.len() != 4 {
        return false;
    }
    parts.iter().all(|part| (0.0..=1.0).contains(part))
        && parts[2] > 0.0
        && parts[3] > 0.0
        && parts[0] + parts[2] <= 1.0
        && parts[1] + parts[3] <= 1.0
}

fn default_schema() -> u32 {
    VISUAL_AUDIT_SCHEMA_VERSION
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::{Inventory, PageRow, SourceInventory, Totals};

    fn inventory(low_text_pages: Vec<usize>) -> Inventory {
        Inventory {
            generated_at: String::new(),
            low_text_threshold: 120,
            sources: vec![SourceInventory {
                path: String::new(),
                filename: "PD0.pdf".to_string(),
                title: String::new(),
                pages: 10,
                chars: 0,
                words: 0,
                low_text_threshold: 120,
                source_digest: None,
                low_text_pages,
                headings: vec![],
                layout: None,
                sections: vec![],
                page_map: vec![PageRow {
                    page: 1,
                    first_line: String::new(),
                    chars: 0,
                    low_text: true,
                    blocks: 0,
                    headings: 0,
                    tables: 0,
                }],
            }],
            totals: Totals {
                pages: 10,
                words: 0,
                low_text_pages: 1,
            },
        }
    }

    fn entry(page: usize, decision: &str) -> VisualEntry {
        let mut entry = VisualEntry {
            source: "PD0".to_string(),
            page,
            decision: decision.to_string(),
            reason: Some("reviewed".to_string()),
            asset: None,
            crop: None,
            caption: None,
            alt: None,
            hash: None,
            local_only: true,
            priority: Some("high".to_string()),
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
            source_digest: None,
            renderer: None,
            quality: None,
            quality_exception: false,
            notes: None,
            extra: BTreeMap::new(),
        };
        entry.mark_reviewed("test-reviewer", "2026-11-26T00:00:00Z");
        entry
    }

    fn make_audit(entries: Vec<VisualEntry>) -> VisualAudit {
        VisualAudit {
            schema_version: VISUAL_AUDIT_SCHEMA_VERSION,
            source_pages: entries,
            candidate_reviews: Vec::new(),
        }
    }

    #[test]
    fn high_priority_decorative_needs_a_cover_reason_or_warns() {
        let inventory = inventory(vec![1]);
        let dir = tempfile::tempdir().expect("tempdir");
        let mut cover = entry(1, "decorative");
        cover.reason = Some("kapak görseli; içerik değil".to_string());
        let audit = make_audit(vec![cover]);
        let report = audit.validate(&inventory, dir.path());
        assert!(report.unresolved.is_empty(), "{:?}", report.unresolved);

        let mut other = entry(1, "decorative");
        other.reason = Some("tarihsel fotoğraf".to_string());
        let audit = make_audit(vec![other]);
        let report = audit.validate(&inventory, dir.path());
        assert!(report.unresolved.is_empty(), "{:?}", report.unresolved);
        assert!(
            report
                .warnings
                .iter()
                .any(|warning| warning.contains("cover/front-matter"))
        );

        let mut missing = entry(1, "decorative");
        missing.reason = None;
        let audit = make_audit(vec![missing]);
        let report = audit.validate(&inventory, dir.path());
        assert!(
            report
                .unresolved
                .iter()
                .any(|item| item.contains("needs a reason"))
        );
    }

    #[test]
    fn visual_status_reflects_gate_policy() {
        let inventory = inventory(vec![1]);
        let dir = tempfile::tempdir().expect("tempdir");
        let audit = make_audit(vec![entry(1, "decorative")]);
        let warn = audit.validate_with_gate(Path::new(""), &inventory, dir.path(), "warn", &[], 50);
        assert!(warn.passed, "{warn:?}");
        assert_eq!(warn.status, "advisory");
        assert_eq!(warn.gate_result, "warn");
        let required =
            audit.validate_with_gate(Path::new(""), &inventory, dir.path(), "required", &[], 50);
        assert!(required.passed, "{required:?}");
        assert_eq!(required.status, "passed");
        assert_eq!(required.gate_result, "pass");

        let empty = make_audit(Vec::new());
        let failed =
            empty.validate_with_gate(Path::new(""), &inventory, dir.path(), "warn", &[], 50);
        assert!(!failed.passed);
        assert_eq!(failed.status, "failed");
        assert_eq!(failed.gate_result, "fail");

        let skipped = VisualReport::skipped("off");
        assert!(skipped.passed);
        assert_eq!(skipped.status, "skipped");
        assert_eq!(skipped.gate_result, "warn");
    }

    #[test]
    fn figure_pages_enter_the_visual_gate() {
        let dir = tempfile::tempdir().expect("tempdir");
        let blocks = dir.path().join("data/blocks");
        let layout = crate::layout::SourceLayout::new(
            "PD0",
            1,
            vec![crate::layout::PageLayout {
                page: 1,
                page_label: None,
                width: 595.0,
                height: 842.0,
                content_bounds: None,
                blocks: vec![crate::layout::LayoutBlock {
                    id: "PD0:p1:b0".to_string(),
                    kind: crate::layout::LayoutBlockKind::Figure,
                    bbox: None,
                    text: None,
                    level: None,
                    bold: false,
                    italic: false,
                    ordered: None,
                    marker: None,
                    lines: Vec::new(),
                    lang: None,
                    header: Vec::new(),
                    rows: Vec::new(),
                    header_rows: None,
                    figure_id: None,
                    figure_format: None,
                }],
            }],
        );
        layout.write_json(&blocks.join("PD0.json")).expect("layout");
        let inventory = Inventory {
            generated_at: String::new(),
            low_text_threshold: 100,
            sources: vec![crate::inventory::SourceInventory {
                path: "sources/PD0.pdf".to_string(),
                filename: "PD0.pdf".to_string(),
                title: "PD0".to_string(),
                pages: 1,
                chars: 0,
                words: 0,
                low_text_threshold: 100,
                source_digest: None,
                low_text_pages: Vec::new(),
                headings: Vec::new(),
                layout: None,
                sections: Vec::new(),
                page_map: Vec::new(),
            }],
            totals: crate::inventory::Totals {
                pages: 1,
                words: 0,
                low_text_pages: 0,
            },
        };
        let audit = make_audit(Vec::new());
        let report = audit.validate_with(Path::new(""), &inventory, dir.path(), true);
        assert_eq!(report.figure_pages, 1);
        assert!(report.missing.contains(&"PD0:1".to_string()));
        assert!(!report.passed);
        let warn = audit.validate_with_gate(Path::new(""), &inventory, dir.path(), "warn", &[], 50);
        assert!(warn.passed, "{warn:?}");
        assert_eq!(warn.status, "advisory");
        assert_eq!(warn.gate_result, "warn");
        assert_eq!(warn.missing_figures.len(), 1);
    }

    #[test]
    fn candidate_manifest_replaces_raw_page_spans() {
        use crate::visual_candidates::{
            CandidateContext, CandidateManifest, CandidateSource, Reconstruction, Relevance,
            VisualCandidate,
        };
        let dir = tempfile::tempdir().expect("tempdir");
        let candidate = |page: usize, score: u32, relevance: &str| VisualCandidate {
            id: format!("PD0:p{page}:b0"),
            source: "PD0".to_string(),
            page,
            kind: "figure".to_string(),
            bbox: crate::layout::Rect {
                x: 10.0,
                y: 10.0,
                width: 100.0,
                height: 80.0,
            },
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
            content_class: "figure".to_string(),
            relevance: Relevance {
                label: relevance.to_string(),
                confidence: "high".to_string(),
            },
            reconstruction: Reconstruction {
                kind: "unique".to_string(),
                confidence: "high".to_string(),
                reasons: Vec::new(),
            },
            score,
            score_parts: BTreeMap::new(),
            signals: Vec::new(),
            penalties: Vec::new(),
            suggested: "embed".to_string(),
            confidence: "high".to_string(),
            recommended_width_percent: 90,
            effective_dpi: None,
            review_mode: "inspect".to_string(),
            reason: "test".to_string(),
        };
        let manifest = CandidateManifest {
            schema_version: crate::visual_candidates::CANDIDATE_MANIFEST_SCHEMA_VERSION,
            scorer_version: crate::visual_candidates::SCORER_VERSION,
            generated_from: "test".to_string(),
            sources: vec![CandidateSource {
                source: "PD0".to_string(),
                source_digest: "digest".to_string(),
                pages: 10,
                candidates: vec![candidate(1, 80, "core"), candidate(2, 95, "decorative")],
            }],
        };
        manifest
            .write(&dir.path().join("data/visual-candidates.json"))
            .expect("write manifest");
        let pages = figure_gate(dir.path(), &inventory(vec![]), &[], 50).pages;
        assert_eq!(pages, vec![("PD0".to_string(), 1)]);

        let mut audit = make_audit(vec![entry(1, "describe")]);
        let required = audit.validate_with_gate(
            Path::new(""),
            &inventory(vec![]),
            dir.path(),
            "required",
            &[],
            50,
        );
        assert!(!required.passed);
        assert_eq!(required.missing_candidates, vec!["PD0:1:PD0:p1:b0"]);
        let warn = audit.validate_with_gate(
            Path::new(""),
            &inventory(vec![]),
            dir.path(),
            "warn",
            &[],
            50,
        );
        assert!(warn.passed, "{warn:?}");
        assert_eq!(warn.missing_candidates.len(), 1);

        let candidate = candidate(1, 80, "core");
        audit.candidate_reviews = vec![CandidateReview {
            source: "PD0".to_string(),
            page: 1,
            candidate_id: candidate.id.clone(),
            bbox: candidate.bbox,
            reconstruction: "unique".to_string(),
            suggested_decision: "describe".to_string(),
            decision: Some("describe".to_string()),
            reason: "Reviewed the source chart.".to_string(),
            origin: "candidate".to_string(),
            reviewed: true,
            review_status: "reviewed".to_string(),
            reviewed_by: Some("reviewer".to_string()),
            reviewed_at: Some("2026-11-26T00:00:00Z".to_string()),
            source_digest: None,
            candidate_scope: "candidate".to_string(),
            asset: None,
            hash: None,
            quality: None,
            extra: BTreeMap::new(),
        }];
        let required = audit.validate_with_gate(
            Path::new(""),
            &inventory(vec![]),
            dir.path(),
            "required",
            &[],
            50,
        );
        assert!(required.passed, "{required:?}");
        assert!(required.missing_candidates.is_empty());

        audit.candidate_reviews[0].reviewed = false;
        audit.candidate_reviews[0].review_status = "pending".to_string();
        audit.candidate_reviews[0].reviewed_by = None;
        audit.candidate_reviews[0].reviewed_at = None;
        let warn = audit.validate_with_gate(
            Path::new(""),
            &inventory(vec![]),
            dir.path(),
            "warn",
            &[],
            50,
        );
        assert!(!warn.passed);
        assert!(
            warn.unresolved
                .iter()
                .any(|issue| issue.contains("pending human review"))
        );
    }

    #[test]
    fn stale_candidate_manifest_falls_back_and_warns() {
        use crate::visual_candidates::{
            CANDIDATE_MANIFEST_SCHEMA_VERSION, CandidateManifest, CandidateSource,
        };
        let dir = tempfile::tempdir().expect("tempdir");
        let manifest = CandidateManifest {
            schema_version: CANDIDATE_MANIFEST_SCHEMA_VERSION,
            scorer_version: crate::visual_candidates::SCORER_VERSION + 1,
            generated_from: "test".to_string(),
            sources: vec![CandidateSource {
                source: "PD0".to_string(),
                source_digest: "digest".to_string(),
                pages: 1,
                candidates: Vec::new(),
            }],
        };
        manifest
            .write(&dir.path().join("data/visual-candidates.json"))
            .expect("write manifest");
        let gate = figure_gate(dir.path(), &inventory(vec![]), &[], 50);
        assert_eq!(gate.basis, "layout-blocks");
        assert!(
            gate.stale
                .as_deref()
                .is_some_and(|stale| stale.contains("scorer"))
        );
    }

    #[test]
    fn embed_crop_requires_provenance_and_describe_needs_a_reason() {
        let inventory = inventory(vec![1]);
        let dir = tempfile::tempdir().expect("tempdir");
        let mut crop = entry(1, "embed_crop");
        crop.caption = None;
        let audit = make_audit(vec![crop]);
        let report = audit.validate(&inventory, dir.path());
        assert!(!report.passed);
        assert!(
            report
                .unresolved
                .iter()
                .any(|item| item.contains("embed_crop needs caption"))
        );
        let mut describe = entry(1, "describe");
        describe.reason = None;
        let audit = make_audit(vec![describe]);
        assert!(
            audit
                .validate(&inventory, dir.path())
                .unresolved
                .iter()
                .any(|item| item.contains("describe needs a reason"))
        );
    }

    #[test]
    fn intentional_pages_are_exempt_from_figure_evidence() {
        let dir = tempfile::tempdir().expect("tempdir");
        let blocks = dir.path().join("data/blocks");
        let layout = crate::layout::SourceLayout::new(
            "PD0",
            1,
            vec![crate::layout::PageLayout {
                page: 1,
                page_label: None,
                width: 595.0,
                height: 842.0,
                content_bounds: None,
                blocks: vec![crate::layout::LayoutBlock {
                    id: "PD0:p1:b0".to_string(),
                    kind: crate::layout::LayoutBlockKind::Figure,
                    bbox: None,
                    text: None,
                    level: None,
                    bold: false,
                    italic: false,
                    ordered: None,
                    marker: None,
                    lines: Vec::new(),
                    lang: None,
                    header: Vec::new(),
                    rows: Vec::new(),
                    header_rows: None,
                    figure_id: None,
                    figure_format: None,
                }],
            }],
        );
        layout.write_json(&blocks.join("PD0.json")).expect("layout");
        let inventory = inventory(Vec::new());
        let audit = make_audit(Vec::new());
        let report = audit.validate_with_policy(Path::new(""), &inventory, dir.path(), true, &[1]);
        assert_eq!(report.figure_pages, 0);
        assert!(report.missing.is_empty(), "{:?}", report.missing);
        assert!(report.passed);
    }

    #[test]
    fn missing_low_text_and_figure_pages_are_reported_separately() {
        let inventory = inventory(vec![1]);
        let dir = tempfile::tempdir().expect("tempdir");
        let audit = make_audit(Vec::new());
        let report = audit.validate_with(Path::new(""), &inventory, dir.path(), false);
        assert_eq!(report.missing_low_text, vec!["PD0:1"]);
        assert!(report.missing_figures.is_empty());
        assert!(!report.passed);
    }

    #[test]
    fn embed_crop_requires_hash_and_local_only_policy() {
        let inventory = inventory(vec![1]);
        let dir = tempfile::tempdir().expect("tempdir");
        let mut crop = entry(1, "embed_crop");
        crop.reason = Some("chart".to_string());
        crop.caption = Some("ROC".to_string());
        crop.alt = Some("ROC eğrisi".to_string());
        crop.crop = Some("0.1,0.1,0.5,0.5".to_string());
        crop.asset = Some("data/crops/x.png".to_string());
        crop.hash = None;
        crop.local_only = false;
        let audit = make_audit(vec![crop]);
        let report = audit.validate(&inventory, dir.path());
        assert!(
            report
                .unresolved
                .iter()
                .any(|item| item.contains("needs hash"))
        );
        assert!(
            report
                .unresolved
                .iter()
                .any(|item| item.contains("local_only"))
        );
    }

    #[test]
    fn every_low_text_page_needs_a_decision() {
        let audit = make_audit(vec![entry(1, "text")]);
        let report = audit.validate(&inventory(vec![1, 2]), Path::new("."));
        assert!(!report.passed);
        assert_eq!(report.missing, vec!["PD0:2"]);
    }

    #[test]
    fn decisions_without_reasons_are_unresolved() {
        let mut audit = make_audit(vec![entry(1, "decorative")]);
        audit.source_pages[0].reason = None;
        audit.source_pages[0].priority = Some("low".to_string());
        let report = audit.validate(&inventory(vec![1]), Path::new("."));
        assert!(!report.passed);
        assert_eq!(report.unresolved.len(), 1);
    }

    #[test]
    fn redraw_requires_an_existing_asset_inside_the_guide() {
        let mut audit = make_audit(vec![entry(1, "redraw")]);
        audit.source_pages[0].asset = Some("../outside.json".to_string());
        let report = audit.validate(&inventory(vec![1]), Path::new("."));
        assert!(!report.passed);
        assert!(report.unresolved[0].contains("unsafe"));
    }

    #[test]
    fn passing_manifest_counts_decisions_and_resolves_assets() {
        let root = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(root.path().join("diagrams")).expect("diagrams");
        std::fs::write(root.path().join("diagrams/flow.json"), "{}").expect("asset");
        let mut redraw = entry(1, "redraw");
        redraw.asset = Some("diagrams/flow.json".to_string());
        let audit = make_audit(vec![redraw, entry(2, "text")]);
        let report = audit.validate(&inventory(vec![1, 2]), root.path());
        assert!(report.passed, "{report:?}");
        assert_eq!(report.redrawn, 1);
        assert_eq!(report.text, 1);
    }

    fn write_png(path: &Path) -> String {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        let mut image = image::RgbaImage::new(400, 400);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            *pixel = if (x / 20 + y / 20) % 2 == 0 {
                image::Rgba([30, 90, 150, 255])
            } else {
                image::Rgba([240, 220, 180, 255])
            };
        }
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("png");
        std::fs::write(path, &bytes).expect("write png");
        blake3::hash(&bytes).to_hex().to_string()
    }

    #[test]
    fn embed_crop_with_a_real_asset_passes_quality_and_provenance() {
        let root = tempfile::tempdir().expect("tempdir");
        let asset = "data/crops/x.png";
        let hash = write_png(&root.path().join(asset));
        let mut crop = entry(1, "embed_crop");
        crop.crop = Some("0.1,0.1,0.5,0.5".to_string());
        crop.asset = Some(asset.to_string());
        crop.hash = Some(hash);
        crop.caption = Some("ROC eğrisi ve eşik noktaları".to_string());
        crop.alt = Some("ROC eğrisi; yatay eksende FPR, dikey eksende TPR".to_string());
        crop.effective_dpi = Some(200.0);
        let audit = make_audit(vec![crop]);
        let report = audit.validate(&inventory(vec![1]), root.path());
        assert!(report.passed, "{report:?}");
    }

    #[test]
    fn embed_image_requires_an_image_id() {
        let root = tempfile::tempdir().expect("tempdir");
        let asset = "data/figures/x.png";
        let hash = write_png(&root.path().join(asset));
        let mut image = entry(1, "embed_image");
        image.asset = Some(asset.to_string());
        image.hash = Some(hash);
        image.caption = Some("Sözdizim grafiği (kaynak görsel)".to_string());
        image.alt = Some("Sözdizim grafiği; ifade ve terim düğümleri".to_string());
        image.effective_dpi = Some(200.0);
        let audit = make_audit(vec![image]);
        let report = audit.validate(&inventory(vec![1]), root.path());
        assert!(
            report
                .unresolved
                .iter()
                .any(|item| item.contains("needs image_id"))
        );
    }

    #[test]
    fn several_candidates_can_have_decisions_on_one_page() {
        let mut first = entry(1, "text");
        first.candidate_id = Some("PD0:p1:fig1".to_string());
        first.mark_reviewed("test-reviewer", "2026-11-26T00:00:00Z");
        let mut second = entry(1, "describe");
        second.candidate_id = Some("PD0:p1:fig2".to_string());
        second.reason = Some("İkinci görsel metinle açıklandı.".to_string());
        second.mark_reviewed("test-reviewer", "2026-11-26T00:00:00Z");
        let audit = make_audit(vec![first, second]);
        let report = audit.validate(&inventory(vec![1]), Path::new("."));
        assert!(report.passed, "{report:?}");
        assert_eq!(report.entries, 2);
    }

    #[test]
    fn a_schematic_redraw_requires_a_schematic_caption() {
        let root = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(root.path().join("diagrams")).expect("diagrams");
        std::fs::write(root.path().join("diagrams/flow.json"), "{}").expect("asset");
        let mut redraw = entry(1, "redraw");
        redraw.asset = Some("diagrams/flow.json".to_string());
        redraw.redraw_kind = Some("schematic".to_string());
        redraw.caption = Some("Küme ayrımı".to_string());
        let audit = make_audit(vec![redraw.clone()]);
        let report = audit.validate(&inventory(vec![1]), root.path());
        assert!(
            report
                .unresolved
                .iter()
                .any(|item| item.contains("şematik"))
        );
        redraw.caption = Some("Küme ayrımı (şematik)".to_string());
        let audit = make_audit(vec![redraw]);
        assert!(audit.validate(&inventory(vec![1]), root.path()).passed);
    }

    #[test]
    fn schema_one_migrates_to_unverified_schema_two_with_a_backup() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("visual-audit.json");
        let legacy = br#"{
  "schema_version": 1,
  "source_pages": [
    {"source":"PD0","page":1,"decision":"text","reason":"legacy decision"}
  ]
}
"#;
        std::fs::write(&path, legacy).expect("legacy audit");
        let loaded = VisualAudit::load_with_migration(&path).expect("load legacy");
        let migration = loaded.migration.expect("migration");
        assert_eq!(migration.from_schema, 1);
        assert_eq!(migration.to_schema, VISUAL_AUDIT_SCHEMA_VERSION);
        assert_eq!(migration.migrated_entries, 1);
        assert_eq!(loaded.audit.source_pages[0].origin(), Some("legacy"));
        assert!(!loaded.audit.source_pages[0].reviewed());
        assert_eq!(
            loaded.audit.source_pages[0].review_status(),
            Some("legacy-unverified")
        );
        let report = loaded.audit.validate(&inventory(vec![1]), directory.path());
        assert!(!report.passed);
        assert!(
            report
                .unresolved
                .iter()
                .any(|issue| issue.contains("legacy-unverified"))
        );
        assert_eq!(std::fs::read(&path).expect("read-only load"), legacy);

        let written = loaded.audit.save(&path).expect("save schema two");
        assert_eq!(written.migration, Some(migration));
        let backup = written.backup_path.expect("backup");
        assert_eq!(std::fs::read(&backup).expect("backup bytes"), legacy);
        let saved: Value =
            serde_json::from_slice(&std::fs::read(&path).expect("saved audit")).expect("JSON");
        assert_eq!(saved["schema_version"], VISUAL_AUDIT_SCHEMA_VERSION);
        assert_eq!(saved["candidate_reviews"], serde_json::json!([]));
        assert_eq!(saved["source_pages"][0]["origin"], "legacy");
        assert_eq!(saved["source_pages"][0]["reviewed"], false);
        assert_eq!(
            saved["source_pages"][0]["review_status"],
            "legacy-unverified"
        );

        let repeated = VisualAudit::load(&path)
            .expect("load schema two")
            .save(&path)
            .expect("repeat save");
        assert!(repeated.migration.is_none());
        assert!(repeated.backup_path.is_none());
    }

    #[test]
    fn reviewed_provenance_requires_identity_and_rfc3339_time() {
        let mut reviewed = entry(1, "text");
        reviewed.set_provenance(
            "manual",
            true,
            "reviewed",
            Some("reviewer"),
            Some("yesterday"),
            "page",
        );
        let report = make_audit(vec![reviewed]).validate(&inventory(vec![1]), Path::new("."));
        assert!(
            report
                .unresolved
                .iter()
                .any(|issue| issue.contains("RFC3339"))
        );

        let mut reviewed = entry(1, "text");
        reviewed.set_provenance("manual", true, "reviewed", None, None, "page");
        let report = make_audit(vec![reviewed]).validate(&inventory(vec![1]), Path::new("."));
        assert!(
            report
                .unresolved
                .iter()
                .any(|issue| issue.contains("reviewed_by"))
        );
    }

    #[test]
    fn concurrent_decision_upserts_preserve_every_page() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("visual-audit.json");
        let mut threads = Vec::new();
        for page in 1..=6 {
            let path = path.clone();
            threads.push(std::thread::spawn(move || {
                VisualAudit::upsert(&path, entry(page, "text")).expect("upsert");
            }));
        }
        for thread in threads {
            thread.join().expect("writer");
        }
        let audit = VisualAudit::load(&path).expect("load");
        assert_eq!(audit.schema_version, VISUAL_AUDIT_SCHEMA_VERSION);
        assert_eq!(audit.source_pages.len(), 6);
        assert!(
            audit
                .source_pages
                .windows(2)
                .all(|pair| pair[0].page < pair[1].page)
        );
    }

    #[test]
    fn corrupt_audit_is_not_silently_reset_by_upsert() {
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("visual-audit.json");
        std::fs::write(&path, b"{broken").expect("corrupt audit");
        assert!(VisualAudit::upsert(&path, entry(1, "text")).is_err());
        assert_eq!(std::fs::read(&path).expect("original"), b"{broken");
    }

    #[test]
    fn corrupt_canonical_candidates_block_without_layout_fallback() {
        let directory = tempfile::tempdir().expect("tempdir");
        let report = crate::visual_candidates::CandidateReport {
            guide: Some("test".to_string()),
            source: "PD0".to_string(),
            source_digest: "digest".to_string(),
            source_pages: 10,
            scorer_version: SCORER_VERSION,
            counts: crate::visual_candidates::CandidateCounts::default(),
            candidates: Vec::new(),
            next: None,
            policy: "test".to_string(),
        };
        let written =
            CandidateManifest::write_source(directory.path(), &report).expect("candidate write");
        std::fs::write(&written.canonical_path, b"{broken").expect("corrupt canonical");
        let audit = make_audit(Vec::new());
        let report = audit.validate_with_gate(
            Path::new(""),
            &inventory(vec![]),
            directory.path(),
            "required",
            &[],
            50,
        );
        assert!(!report.passed);
        assert_eq!(report.basis, "candidate-error");
        assert!(
            report
                .unresolved
                .iter()
                .any(|issue| issue.contains("candidate manifest is corrupt"))
        );
    }

    #[test]
    fn candidate_page_count_is_part_of_staleness() {
        let directory = tempfile::tempdir().expect("tempdir");
        let report = crate::visual_candidates::CandidateReport {
            guide: Some("test".to_string()),
            source: "PD0".to_string(),
            source_digest: "digest".to_string(),
            source_pages: 9,
            scorer_version: SCORER_VERSION,
            counts: crate::visual_candidates::CandidateCounts::default(),
            candidates: Vec::new(),
            next: None,
            policy: "test".to_string(),
        };
        CandidateManifest::write_source(directory.path(), &report).expect("candidate write");
        let gate = figure_gate(directory.path(), &inventory(vec![]), &[], 50);
        assert_eq!(gate.basis, "layout-blocks");
        assert!(
            gate.stale
                .as_deref()
                .is_some_and(|reason| reason.contains("page count"))
        );
    }
}
