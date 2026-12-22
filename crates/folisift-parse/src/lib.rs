//! liteparse adapter, source inventory and page rendering.
//!
//! The production parser is liteparse only. OCR is disabled; low-text pages
//! are routed to rendered screenshots for the host agent to inspect.

pub mod audit;
pub mod brief;
pub mod coverage;
pub mod error;
pub mod font_program;
pub mod graph;
pub mod guide_plan;
pub mod heading;
pub mod hint;
pub mod insights;
pub mod internal_links;
pub mod inventory;
pub mod layout;
pub mod manifest;
pub mod ocr;
pub mod outline;
pub mod parser;
pub mod pdfium;
pub mod render;
pub mod revision_coverage;
pub mod source_cache;
pub mod source_read;
pub mod table;
pub mod text;
pub mod text_normalize;
pub mod visual;
pub mod visual_assets;
pub mod visual_audit;
pub mod visual_candidates;
pub mod visual_classify;
pub mod visual_plan;
pub mod visual_quality;
pub mod visual_score;
pub mod visual_workflow;

pub use audit::{
    AuditConfig, AuditOptions, ImageBox, LAYOUT_VIOLATION_LIMIT, LayoutAudit, LayoutViolation,
    LayoutViolationKind, MISSING_GLYPH_DETAIL_LIMIT, MissingGlyphDetail, OutlineAnchor,
    OutlinePage, PageAudit, ViolationSource, audit_pdf, audit_pdf_with, audit_pdf_with_config,
    image_boxes, outline_anchors, outline_pages,
};
pub use brief::{
    BRIEF_CACHE_VERSION, BriefSection, SectionBrief, SectionRead, SourceSection, chapter_brief,
    find_section, read_section, read_section_mode, section_brief, section_brief_cached,
    section_candidates, source_sections,
};
pub use coverage::{
    CoverageReport, DEFAULT_THRESHOLD, MIN_SECTION_CHARS, check_coverage, guide_body_chars,
    todo_sections,
};
pub use error::{Error, Result};
pub use font_program::{
    FontCodeEvidence, FontProgramRecord, NormalizationReport, RawPageText, parse_with_font_programs,
};
pub use graph::{DocumentGraph, GRAPH_SCHEMA_VERSION, GraphEdge, GraphNode};
pub use hint::{
    CoverageHint, coverage_hints, coverage_hints_with_manifest, heading_has_range,
    heading_range_contains,
};
pub use insights::{extract_insights, extract_insights_with};
pub use internal_links::{InternalLink, internal_links};
pub use inventory::{CanonicalSection, Heading, Inventory, PageRow, SourceInventory, Totals};
pub use layout::{
    BlockView, LAYOUT_SCHEMA_VERSION, LayoutBlock, LayoutBlockKind, LayoutCell, LayoutSummary,
    PageLayout, PageLayoutSummary, Rect as LayoutRect, SourceLayout, block_path, read_block_view,
    source_id, write_layouts,
};
pub use manifest::{
    CoverageManifest, CoverageStatus, HeadingEvidence, ManifestRow, manifest_row_number,
    number_specs, row_key,
};
pub use ocr::{
    OCR_PDFIUM_VERSION, OCR_PREPROCESSING_VERSION, OCR_RENDERER_VERSION,
    OCR_SIDECAR_SCHEMA_VERSION, build_ocr_sidecar, read_sidecar, sidecar_path,
    verify_ocr_environment,
};
pub use outline::{
    CanonicalHeading, HeadingOrigin, Outline, OutlineChapter, canonical_headings, skeleton_markdown,
};
pub use parser::{
    Analysis, AnalyzedSource, LiteparseParser, SourceParser, analyze_source, analyze_sources,
    analyze_sources_with_layout, parse_page_list,
};
pub use pdfium::{PDFIUM_DIR_ENV, init as init_pdfium};
pub use render::CropBox;
pub use render::{PageImage, render_pages};
pub use revision_coverage::{
    RevisionCoverageReport, revision_coverage_issues, revision_coverage_report,
};
pub use source_cache::{LITEPARSE_VERSION, PageText, SourceCache, SourceText};
pub use source_read::{
    ReadSourceResult, SearchHit, SearchSourceResult, page_heading, query_snippet, read_source,
    read_source_at, search_source,
};
pub use table::{BBox, ExtractedTable, extract_tables};
pub use text::LOW_TEXT_THRESHOLD;
pub use text_normalize::{
    FONT_MAPPING_CORPUS_VERSION, FontCodeResolution, GlyphIdentity, TEXT_NORMALIZATION_VERSION,
};
pub use visual::{VisualPage, VisualReport, compare_pdfs};
pub use visual_assets::{CropAsset, NativeAsset, crop_from_bbox, extract_native, render_crop};
pub use visual_audit::{
    CandidateReview, DECISIONS as VISUAL_DECISIONS, LEGACY_VISUAL_AUDIT_SCHEMA_VERSION,
    ReviewUpdate, VISUAL_AUDIT_SCHEMA_VERSION, VisualAudit, VisualAuditLoad, VisualAuditMigration,
    VisualAuditWriteReport, VisualEntry, VisualReport as GuideVisualReport,
};
pub use visual_candidates::{
    CANDIDATE_INDEX_PATH, CANDIDATE_MANIFEST_SCHEMA_VERSION, CANDIDATE_STORAGE_DIR,
    CandidateCounts, CandidateIndexRebuildReport, CandidateIndexStatus, CandidateManifest,
    CandidateReport, CandidateSource, CandidateStorage, CandidateStoreSnapshot,
    CandidateWriteReport, SCORER_VERSION as VISUAL_SCORER_VERSION, VisualCandidate,
    candidate_manifest_filename, collect_candidates,
};
pub use visual_plan::{
    ApplyOutcome as VisualApplyOutcome, DEFAULT_MIN_SCORE as VISUAL_DEFAULT_MIN_SCORE,
    ReviewOutcome as VisualReviewOutcome, SEED_CANDIDATE_SCOPE, SEED_ORIGIN, SEED_PAGE_SCOPE,
    VisualPlan, apply_seed, build_plan as build_visual_plan,
    build_plan_with_keys as build_visual_plan_with_keys, page_key as visual_page_key,
    plan_report as visual_plan_report, review_candidates as review_visual_candidates,
    seed_audit as visual_seed_audit, suggested_decision as visual_suggested_decision,
};
pub use visual_quality::QualityReport;
pub use visual_workflow::{
    AssetReport as VisualAssetReport, DecisionInput as VisualDecisionInput,
    DecisionOutcome as VisualDecisionOutcome, apply_decision as apply_visual_decision,
    assets as visual_assets_report, validate_decision as validate_visual_decision,
};
