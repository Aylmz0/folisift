//! Shared guide-build orchestration.
//!
//! Both hosts call this service so structure, genre, layout, coverage, visual
//! and revision gates cannot drift. Hosts still own their JSON presentation.

pub mod gates;
pub mod restyle;

use std::path::{Path, PathBuf};

use folisift_core::{
    Guide, StyleProfile, Workspace, gates as core_gates, guide_plan::GuidePlan, version,
};
use folisift_parse::{
    AuditConfig, AuditOptions, CoverageManifest, GuideVisualReport, Inventory, LayoutAudit,
    VisualAudit, analyze_sources, check_coverage,
};
use folisift_render::{RenderOptions, Rendered, render, styles};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Core(#[from] folisift_core::Error),
    #[error(transparent)]
    Parse(#[from] folisift_parse::Error),
    #[error(transparent)]
    Render(#[from] folisift_render::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Message(String),
    #[error("{message}")]
    BuildFailure {
        message: String,
        draft_path: Option<PathBuf>,
        report: gates::GateReport,
    },
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn build_failure(&self) -> Option<(&str, Option<&Path>)> {
        match self {
            Self::BuildFailure {
                message,
                draft_path,
                ..
            } => Some((message, draft_path.as_deref())),
            _ => None,
        }
    }

    pub fn gate_report(&self) -> Option<&gates::GateReport> {
        match self {
            Self::BuildFailure { report, .. } => Some(report),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BuildRequest {
    pub slug: String,
    pub content: Option<PathBuf>,
    pub output: Option<PathBuf>,
    pub check: bool,
    pub all_gates: bool,
}

#[derive(Debug)]
pub struct BuildOutcome {
    pub output: PathBuf,
    pub rendered: Rendered,
    pub style: StyleProfile,
    pub style_rationale: Option<String>,
    pub markdown: String,
    pub layout: Option<LayoutAudit>,
    pub coverage: Option<folisift_parse::CoverageReport>,
    pub visual: Option<GuideVisualReport>,
    pub revision_coverage: bool,
    pub genre_passed: bool,
    pub passed: Option<bool>,
    pub incremental: Option<serde_json::Value>,
    pub outline: Vec<folisift_parse::OutlinePage>,
    pub section_pages: Vec<SectionPage>,
    pub parse_cache_hit: bool,
    pub coverage_source: Option<String>,
    pub coverage_warning: Option<String>,
    pub plan: PlanExpectationReport,
    pub gates: gates::GateReport,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SectionPage {
    pub heading: String,
    pub page: usize,
    pub matched_outline: String,
}

/// Result of reading `data/guide-plan.json` against the current digests. A
/// stale or malformed plan is advisory: hosts must fall back to legacy
/// Markdown-derived expectations.
#[derive(Debug, Clone)]
pub struct PlanState {
    pub path: PathBuf,
    pub present: bool,
    pub fresh: bool,
    pub plan: Option<GuidePlan>,
    pub warning: Option<String>,
}

impl PlanState {
    fn absent(path: PathBuf, warning: Option<String>) -> Self {
        Self {
            path,
            present: false,
            fresh: false,
            plan: None,
            warning,
        }
    }
}

/// Expected H1/TOC/TODO/A–G slot report used by `qa_guide` and the build gate.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PlanExpectationReport {
    /// `guide-plan` for a digest-matching plan, otherwise `legacy`.
    pub source: String,
    pub fresh: bool,
    pub warning: Option<String>,
    pub expected_h1: Vec<String>,
    pub expected_toc: Vec<String>,
    pub todo_sections: Vec<String>,
    pub expected_todos: Vec<String>,
    pub required_slots: Vec<String>,
    pub missing_slots: Vec<String>,
}

/// Read the derived plan and check its stable digests without rewriting it.
/// `inventory` may be supplied by the caller; otherwise the stored inventory
/// file is used. Missing inventory makes the plan stale (legacy behavior).
pub fn plan_state(guide: &Guide, markdown: &str, inventory: Option<&Inventory>) -> PlanState {
    let path = guide.dir.join("data/guide-plan.json");
    let Ok(plan) = GuidePlan::read(&path) else {
        return PlanState::absent(
            path,
            Some("guide plan is absent or unreadable; using legacy expectations".to_string()),
        );
    };
    let stored = if inventory.is_none() {
        stored_inventory(guide)
    } else {
        None
    };
    let Some(inventory) = inventory.or(stored.as_ref()) else {
        return PlanState {
            path,
            present: true,
            fresh: false,
            plan: None,
            warning: Some(
                "guide plan is stale: data/inventory.json is missing or does not match sources"
                    .to_string(),
            ),
        };
    };
    let config_digest = config_digest(guide);
    let stale = plan.guide != guide.slug
        || plan.structure != guide.style().structure
        || plan.stale(
            &folisift_parse::guide_plan::inventory_digest(inventory),
            blake3::hash(markdown.as_bytes()).to_hex().as_ref(),
            config_digest.as_deref().unwrap_or_default(),
        );
    if stale {
        PlanState {
            path,
            present: true,
            fresh: false,
            plan: None,
            warning: Some(
                "guide plan is stale; using legacy Markdown-derived expectations. Run `folisift guide-plan --action plan` to refresh it"
                    .to_string(),
            ),
        }
    } else {
        PlanState {
            path,
            present: true,
            fresh: true,
            plan: Some(plan),
            warning: None,
        }
    }
}

fn stored_inventory(guide: &Guide) -> Option<Inventory> {
    let path = guide.inventory.as_ref()?;
    let bytes = std::fs::read(path).ok()?;
    let inventory: Inventory = serde_json::from_slice(&bytes).ok()?;
    inventory
        .matches_sources(&guide.sources)
        .then_some(inventory)
}

fn config_digest(guide: &Guide) -> Option<String> {
    let bytes = std::fs::read(guide.dir.join("config.json")).ok()?;
    Some(blake3::hash(&bytes).to_hex().to_string())
}

fn sorted_unique(values: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut values = values.into_iter().collect::<Vec<_>>();
    values.sort();
    values.dedup();
    values
}

/// Build the expectation report from a fresh plan, or from Markdown when the
/// plan is stale/absent. Expected H1/TOC come from plan level-1 guide sections;
/// TODO and slot lists stay consistent with the active coverage source.
pub fn plan_expectations(
    guide: &Guide,
    markdown: &str,
    state: &PlanState,
) -> PlanExpectationReport {
    let language = &guide.style().language;
    let required_slots =
        folisift_core::structures::scaffold_sections(&guide.style().structure, language)
            .into_iter()
            .map(|(title, _, _)| title)
            .collect::<Vec<_>>();
    let legacy_h1 = expected_h1_titles(markdown);
    let legacy_toc = expected_toc_titles(markdown);
    let actual_todos = folisift_parse::todo_sections(markdown);
    if let Some(plan) = &state.plan {
        let guide_sections = plan
            .sections
            .iter()
            .filter(|section| {
                section.placement == folisift_core::guide_plan::SectionPlacement::Guide
            })
            .collect::<Vec<_>>();
        let level_one = || {
            guide_sections
                .iter()
                .filter(|section| section.level <= 1)
                .map(|section| section.title.clone())
        };
        let expected_h1 = sorted_unique(level_one());
        let expected_toc = if expected_h1.is_empty() {
            legacy_toc.clone()
        } else {
            expected_h1.clone()
        };
        let slot_titles = guide_sections
            .iter()
            .filter(|section| section.required_by.as_deref() == Some(plan.structure.as_str()))
            .map(|section| section.title.clone())
            .collect::<Vec<_>>();
        let missing_slots = required_slots
            .iter()
            .filter(|title| !slot_titles.iter().any(|slot| slot == *title))
            .cloned()
            .collect::<Vec<_>>();
        return PlanExpectationReport {
            source: "guide-plan".to_string(),
            fresh: true,
            warning: state.warning.clone(),
            expected_h1: if expected_h1.is_empty() {
                legacy_h1
            } else {
                expected_h1
            },
            expected_toc,
            todo_sections: actual_todos,
            expected_todos: sorted_unique(plan.todos.iter().map(|todo| todo.section_id.clone())),
            required_slots,
            missing_slots,
        };
    }
    let headings = markdown
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("## "))
        .map(str::trim)
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let missing_slots = required_slots
        .iter()
        .filter(|title| {
            !headings
                .iter()
                .any(|heading| heading.contains(title.as_str()))
        })
        .cloned()
        .collect::<Vec<_>>();
    PlanExpectationReport {
        source: "legacy".to_string(),
        fresh: false,
        warning: state.warning.clone(),
        expected_h1: legacy_h1,
        expected_toc: legacy_toc,
        todo_sections: actual_todos.clone(),
        expected_todos: actual_todos,
        required_slots,
        missing_slots,
    }
}

fn record_failure(report: &mut gates::GateReport, name: &str, messages: Vec<String>) {
    report.push(gates::GateResult::fail(
        name,
        messages
            .into_iter()
            .map(|message| gates::GateIssue::new("BUILD_GATE", message))
            .collect(),
    ));
}

macro_rules! gate_failure {
    ($report:expr, $request:expr, $name:expr, $message:expr, $staged:expr) => {{
        let message = $message;
        record_failure($report, $name, vec![message.clone()]);
        if !$request.all_gates {
            return Err(fail_with_draft(message, $staged, $report.clone()));
        }
    }};
}

fn fail_with_draft(
    message: String,
    staged: &mut Option<StagedPdf>,
    report: gates::GateReport,
) -> Error {
    let draft_path = staged.take().and_then(|staged| staged.persist_draft().ok());
    let mut message = message;
    if let Some(path) = &draft_path {
        message.push_str(&format!("\ndraft_path: {}", path.display()));
    }
    let mut report = report;
    report.complete_missing();
    let report_draft_path = draft_path.as_ref().map(|path| path.display().to_string());
    report.draft_path = report_draft_path.clone();
    report = report.finish(false, report_draft_path);
    Error::BuildFailure {
        message,
        draft_path,
        report,
    }
}

pub async fn build(workspace: &Workspace, request: BuildRequest) -> Result<BuildOutcome> {
    if request.all_gates && !request.check {
        return Err(Error::Message("all_gates requires check=true".to_string()));
    }
    let mut gate_report = gates::GateReport::new();
    let guide = Guide::load(workspace, &request.slug)?;
    let content_path = match &request.content {
        Some(path) => workspace.resolve_read(path)?,
        None => guide.content.clone(),
    };
    if content_path.extension().and_then(|value| value.to_str()) != Some("md") {
        return Err(Error::Message(format!(
            "{} is not Markdown; pass content=guides/<slug>/guide.md",
            content_path.display()
        )));
    }
    let output_path = match &request.output {
        Some(path) => workspace.resolve_write(path)?,
        None => guide.output.clone(),
    };
    let markdown = std::fs::read_to_string(&content_path)?;
    let plan_state = plan_state(&guide, &markdown, None);
    let expectations = plan_expectations(&guide, &markdown, &plan_state);
    let incremental = incremental_report(&guide, &markdown)?;
    let style = guide.style();
    let source_names = guide
        .config
        .sources
        .iter()
        .filter_map(|source| {
            Path::new(source)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .map(ToString::to_string)
        })
        .collect::<Vec<_>>();
    let rendered = render(
        &markdown,
        &RenderOptions {
            guide_root: &guide.dir,
            title: &guide.config.title,
            subtitle: "",
            course: "",
            language: &guide.config.language,
            sources: &source_names,
            style: Some(&style),
            styles_root: Some(workspace.root()),
            cache_dir: Some(&workspace.root().join("data/cache/build")),
            font_dirs: &guide.font_dirs,
            date: guide.config.date.as_deref(),
            author: guide.config.author.as_deref(),
            keywords: &guide.config.keywords,
            pdf_ua: guide.config.pdf_ua,
        },
    )?;

    let mut staged = if request.check {
        Some(StagedPdf::create(&output_path, &rendered.pdf)?)
    } else {
        write_pdf(&output_path, &rendered.pdf)?;
        None
    };
    let audit_path = staged
        .as_ref()
        .map_or(output_path.as_path(), StagedPdf::path);

    let mut layout = None;
    let mut coverage = None;
    let mut visual = None;
    let mut revision_coverage = false;
    let mut parse_cache_hit = false;
    let genre_ok = true;
    let mut visual_passed = None;
    let mut coverage_source = None;
    let mut coverage_warning = None;
    if request.check {
        let issues = core_gates::genre_issues(&style.structure, &markdown);
        if !issues.is_empty() {
            gate_failure!(
                &mut gate_report,
                request,
                "grammar",
                format!(
                    "{} grammar failed:\n- {}",
                    style.structure,
                    issues.join("\n- ")
                ),
                &mut staged
            );
        }
        let pua = folisift_core::Diagnostic::lint_pua_and_controls(&markdown);
        if !pua.is_empty() {
            gate_failure!(
                &mut gate_report,
                request,
                "content-pua",
                pua.iter()
                    .take(8)
                    .map(|diagnostic| diagnostic.message.clone())
                    .collect::<Vec<_>>()
                    .join("\n"),
                &mut staged
            );
        } else {
            gate_report.push(gates::GateResult::pass("content-pua"));
        }
        let mut audit_config = audit_config_for(workspace, &style)?;
        apply_audit_policy(&mut audit_config.options, &guide);
        let expected_h1 = if expectations.fresh && !expectations.expected_h1.is_empty() {
            expectations.expected_h1.clone()
        } else {
            expected_h1_titles(&markdown)
        };
        let expected_toc = if expectations.fresh && !expectations.expected_toc.is_empty() {
            expectations.expected_toc.clone()
        } else {
            expected_toc_titles(&markdown)
        };
        audit_config = audit_config
            .with_expected_h1(expected_h1)
            .with_expected_toc(expected_toc);
        match folisift_parse::audit_pdf_with_config(audit_path, None, audit_config) {
            Ok(report) => {
                if !report.passed && report.issues.is_empty() {
                    gate_failure!(
                        &mut gate_report,
                        request,
                        "rendered-artifact",
                        "rendered artifact audit failed without itemized issues".to_string(),
                        &mut staged
                    );
                }
                if !report.underfilled_pages.is_empty() {
                    let pages = report
                        .underfilled_pages
                        .iter()
                        .map(|page| page.page)
                        .collect::<Vec<_>>();
                    gate_failure!(
                        &mut gate_report,
                        request,
                        "rendered-artifact",
                        format!("underfilled body pages: {pages:?}"),
                        &mut staged
                    );
                }
                let mut page_issues = core_gates::page_count_issues(&style.structure, report.pages);
                page_issues.extend(core_gates::page_range_issues(
                    guide.config.target_pages.as_deref(),
                    report.pages,
                ));
                if !page_issues.is_empty() {
                    gate_failure!(
                        &mut gate_report,
                        request,
                        "page-budget",
                        page_issues.join("\n"),
                        &mut staged
                    );
                }
                if !report.passed
                    && !gate_report.gates.iter().any(|gate| {
                        gate.name == "rendered-artifact" && gate.status == gates::GateStatus::Fail
                    })
                {
                    gate_failure!(
                        &mut gate_report,
                        request,
                        "rendered-artifact",
                        format!(
                            "rendered artifact audit failed:\n- {}",
                            report.issues.join("\n- ")
                        ),
                        &mut staged
                    );
                }
                layout = Some(report);
            }
            Err(error) => {
                gate_failure!(
                    &mut gate_report,
                    request,
                    "rendered-artifact",
                    error.to_string(),
                    &mut staged
                );
            }
        }
        if layout.is_some() {
            if !gate_report
                .gates
                .iter()
                .any(|gate| gate.name == "rendered-artifact")
            {
                gate_report.push(gates::GateResult::pass("rendered-artifact"));
            }
            if !gate_report
                .gates
                .iter()
                .any(|gate| gate.name == "page-budget")
            {
                gate_report.push(gates::GateResult::pass("page-budget"));
            }
        }

        let coverage_gate = core_gates::uses_course_coverage(&style.structure)
            || core_gates::uses_revision_coverage(&style.structure);
        let manifest_gate = guide
            .config
            .audit
            .as_ref()
            .and_then(|policy| policy.manifest_gate.as_deref());
        if let Some(gate) = manifest_gate
            && !matches!(gate, "combined" | "review" | "generated" | "legacy")
        {
            record_failure(
                &mut gate_report,
                "config",
                vec![format!(
                    "unknown manifest_gate {gate:?}; use combined, review, generated or legacy"
                )],
            );
            gate_report.block(&["visual", "coverage"], "config");
            return Err(fail_with_draft(
                format!(
                    "unknown manifest_gate {gate:?}; use combined, review, generated or legacy"
                ),
                &mut staged,
                gate_report.clone(),
            ));
        }
        let visual_gate = guide
            .config
            .audit
            .as_ref()
            .and_then(|policy| policy.visual_gate.as_deref())
            .unwrap_or("warn");
        if !matches!(visual_gate, "off" | "warn" | "required") {
            record_failure(
                &mut gate_report,
                "config",
                vec![format!(
                    "unknown visual_gate {visual_gate:?}; use off, warn or required"
                )],
            );
            gate_report.block(&["visual", "coverage"], "config");
            return Err(fail_with_draft(
                format!("unknown visual_gate {visual_gate:?}; use off, warn or required"),
                &mut staged,
                gate_report.clone(),
            ));
        }
        let include_figures = visual_gate != "off";
        let audit_exists = guide.visual_audit().is_file();
        if visual_gate == "off" {
            visual = Some(GuideVisualReport::skipped("off"));
            visual_passed = Some(true);
        }
        let needs_inventory = coverage_gate || audit_exists || visual_gate == "required";
        let inventory = if needs_inventory {
            match load_inventory(&guide).await {
                Ok((inventory, cached)) => {
                    parse_cache_hit = cached;
                    Some(inventory)
                }
                Err(error) => {
                    record_failure(&mut gate_report, "inventory", vec![error.to_string()]);
                    gate_report.block(&["visual", "coverage"], "inventory");
                    return Err(fail_with_draft(
                        error.to_string(),
                        &mut staged,
                        gate_report.clone(),
                    ));
                }
            }
        } else {
            gate_report.push(gates::GateResult::pass("inventory"));
            None
        };

        if let Some(inventory) = inventory.as_ref() {
            let low_text_pages = inventory.totals.low_text_pages;
            let needs_visual = visual_gate != "off"
                && (low_text_pages > 0
                    || (include_figures && (audit_exists || visual_gate == "required")));
            if needs_visual {
                if audit_exists {
                    let loaded_audit = match VisualAudit::load(&guide.visual_audit()) {
                        Ok(audit) => Some(audit),
                        Err(error) => {
                            gate_failure!(
                                &mut gate_report,
                                request,
                                "visual",
                                error.to_string(),
                                &mut staged
                            );
                            None
                        }
                    };
                    if let Some(audit) = loaded_audit {
                        let intentional = guide
                            .config
                            .audit
                            .as_ref()
                            .map_or(&[][..], |policy| policy.intentional_pages.as_slice());
                        let min_score = guide
                            .config
                            .audit
                            .as_ref()
                            .and_then(|policy| policy.visual_min_score)
                            .unwrap_or(50);
                        let mut report = audit.validate_with_gate(
                            std::path::Path::new(""),
                            inventory,
                            &guide.dir,
                            visual_gate,
                            intentional,
                            u32::from(min_score),
                        );
                        report.visual_gate = visual_gate.to_string();
                        report.advisory = visual_gate != "required";
                        if visual_gate == "required" && report.basis != "candidates" {
                            gate_failure!(
                                &mut gate_report,
                                request,
                                "visual",
                                format!(
                                    "visual gate is required but data/visual-candidates.json is missing or stale; run `folisift visual candidates --guide {} --source <source> --write`",
                                    guide.slug
                                ),
                                &mut staged
                            );
                        }
                        if let Some(budget) = guide
                            .config
                            .audit
                            .as_ref()
                            .and_then(|policy| policy.visual_budget.as_ref())
                        {
                            if !matches!(budget.mode.as_str(), "warn" | "required") {
                                gate_failure!(
                                    &mut gate_report,
                                    request,
                                    "visual-budget",
                                    format!(
                                        "unknown visual_budget.mode {:?}; use warn or required",
                                        budget.mode
                                    ),
                                    &mut staged
                                );
                            }
                            let embedded = audit
                                .source_pages
                                .iter()
                                .filter(|entry| {
                                    matches!(entry.decision.as_str(), "embed_crop" | "embed_image")
                                })
                                .count();
                            let mut over = Vec::new();
                            if let Some(max) = budget.max_per_guide
                                && embedded > max
                            {
                                over.push(format!(
                                    "guide has {embedded} embedded visuals; soft max is {max}"
                                ));
                            }
                            if let Some(max) = budget.max_per_source {
                                let mut per_source =
                                    std::collections::BTreeMap::<&str, usize>::new();
                                for entry in &audit.source_pages {
                                    if matches!(
                                        entry.decision.as_str(),
                                        "embed_crop" | "embed_image"
                                    ) {
                                        *per_source.entry(entry.source.as_str()).or_default() += 1;
                                    }
                                }
                                for (source, count) in per_source {
                                    if count > max {
                                        over.push(format!(
                                        "{source} has {count} embedded visuals; soft max is {max}"
                                    ));
                                    }
                                }
                            }
                            if let Some(percent) = budget.max_visual_page_share_percent
                                && inventory.totals.pages > 0
                                && (embedded * 100) / inventory.totals.pages > usize::from(percent)
                            {
                                over.push(format!(
                                "embedded visuals cover {}% of source pages; soft max is {percent}%",
                                (embedded * 100) / inventory.totals.pages
                            ));
                            }
                            if !over.is_empty() {
                                let message = format!("visual budget: {}", over.join("; "));
                                if budget.mode == "required" {
                                    gate_failure!(
                                        &mut gate_report,
                                        request,
                                        "visual-budget",
                                        message.clone(),
                                        &mut staged
                                    );
                                }
                                report.warnings.push(message);
                            }
                        }
                        let passed = report.passed;
                        visual_passed = Some(passed);
                        if !passed {
                            gate_failure!(
                                &mut gate_report,
                                request,
                                "visual",
                                format!(
                                    "visual audit failed: {} low-text missing, {} figure/table missing, {} unresolved",
                                    report.missing_low_text.len(),
                                    report.missing_figures.len(),
                                    report.unresolved.len()
                                ),
                                &mut staged
                            );
                        }
                        visual = Some(report);
                    }
                } else {
                    gate_failure!(
                        &mut gate_report,
                        request,
                        "visual",
                        format!(
                            "visual audit is required ({visual_gate}) but visual-audit.json is missing; {} low-text page(s) need decisions",
                            low_text_pages
                        ),
                        &mut staged
                    );
                }
            }
        }

        if coverage_gate {
            let inventory = inventory.as_ref().ok_or_else(|| {
                Error::Message("inventory unavailable for the coverage gate".to_string())
            })?;
            if core_gates::uses_revision_coverage(&style.structure) {
                let report = folisift_parse::revision_coverage_report(inventory, &markdown);
                if let Some(path) = &guide.coverage {
                    report.write_markdown(path)?;
                }
                if !report.passed {
                    gate_failure!(
                        &mut gate_report,
                        request,
                        "coverage",
                        format!(
                            "revision source coverage failed:\n- {}",
                            report.issues.join("\n- ")
                        ),
                        &mut staged
                    );
                }
                revision_coverage = true;
            } else {
                let allow_generated = guide
                    .config
                    .audit
                    .as_ref()
                    .and_then(|policy| policy.manifest_gate.as_deref())
                    == Some("generated");
                let selected = match select_coverage_manifest(&guide, None, allow_generated) {
                    Ok(selected) => Some(selected),
                    Err(error) => {
                        gate_failure!(
                            &mut gate_report,
                            request,
                            "coverage",
                            error.to_string(),
                            &mut staged
                        );
                        None
                    }
                };
                if let Some(selected) = selected {
                    coverage_source = Some(selected.source);
                    coverage_warning = selected.warning;
                    let report = if let Some(manifest) = selected.manifest {
                        manifest.report(inventory, &markdown)
                    } else {
                        check_coverage(inventory, &markdown, folisift_parse::DEFAULT_THRESHOLD)
                    };
                    if let Some(path) = &guide.coverage {
                        report.write_markdown(path)?;
                    }
                    if !report.passed {
                        gate_failure!(
                            &mut gate_report,
                            request,
                            "coverage",
                            format!(
                                "coverage gate failed: {}/{} headings missing, {} empty sections",
                                report.missing,
                                report.total,
                                report.empty_sections.len()
                            ),
                            &mut staged
                        );
                    }
                    coverage = Some(report);
                }
            }
        } else {
            gate_report.push(gates::GateResult::pass("coverage"));
        }
        if !gate_report.gates.iter().any(|gate| gate.name == "visual") {
            gate_report.push(gates::GateResult::pass("visual"));
        }
        if !gate_report.gates.iter().any(|gate| gate.name == "config") {
            gate_report.push(gates::GateResult::pass("config"));
        }
        if !gate_report.gates.iter().any(|gate| gate.name == "grammar") {
            gate_report.push(gates::GateResult::pass("grammar"));
        }
        if !gate_report.failures().is_empty() {
            return Err(fail_with_draft(
                gate_report
                    .failures()
                    .iter()
                    .filter_map(|gate| {
                        gate.reason
                            .clone()
                            .or_else(|| gate.issues.first().map(|issue| issue.message.clone()))
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
                &mut staged,
                gate_report.clone(),
            ));
        }
    } else {
        gate_report.push(gates::GateResult::not_run("grammar"));
        gate_report.push(gates::GateResult::not_run("rendered-artifact"));
        gate_report.push(gates::GateResult::not_run("page-budget"));
        gate_report.push(gates::GateResult::not_run("config"));
        gate_report.push(gates::GateResult::not_run("inventory"));
        gate_report.push(gates::GateResult::not_run("visual"));
        gate_report.push(gates::GateResult::not_run("coverage"));
    }
    let coverage_passed = coverage
        .as_ref()
        .map(|report| report.passed)
        .or(revision_coverage.then_some(true));
    let passed = request.check.then(|| {
        core_gates::top_level_passed(
            layout.as_ref().is_some_and(|report| report.passed),
            genre_ok,
            coverage_passed,
            visual_passed,
        )
    });
    if passed == Some(false) {
        return Err(fail_with_draft(
            "one or more build gates did not pass".to_string(),
            &mut staged,
            gate_report.clone(),
        ));
    }
    gate_report = gate_report.finish(passed.unwrap_or(false), None);
    if let Some(staged) = staged {
        staged.commit()?;
    }
    let (outline, section_pages) = if request.check {
        let outline = folisift_parse::outline_pages(&output_path).unwrap_or_default();
        let section_pages = attribute_sections(&markdown, &outline);
        (outline, section_pages)
    } else {
        (Vec::new(), Vec::new())
    };
    Ok(BuildOutcome {
        output: output_path,
        rendered,
        style,
        style_rationale: guide.config.style_rationale,
        markdown,
        layout,
        coverage,
        visual,
        revision_coverage,
        genre_passed: genre_ok,
        passed,
        incremental: Some(incremental),
        outline,
        section_pages,
        parse_cache_hit,
        coverage_source,
        coverage_warning,
        plan: expectations,
        gates: gate_report,
    })
}

fn attribute_sections(markdown: &str, outline: &[folisift_parse::OutlinePage]) -> Vec<SectionPage> {
    let normalize = |value: &str| {
        value
            .chars()
            .filter(|character| character.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let mut rows = Vec::new();
    for line in markdown.lines() {
        let Some(heading) = line.strip_prefix("## ") else {
            continue;
        };
        let heading = heading.trim();
        let key = normalize(heading);
        if key.is_empty() {
            continue;
        }
        let matched = outline
            .iter()
            .find(|entry| normalize(&entry.title) == key)
            .or_else(|| {
                outline.iter().find(|entry| {
                    let title = normalize(&entry.title);
                    !title.is_empty() && (title.contains(&key) || key.contains(&title))
                })
            });
        if let Some(entry) = matched {
            rows.push(SectionPage {
                heading: heading.to_string(),
                page: entry.page,
                matched_outline: entry.title.clone(),
            });
        }
    }
    rows
}

fn incremental_report(guide: &Guide, markdown: &str) -> Result<serde_json::Value> {
    let mut current = std::collections::BTreeMap::new();
    let mut current_heading = String::from("(front)");
    let mut current_body = String::new();
    for line in markdown.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            current.insert(
                current_heading.clone(),
                folisift_render::content_hash(current_body.trim()),
            );
            current_heading = heading.trim().to_string();
            current_body.clear();
        } else {
            current_body.push_str(line);
            current_body.push('\n');
        }
    }
    current.insert(
        current_heading,
        folisift_render::content_hash(current_body.trim()),
    );
    let path = guide.dir.join("data/incremental-sections.json");
    let previous = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| {
            serde_json::from_str::<std::collections::BTreeMap<String, String>>(&text).ok()
        })
        .unwrap_or_default();
    let reused = current
        .iter()
        .filter(|(heading, hash)| previous.get(*heading) == Some(*hash))
        .count();
    let changed = current
        .iter()
        .filter(|(heading, hash)| previous.get(*heading) != Some(*hash))
        .map(|(heading, _)| heading.clone())
        .collect::<Vec<_>>();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(&current)
        .map_err(|error| Error::Message(format!("incremental report: {error}")))?;
    std::fs::write(&path, text + "\n")?;
    Ok(serde_json::json!({
        "reused_sections": reused,
        "rebuilt_sections": current.len().saturating_sub(reused),
        "layout_recomputed": true,
        "changed_headings": changed,
    }))
}

/// Audit a guide PDF with the guide's own margins and typography.
pub fn audit_guide(
    workspace: &Workspace,
    slug: &str,
    pdf: Option<&Path>,
    expected_pages: Option<usize>,
) -> Result<LayoutAudit> {
    let guide = Guide::load(workspace, slug)?;
    let mut config = audit_config_for(workspace, &guide.style())?;
    apply_audit_policy(&mut config.options, &guide);
    let markdown = std::fs::read_to_string(&guide.content).unwrap_or_default();
    config = config
        .with_expected_h1(expected_h1_titles(&markdown))
        .with_expected_toc(expected_toc_titles(&markdown));
    let pdf = pdf.map_or_else(|| guide.output.clone(), Path::to_path_buf);
    folisift_parse::audit_pdf_with_config(&pdf, expected_pages, config).map_err(Error::from)
}

/// One compact release report: build, coverage, audit, visual, cards, claims
/// and diagram counts. The report never hides a failed gate.
pub async fn qa(workspace: &Workspace, slug: &str) -> Result<serde_json::Value> {
    let outcome = build(
        workspace,
        BuildRequest {
            slug: slug.to_string(),
            content: None,
            output: None,
            check: true,
            all_gates: false,
        },
    )
    .await?;
    let guide = Guide::load(workspace, slug)?;
    let markdown = outcome.markdown.clone();
    let claims = folisift_core::claims::extract_claims(&markdown);
    let (inventory, parse_cache_hit) = load_inventory(&guide).await?;
    let source_chars = inventory
        .sources
        .iter()
        .map(|source| source.chars)
        .sum::<usize>();
    let intervals = folisift_core::cards::normalize_review_intervals(
        guide
            .config
            .review_intervals
            .clone()
            .unwrap_or_else(|| vec![1, 3, 7, 14, 30]),
    )
    .unwrap_or_else(|_| vec![1, 3, 7, 14, 30]);
    let cards = folisift_core::cards::cards_from_markdown_policy(
        &markdown,
        &guide.slug,
        &intervals,
        folisift_core::cards::CardPolicy::default(),
    );
    let definitions = cards
        .iter()
        .filter(|card| {
            card.tags
                .iter()
                .any(|tag| tag == "definition" || tag == "must-know")
        })
        .count();
    let diagram_specs = std::fs::read_dir(guide.dir.join("diagrams"))
        .map(|entries| {
            entries
                .filter_map(std::result::Result::ok)
                .filter(|entry| {
                    entry.path().extension().and_then(|value| value.to_str()) == Some("json")
                })
                .count()
        })
        .unwrap_or(0);
    let diagram_assets = count_files(&guide.dir.join("assets/generated"), "svg");
    let audit = outcome.layout.clone();
    let audit_passed = audit.as_ref().is_some_and(|report| report.passed);
    let underfilled = audit
        .as_ref()
        .map_or(0, |report| report.underfilled_pages.len());
    let passed = outcome.passed.unwrap_or(false) && audit_passed && underfilled == 0;
    let source_digests = inventory
        .sources
        .iter()
        .map(|source| {
            serde_json::json!({
                "filename": source.filename,
                "digest": source.source_digest,
                "pages": source.pages,
            })
        })
        .collect::<Vec<_>>();
    Ok(serde_json::json!({
        "guide": guide.slug,
        "passed": passed,
        "build": {
            "passed": outcome.passed,
            "pages": outcome.rendered.pages,
            "content_hash": outcome.rendered.content_hash,
            "cache_hit": outcome.rendered.cache_hit,
            "output": outcome.output.display().to_string(),
            "warnings": outcome.rendered.warnings,
            "section_pages": outcome.section_pages,
            "parse_cache_hit": outcome.parse_cache_hit,
        },
        "determinism": {
            "version": version::VERSION,
            "build": version::BUILD,
            "mcp_tool_schema_version": version::MCP_TOOL_SCHEMA_VERSION,
            "content_hash": outcome.rendered.content_hash,
            "source_digests": source_digests,
            "style": outcome.style,
            "seed": "deterministic-page-order-v1",
            "ocr": "off; explicit opt-in",
            "reranker": "off; benchmark-gated",
        },
        "outline": outcome.outline,
        "cost": {
            "source_pages": inventory.totals.pages,
            "source_chars": source_chars,
            "source_words": inventory.totals.words,
            "guide_chars": markdown.chars().count(),
            "guide_words": markdown.split_whitespace().count(),
            "sections": markdown.lines().filter(|line| line.trim_start().starts_with("## ")).count(),
            "build_iterations": 1,
            "cache_hit": outcome.rendered.cache_hit,
            "parse_cache_hit": parse_cache_hit,
            "estimated_source_tokens": (source_chars as f64 / 4.0).ceil() as usize,
            "estimated_guide_tokens": (markdown.chars().count() as f64 / 4.0).ceil() as usize,
        },
        "coverage": outcome.coverage,
        "coverage_source": outcome.coverage_source,
        "coverage_warning": outcome.coverage_warning,
        "plan": outcome.plan,
        "audit": audit,
        "visual": outcome.visual,
        "cards": {
            "count": cards.len(),
            "total": cards.len(),
            "recall": cards.len().saturating_sub(definitions),
            "definitions": definitions,
            "includes_definitions": true,
            "review_intervals": intervals,
            "warning": if cards.is_empty() {
                Some("no recall/answer pairs")
            } else if definitions > 0 && cards.len() == definitions {
                Some("no recall blocks; only definition cards")
            } else {
                None
            },
        },
        "claims": {
            "total": claims.total,
            "referenced": claims.referenced,
            "unreferenced": claims.unreferenced,
            "noise_filtered": claims.noise_filtered,
        },
        "diagrams": {
            "specs": diagram_specs,
            "assets": diagram_assets,
        },
    }))
}

fn count_files(path: &Path, extension: &str) -> usize {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .filter_map(std::result::Result::ok)
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                count_files(&path, extension)
            } else if path.extension().and_then(|value| value.to_str()) == Some(extension) {
                1
            } else {
                0
            }
        })
        .sum()
}

/// Resolve the audit margins/typography options for a guide style.
pub fn apply_audit_policy(options: &mut AuditOptions, guide: &Guide) {
    if let Some(policy) = &guide.config.audit {
        options
            .intentional_pages
            .extend(policy.intentional_pages.iter().copied());
        options.intentional_pages.sort_unstable();
        options.intentional_pages.dedup();
    }
}

pub fn audit_options_for(workspace: &Workspace, style: &StyleProfile) -> Result<AuditOptions> {
    Ok(audit_config_for(workspace, style)?.options)
}

/// Resolve the full audit config, including style artifact bands.
pub fn audit_config_for(workspace: &Workspace, style: &StyleProfile) -> Result<AuditConfig> {
    let loaded = styles::load_with(
        workspace.root(),
        &style.aesthetic,
        Some(style.palette.as_str()),
        Some(style.fonts.as_str()),
    )?;
    Ok(AuditConfig::from_tokens(&loaded.tokens))
}

fn directive_title(line: &str, key: &str) -> Option<String> {
    let value = format!("{key}=\"");
    let start = line.find(&value)? + value.len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    let title = rest[..end].trim();
    (!title.is_empty()).then(|| title.to_string())
}

pub fn expected_h1_titles(markdown: &str) -> Vec<String> {
    let mut titles = Vec::new();
    let mut in_fence = false;
    let mut first_chapter_seen = false;
    for line in markdown.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if line.trim_start().starts_with("::: chapter") {
            first_chapter_seen = true;
            if let Some(title) = directive_title(line, "title") {
                titles.push(title);
            }
            continue;
        }
        if first_chapter_seen {
            continue;
        }
        for prefix in ["# ", "## ", "### "] {
            if let Some(title) = line.strip_prefix(prefix) {
                let title = title.trim();
                if !title.is_empty() {
                    titles.push(title.to_string());
                }
                break;
            }
        }
    }
    titles.sort();
    titles.dedup();
    titles
}

/// Eligible TOC entries are chapter `toc` labels from the render plan.
pub fn expected_toc_titles(markdown: &str) -> Vec<String> {
    markdown
        .lines()
        .filter(|line| line.trim_start().starts_with("::: chapter"))
        .filter_map(|line| directive_title(line, "toc").or_else(|| directive_title(line, "title")))
        .collect()
}

#[derive(Debug, Clone)]
pub struct SelectedCoverageManifest {
    pub manifest: Option<CoverageManifest>,
    pub path: PathBuf,
    pub source: String,
    pub warning: Option<String>,
}

/// One manifest selector for CLI and MCP.
///
/// Precedence: explicit selector, adopted combined, eligible review,
/// generated (only when opted in), legacy. Generated manifests are advisory by
/// default; a guide opts in with `audit.manifest_gate="generated"`.
pub fn select_coverage_manifest(
    guide: &Guide,
    selector: Option<&str>,
    allow_generated: bool,
) -> Result<SelectedCoverageManifest> {
    let review = guide.dir.join("data/coverage-manifest.review.json");
    let generated = guide.dir.join("data/coverage-manifest.generated.json");
    let combined = guide.dir.join("data/coverage-manifest.json");
    if let Some(selector) = selector {
        let (path, source) = match selector {
            "review" => (review.clone(), "review"),
            "generated" => (generated.clone(), "generated"),
            "combined" => (combined.clone(), "combined"),
            other => (guide.dir.join(other), "path"),
        };
        let manifest = CoverageManifest::read_json(&path)?;
        return Ok(SelectedCoverageManifest {
            manifest: Some(manifest),
            path,
            source: source.to_string(),
            warning: (source == "generated").then(|| {
                "generated manifest is a machine skeleton; review it before adopting".to_string()
            }),
        });
    }
    if combined.is_file() {
        let manifest = CoverageManifest::read_json(&combined)?;
        let warning = review_warning(&review);
        return Ok(SelectedCoverageManifest {
            manifest: Some(manifest),
            path: combined,
            source: "combined".to_string(),
            warning,
        });
    }
    if review.is_file() {
        let manifest = CoverageManifest::read_json(&review)?;
        if manifest.review_eligible() {
            return Ok(SelectedCoverageManifest {
                manifest: Some(manifest),
                path: review,
                source: "review".to_string(),
                warning: None,
            });
        }
        let missing = manifest
            .rows
            .iter()
            .filter(|row| matches!(row.status, folisift_parse::CoverageStatus::Missing))
            .count();
        let warning = format!(
            "review manifest ignored: {missing} row(s) still marked missing; using generated/legacy"
        );
        if generated.is_file() && allow_generated {
            return Ok(SelectedCoverageManifest {
                manifest: Some(CoverageManifest::read_json(&generated)?),
                path: generated,
                source: "generated".to_string(),
                warning: Some(format!("{warning}; generated gate is explicitly enabled")),
            });
        }
        return Ok(SelectedCoverageManifest {
            manifest: None,
            path: review,
            source: "legacy".to_string(),
            warning: Some(warning),
        });
    }
    if generated.is_file() {
        if allow_generated {
            return Ok(SelectedCoverageManifest {
                manifest: Some(CoverageManifest::read_json(&generated)?),
                path: generated,
                source: "generated".to_string(),
                warning: Some(
                    "generated manifest is a machine skeleton; generated gate is explicitly enabled"
                        .to_string(),
                ),
            });
        }
        return Ok(SelectedCoverageManifest {
            manifest: None,
            path: generated,
            source: "legacy".to_string(),
            warning: Some(
                "generated manifest exists but is advisory; pass manifest=generated or set audit.manifest_gate=generated"
                    .to_string(),
            ),
        });
    }
    Ok(SelectedCoverageManifest {
        manifest: None,
        path: combined,
        source: "legacy".to_string(),
        warning: None,
    })
}

fn review_warning(path: &Path) -> Option<String> {
    let review = CoverageManifest::read_json(path).ok()?;
    let missing = review
        .rows
        .iter()
        .filter(|row| matches!(row.status, folisift_parse::CoverageStatus::Missing))
        .count();
    (missing > 0).then(|| {
        format!(
            "review manifest has {missing} unresolved row(s); combined manifest is authoritative"
        )
    })
}

async fn load_inventory(guide: &Guide) -> Result<(Inventory, bool)> {
    if let Some(path) = &guide.inventory
        && path.exists()
    {
        let bytes = std::fs::read(path)?;
        let inventory = serde_json::from_slice::<Inventory>(&bytes)
            .map_err(|error| Error::Message(format!("inventory JSON: {error}")))?;
        if inventory.matches_sources(&guide.sources) {
            return Ok((inventory, true));
        }
    }
    let inventory = analyze_sources(&guide.sources, folisift_parse::LOW_TEXT_THRESHOLD)
        .await
        .map_err(Error::from)?;
    Ok((inventory, false))
}

fn write_pdf(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("output.pdf");
    let temporary = parent.join(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, path)
}

struct StagedPdf {
    path: PathBuf,
    output: PathBuf,
    committed: bool,
}

impl StagedPdf {
    fn create(output: &Path, bytes: &[u8]) -> std::io::Result<Self> {
        let parent = output.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent)?;
        let name = output
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("output.pdf");
        let path = parent.join(format!(".{name}.{}.staging.pdf", std::process::id()));
        std::fs::write(&path, bytes)?;
        Ok(Self {
            path,
            output: output.to_path_buf(),
            committed: false,
        })
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn commit(mut self) -> std::io::Result<()> {
        std::fs::rename(&self.path, &self.output)?;
        self.committed = true;
        Ok(())
    }

    /// Keep the staged PDF as `<name>_draft.pdf` when a check fails.
    fn persist_draft(mut self) -> std::io::Result<PathBuf> {
        let parent = self.output.parent().unwrap_or_else(|| Path::new("."));
        let stem = self
            .output
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("output");
        let draft = parent.join(format!("{stem}_draft.pdf"));
        std::fs::rename(&self.path, &draft)?;
        self.committed = true;
        Ok(draft)
    }
}

impl Drop for StagedPdf {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{attribute_sections, count_files, fail_with_draft, plan_expectations, plan_state};
    use crate::gates::{GateReport, GateResult, GateStatus};

    fn fixture_guide(
        root: &std::path::Path,
        markdown: &str,
        structure: &str,
    ) -> folisift_core::Guide {
        let workspace = folisift_core::Workspace::open(root).expect("workspace");
        let dir = root.join("guides/demo");
        std::fs::create_dir_all(dir.join("data")).expect("guide dir");
        std::fs::create_dir_all(root.join("sources")).expect("sources dir");
        std::fs::write(root.join("sources/PD0.pdf"), b"%PDF fixture").expect("source");
        let config = serde_json::json!({
            "schema_version": 3,
            "slug": "demo",
            "title": "Demo",
            "language": "tr",
            "content": "guide.md",
            "output": "../../output/demo.pdf",
            "sources": ["../../sources/PD0.pdf"],
            "inventory": "data/inventory.json",
            "theme": "paper",
            "style": { "structure": structure, "language": "tr" },
            "style_rationale": "fixture",
        });
        std::fs::write(
            dir.join("config.json"),
            serde_json::to_string_pretty(&config).expect("config"),
        )
        .expect("write config");
        std::fs::write(dir.join("guide.md"), markdown).expect("write guide");
        folisift_core::Guide::load(&workspace, "demo").expect("load guide")
    }

    fn empty_inventory() -> folisift_parse::Inventory {
        folisift_parse::Inventory {
            generated_at: "now".to_string(),
            low_text_threshold: 120,
            sources: Vec::new(),
            totals: folisift_parse::Totals {
                pages: 0,
                words: 0,
                low_text_pages: 0,
            },
        }
    }

    #[test]
    fn chapter_directives_define_expected_bookmarks_and_toc() {
        let markdown = "::: chapter title=\"Hazırlık\" toc=\"Bölüm 0 — Hazırlık\"\nbody\n::: chapter title=\"Giriş\"\n";
        assert_eq!(
            crate::expected_h1_titles(markdown),
            vec!["Giriş".to_string(), "Hazırlık".to_string()]
        );
        assert_eq!(
            crate::expected_toc_titles(markdown),
            vec!["Bölüm 0 — Hazırlık".to_string(), "Giriş".to_string()]
        );
    }

    #[test]
    fn failed_check_keeps_official_pdf_and_emits_draft() {
        let root = tempfile::tempdir().expect("tempdir");
        let output = root.path().join("guide.pdf");
        std::fs::write(&output, b"official").expect("official");
        let mut staged = Some(crate::StagedPdf::create(&output, b"draft").expect("stage"));
        let mut report = GateReport::new();
        report.push(GateResult::fail(
            "grammar",
            vec![crate::gates::GateIssue::new("GRAMMAR", "invalid")],
        ));
        let error = fail_with_draft("invalid".to_string(), &mut staged, report);
        assert_eq!(std::fs::read(&output).expect("official"), b"official");
        let report = error.gate_report().expect("typed report");
        assert!(!report.passed);
        assert!(
            report
                .draft_path
                .as_deref()
                .is_some_and(|path| path.ends_with("guide_draft.pdf"))
        );
        assert_eq!(report.gates[0].status, GateStatus::Fail);
        assert!(
            report
                .gates
                .iter()
                .any(|gate| gate.status == GateStatus::NotRun)
        );
    }

    #[tokio::test]
    async fn all_gates_requires_checked_build() {
        let root = tempfile::tempdir().expect("tempdir");
        let workspace = folisift_core::Workspace::open(root.path()).expect("workspace");
        let error = crate::build(
            &workspace,
            crate::BuildRequest {
                slug: "missing".to_string(),
                content: None,
                output: None,
                check: false,
                all_gates: true,
            },
        )
        .await
        .expect_err("invalid combination");
        assert!(error.to_string().contains("all_gates requires check=true"));
    }

    #[test]
    fn fresh_plan_supplies_expected_h1_toc_todos_and_slots() {
        let root = tempfile::tempdir().expect("tempdir");
        let markdown = "---\ntitle: Demo\n---\n::: chapter title=\"Hazırlık\" toc=\"Bölüm 0 — Hazırlık\"\n:::\n\n<!-- audit -->\n## A\n\n<!-- TODO: source=PD0 section=a page=0 -->\n";
        let guide = fixture_guide(root.path(), markdown, "imrad");
        let inventory = empty_inventory();
        let plan = folisift_parse::guide_plan::build_guide_plan(
            "demo",
            "imrad",
            &inventory,
            markdown,
            &guide.dir.join("config.json"),
        )
        .expect("plan");
        plan.write(&guide.dir.join("data/guide-plan.json"))
            .expect("write plan");

        let state = plan_state(&guide, markdown, Some(&inventory));
        assert!(state.fresh, "{:?}", state.warning);
        let report = plan_expectations(&guide, markdown, &state);
        assert_eq!(report.source, "guide-plan");
        assert_eq!(report.expected_h1, vec!["Bölüm 0 — Hazırlık"]);
        assert_eq!(report.expected_toc, vec!["Bölüm 0 — Hazırlık"]);
        assert_eq!(report.todo_sections, vec!["A"]);
        assert!(report.expected_todos.iter().any(|id| id.contains("a")));
        assert!(!report.required_slots.is_empty());
        assert!(!report.missing_slots.is_empty());

        let changed = format!("{markdown}\nextra host prose\n");
        let stale = plan_state(&guide, &changed, Some(&inventory));
        assert!(!stale.fresh);
        assert!(
            stale
                .warning
                .as_deref()
                .is_some_and(|hint| hint.contains("stale"))
        );
        let legacy = plan_expectations(&guide, &changed, &stale);
        assert_eq!(legacy.source, "legacy");
    }

    #[test]
    fn absent_plan_uses_legacy_expectations() {
        let root = tempfile::tempdir().expect("tempdir");
        let markdown = "::: chapter title=\"Hazırlık\"\n:::\n## 1.1 Giriş\ntext\n";
        let guide = fixture_guide(root.path(), markdown, "a-g");
        let inventory = empty_inventory();
        let state = plan_state(&guide, markdown, Some(&inventory));
        assert!(!state.present);
        assert!(!state.fresh);
        assert_eq!(
            state.warning.as_deref(),
            Some("guide plan is absent or unreadable; using legacy expectations")
        );
        let report = plan_expectations(&guide, markdown, &state);
        assert_eq!(report.source, "legacy");
        assert_eq!(report.expected_h1, vec!["Hazırlık"]);
    }

    #[test]
    fn attributes_sections_to_actual_pdf_pages() {
        let markdown = "## 3.1 Giriş\n\ntext\n\n## 3.2 Sonuç\n";
        let outline = vec![
            folisift_parse::OutlinePage {
                level: 2,
                title: "3.1 Giriş".to_string(),
                page: 4,
            },
            folisift_parse::OutlinePage {
                level: 2,
                title: "3.2 Sonuç".to_string(),
                page: 7,
            },
        ];
        let rows = attribute_sections(markdown, &outline);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].page, 4);
        assert_eq!(rows[1].page, 7);
    }

    #[test]
    fn counts_nested_assets_by_extension() {
        let root = std::env::temp_dir().join(format!("folisift-assets-{}", std::process::id()));
        std::fs::create_dir_all(root.join("nested")).expect("dir");
        std::fs::write(root.join("a.svg"), "x").expect("a");
        std::fs::write(root.join("b.txt"), "x").expect("b");
        std::fs::write(root.join("nested/c.svg"), "x").expect("c");
        assert_eq!(count_files(&root, "svg"), 2);
        let _ = std::fs::remove_dir_all(root);
    }
}
