use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result, io};
use crate::paths::{Workspace, validate_slug};

pub const SUPPORTED_SCHEMA_VERSIONS: [u32; 2] = [2, 3];

pub const AESTHETICS: &[&str] = &[
    "paper",
    "reader",
    "clean",
    "journal",
    "brief",
    "accessible",
    "revision",
    "notes",
    "workbook",
    "reference",
];
pub const STRUCTURES: &[&str] = &[
    "a-g",
    "imrad",
    "irac",
    "soap",
    "formula-sheet",
    "literature-matrix",
    "lecture-notes",
    "executive-brief",
    "revision-sheet",
    "knowledge-organiser",
    "workbook",
    "concept-summary",
    "report",
];
pub const LANGUAGES: &[&str] = &["tr", "en"];
pub const VOICES: &[&str] = &[
    "academic",
    "technical",
    "plain",
    "legal",
    "clinical",
    "business",
];
pub const STUDY_MODES: &[&str] = &["exam", "deep", "reference", "teach"];
pub const DOMAINS: &[&str] = &[
    "general",
    "cs",
    "math",
    "medicine",
    "law",
    "business",
    "humanities",
    "language",
];
pub const CITATIONS: &[&str] = &["page-ref"];

/// The independent style axes for a guide.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StyleProfile {
    #[serde(default = "default_aesthetic")]
    pub aesthetic: String,
    /// Palette library id; empty means the layout/pack default.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub palette: String,
    /// Font pairing library id; empty means the layout/pack default.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fonts: String,
    /// Workspace-relative directories of local OFL font files. Empty keeps the
    /// embedded faces as the only font source.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub font_dirs: Vec<String>,
    #[serde(default = "default_structure")]
    pub structure: String,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_source_language")]
    pub source_language: String,
    #[serde(default = "default_voice")]
    pub voice: String,
    #[serde(default = "default_study_mode")]
    pub study_mode: String,
    #[serde(default = "default_domain")]
    pub domain: String,
    #[serde(default = "default_citation")]
    pub citation: String,
}

impl Default for StyleProfile {
    fn default() -> Self {
        Self {
            aesthetic: default_aesthetic(),
            palette: String::new(),
            fonts: String::new(),
            font_dirs: Vec::new(),
            structure: default_structure(),
            language: default_language(),
            source_language: default_source_language(),
            voice: default_voice(),
            study_mode: default_study_mode(),
            domain: default_domain(),
            citation: default_citation(),
        }
    }
}

impl StyleProfile {
    pub fn validate(&self) -> std::result::Result<(), String> {
        for (name, value, allowed) in [
            ("aesthetic", self.aesthetic.as_str(), AESTHETICS),
            ("structure", self.structure.as_str(), STRUCTURES),
            ("language", self.language.as_str(), LANGUAGES),
            ("source_language", self.source_language.as_str(), LANGUAGES),
            ("voice", self.voice.as_str(), VOICES),
            ("study_mode", self.study_mode.as_str(), STUDY_MODES),
            ("domain", self.domain.as_str(), DOMAINS),
            ("citation", self.citation.as_str(), CITATIONS),
        ] {
            if !allowed.contains(&value) {
                return Err(format!(
                    "style.{name} = {value:?} is not supported; expected one of {allowed:?}"
                ));
            }
        }
        for (name, value) in [("palette", &self.palette), ("fonts", &self.fonts)] {
            if !value.is_empty() && !is_design_id(value) {
                return Err(format!(
                    "style.{name} = {value:?} must be a lowercase palette/font id or empty"
                ));
            }
        }
        if self.font_dirs.len() > 8 {
            return Err("style.font_dirs accepts at most 8 directories".to_string());
        }
        for dir in &self.font_dirs {
            let path = Path::new(dir);
            if dir.trim().is_empty()
                || dir.len() > 256
                || dir.contains("://")
                || path.is_absolute()
                || path
                    .components()
                    .any(|component| !matches!(component, std::path::Component::Normal(_)))
            {
                return Err(format!(
                    "style.font_dirs entry {dir:?} must be a relative directory inside the workspace"
                ));
            }
        }
        let structure = self.structure.as_str();
        let domain = self.domain.as_str();
        if structure == "soap" && !matches!(domain, "medicine" | "general") {
            return Err(format!("soap is not compatible with domain {domain:?}"));
        }
        if structure == "irac" && !matches!(domain, "law" | "business" | "general") {
            return Err(format!("irac is not compatible with domain {domain:?}"));
        }
        if structure == "executive-brief" && !matches!(domain, "business" | "general") {
            return Err(format!(
                "executive-brief is not compatible with domain {domain:?}"
            ));
        }
        Ok(())
    }
}

/// One guide's `config.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuideConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub slug: String,
    pub title: String,
    #[serde(default = "default_language")]
    pub language: String,
    /// Explicit document date (`YYYY-MM-DD`). Omitted uses a fixed fallback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// PDF metadata author. Omitted uses the engine default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// PDF metadata keywords.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    /// Enforce PDF/UA-1 conformance when exporting the PDF.
    #[serde(default)]
    pub pdf_ua: bool,
    pub content: String,
    #[serde(default)]
    pub stylesheet: Option<String>,
    pub output: String,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default)]
    pub inventory: Option<String>,
    #[serde(default)]
    pub coverage: Option<String>,
    #[serde(default)]
    pub target_pages: Option<String>,
    /// Reader task that determined structure and length.
    #[serde(default)]
    pub output_intent: Option<String>,
    /// Optional spaced-review intervals in days for recall cards.
    #[serde(default)]
    pub review_intervals: Option<Vec<u32>>,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub style: Option<StyleProfile>,
    /// Why the host chose this style; required by the v0.9 quality contract.
    #[serde(default)]
    pub style_rationale: Option<String>,
    /// `explicit`, `default-reader` or another host-provided provenance.
    #[serde(default)]
    pub style_source: Option<String>,
    /// Deliberate layout exceptions for the strict audit.
    #[serde(default)]
    pub audit: Option<AuditPolicy>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct IntentionalPageKey {
    /// Portable source id, never an absolute path.
    pub source: String,
    pub page: usize,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_digest: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuditPolicy {
    /// Legacy page-number exemptions; applied to every source.
    #[serde(default)]
    pub intentional_pages: Vec<usize>,
    /// Source-qualified exemptions with reason and review provenance.
    #[serde(default)]
    pub intentional_page_keys: Vec<IntentionalPageKey>,
    /// off, warn or required for pages with figure/table evidence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual_gate: Option<String>,
    /// Minimum candidate score that enters the required visual gate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual_min_score: Option<u8>,
    /// combined, review, generated or legacy; generated is advisory by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_gate: Option<String>,
    /// Optional human-readable reasons, keyed by 1-based page number.
    #[serde(default)]
    pub layout_exceptions: BTreeMap<usize, String>,
    /// Optional soft visual budget. Default absent: no cap, counts only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual_budget: Option<VisualBudget>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VisualBudget {
    /// warn or required; warn is the recommended default.
    #[serde(default = "default_budget_mode")]
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_per_source: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_per_guide: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_visual_page_share_percent: Option<u8>,
}

fn default_budget_mode() -> String {
    "warn".to_string()
}

/// A validated guide bundle.
#[derive(Debug, Clone)]
pub struct Guide {
    pub slug: String,
    pub dir: PathBuf,
    pub config: GuideConfig,
    pub content: PathBuf,
    pub output: PathBuf,
    pub sources: Vec<PathBuf>,
    /// Allow-listed local font directories resolved inside the workspace.
    pub font_dirs: Vec<PathBuf>,
    pub inventory: Option<PathBuf>,
    pub coverage: Option<PathBuf>,
}

/// A lightweight guide row for listings and status output.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GuideMetrics {
    pub guide_kind: String,
    pub case_count: usize,
    pub section_count: usize,
    pub content_words: usize,
    pub source_count: usize,
}

pub fn guide_metrics(markdown: &str, structure: &str, source_count: usize) -> GuideMetrics {
    let case_prefixes = ["dava", "case", "olay", "event", "vaka"];
    let mut case_count = 0;
    let mut section_count = 0;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if let Some(heading) = trimmed.strip_prefix("## ") {
            section_count += 1;
            let mut words = heading.split_whitespace();
            let prefix = words.next().unwrap_or_default().to_lowercase();
            let number = words.next().unwrap_or_default();
            if case_prefixes.contains(&prefix.as_str())
                && number.chars().any(|character| character.is_ascii_digit())
            {
                case_count += 1;
            }
        }
    }
    GuideMetrics {
        guide_kind: structure.to_string(),
        case_count,
        section_count,
        content_words: prose_words(markdown),
        source_count,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct GuideSummary {
    pub slug: String,
    pub title: String,
    pub schema_version: u32,
    pub style: String,
    pub language: String,
    pub output: String,
    pub sources: usize,
    pub source_count: usize,
    pub guide_kind: String,
    pub case_count: usize,
    pub content_words: usize,
    pub section_count: usize,
    pub valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Guide {
    /// Host-authored visual disposition manifest for low-text source pages.
    pub fn visual_audit(&self) -> PathBuf {
        self.dir.join("visual-audit.json")
    }

    /// Effective style: schema-3 `style`, or the legacy language/theme fields.
    pub fn style(&self) -> StyleProfile {
        self.config.style.clone().unwrap_or_else(|| StyleProfile {
            aesthetic: self.config.theme.clone(),
            language: self.config.language.clone(),
            ..StyleProfile::default()
        })
    }

    /// Load and validate `guides/<slug>/config.json`.
    pub fn load(workspace: &Workspace, slug: &str) -> Result<Self> {
        validate_slug(slug)?;
        let dir = workspace.guide_dir(slug)?;
        let config_path = dir.join("config.json");
        let bytes = fs::read(&config_path).map_err(|error| io(&config_path, error))?;
        let config: GuideConfig = serde_json::from_slice(&bytes).map_err(|source| Error::Json {
            path: config_path.clone(),
            source,
        })?;

        let guide = Self::validate(workspace, dir, config)?;
        if guide.slug != slug {
            return Err(Error::Config {
                path: config_path,
                message: format!(
                    "config slug {:?} does not match directory {:?}",
                    guide.slug, slug
                ),
            });
        }
        Ok(guide)
    }

    fn validate(workspace: &Workspace, dir: PathBuf, config: GuideConfig) -> Result<Self> {
        let config_path = dir.join("config.json");

        if config.schema_version >= 3
            && let Some(style) = &config.style
            && style.aesthetic != config.theme
        {
            return Err(Error::Config {
                path: config_path.clone(),
                message: format!(
                    "style.aesthetic {:?} is authoritative but legacy theme is {:?}; make them equal",
                    style.aesthetic, config.theme
                ),
            });
        }
        if !SUPPORTED_SCHEMA_VERSIONS.contains(&config.schema_version) {
            return Err(Error::UnsupportedSchema {
                version: config.schema_version,
            });
        }
        validate_slug(&config.slug)?;
        if config.title.trim().is_empty() {
            return Err(config_error(&config_path, "title must not be empty"));
        }
        if config.language.trim().is_empty() {
            return Err(config_error(&config_path, "language must not be empty"));
        }
        let style = config.style.clone().unwrap_or_else(|| StyleProfile {
            aesthetic: config.theme.clone(),
            language: config.language.clone(),
            ..StyleProfile::default()
        });
        style
            .validate()
            .map_err(|message| config_error(&config_path, message))?;
        if let Some(date) = &config.date {
            crate::date::parse(date).map_err(|message| config_error(&config_path, message))?;
        }
        if config.schema_version >= 3 && config.style.is_some() && config.theme != style.aesthetic {
            return Err(config_error(
                &config_path,
                "theme must match style.aesthetic",
            ));
        }
        if config.schema_version >= 3 && config.style.is_some() && style.language != config.language
        {
            return Err(config_error(
                &config_path,
                "style.language must match the flat language field",
            ));
        }
        if config.schema_version >= 3
            && config.style.is_some()
            && config
                .style_rationale
                .as_deref()
                .map(str::trim)
                .is_none_or(str::is_empty)
        {
            return Err(config_error(
                &config_path,
                "style_rationale is required for schema 3 guides with an explicit style",
            ));
        }
        if config.sources.is_empty() {
            return Err(config_error(
                &config_path,
                "at least one source is required",
            ));
        }
        if let Some(range) = &config.target_pages {
            validate_target_pages(range)?;
        }
        if let Some(intervals) = &config.review_intervals {
            if intervals.is_empty() || intervals.len() > 10 {
                return Err(config_error(
                    &config_path,
                    "review_intervals must contain 1-10 entries",
                ));
            }
            if intervals.iter().any(|days| *days == 0 || *days > 365) {
                return Err(config_error(
                    &config_path,
                    "review_intervals must be between 1 and 365 days",
                ));
            }
        }
        if let Some(policy) = &config.audit {
            if let Some(gate) = policy.visual_gate.as_deref()
                && !matches!(gate, "off" | "warn" | "required")
            {
                return Err(config_error(
                    &config_path,
                    format!("audit.visual_gate {gate:?} must be off, warn or required"),
                ));
            }
            if let Some(score) = policy.visual_min_score
                && score > 100
            {
                return Err(config_error(
                    &config_path,
                    "audit.visual_min_score must be between 0 and 100",
                ));
            }
        }
        if let Some(intent) = &config.output_intent
            && !crate::intent::OUTPUT_INTENTS.contains(&intent.as_str())
        {
            return Err(config_error(
                &config_path,
                format!(
                    "output_intent {intent:?} is not supported; expected one of {:?}",
                    crate::intent::OUTPUT_INTENTS
                ),
            ));
        }

        let content = resolve_guide_path(workspace, &dir, &config.content, PathKind::Read)?;
        if !content.starts_with(&dir) {
            return Err(config_error(
                &config_path,
                "content must stay inside the guide bundle",
            ));
        }
        require_extension(
            &config_path,
            &content,
            expected_content_extension(config.schema_version),
        )?;

        let output = resolve_guide_path(workspace, &dir, &config.output, PathKind::Write)?;
        require_extension(&config_path, &output, "pdf")?;

        let mut sources = Vec::with_capacity(config.sources.len());
        for source in &config.sources {
            let path = resolve_guide_path(workspace, &dir, source, PathKind::Read)?;
            if !path.starts_with(workspace.root().join("sources")) {
                return Err(config_error(
                    &config_path,
                    format!("source {source:?} must live under sources/"),
                ));
            }
            sources.push(path);
        }

        let mut font_dirs = Vec::with_capacity(style.font_dirs.len());
        for raw in &style.font_dirs {
            let path = workspace.resolve_read(raw).map_err(|error| {
                config_error(
                    &config_path,
                    format!("style.font_dirs entry {raw:?} is not readable: {error}"),
                )
            })?;
            if !path.is_dir() {
                return Err(config_error(
                    &config_path,
                    format!("style.font_dirs entry {raw:?} is not a directory"),
                ));
            }
            if path.starts_with(workspace.root().join("sources")) {
                return Err(config_error(
                    &config_path,
                    format!("style.font_dirs entry {raw:?} must not point into read-only sources/"),
                ));
            }
            if !font_dirs.contains(&path) {
                font_dirs.push(path);
            }
        }

        let inventory = resolve_optional(
            workspace,
            &dir,
            config.inventory.as_deref(),
            PathKind::Write,
        )?;
        if let Some(path) = &inventory {
            if !path.starts_with(&dir) {
                return Err(config_error(
                    &config_path,
                    "inventory must stay inside the guide bundle",
                ));
            }
            require_extension(&config_path, path, "json")?;
        }
        let coverage =
            resolve_optional(workspace, &dir, config.coverage.as_deref(), PathKind::Write)?;
        if let Some(path) = &coverage {
            if !path.starts_with(&dir) {
                return Err(config_error(
                    &config_path,
                    "coverage must stay inside the guide bundle",
                ));
            }
            require_extension(&config_path, path, "md")?;
        }

        if let Some(stylesheet) = &config.stylesheet {
            // Legacy schema-1 compatibility: a stylesheet may live outside the bundle.
            let _ = resolve_guide_path(workspace, &dir, stylesheet, PathKind::Read)?;
        }

        Ok(Self {
            slug: config.slug.clone(),
            dir,
            config,
            content,
            output,
            sources,
            font_dirs,
            inventory,
            coverage,
        })
    }
}

/// List every directory under `guides/` that has a config, including invalid ones.
pub fn list_guides(workspace: &Workspace) -> Result<Vec<GuideSummary>> {
    let guides_dir = workspace.root().join("guides");
    if !guides_dir.exists() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(&guides_dir).map_err(|error| io(&guides_dir, error))?;
    let mut summaries = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| io(&guides_dir, error))?;
        let path = entry.path();
        if !path.is_dir() || !path.join("config.json").is_file() {
            continue;
        }
        let Some(slug) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        match Guide::load(workspace, slug) {
            Ok(guide) => {
                let content = fs::read_to_string(&guide.content).unwrap_or_default();
                let style = guide.style();
                let metrics = guide_metrics(&content, &style.structure, guide.sources.len());
                summaries.push(GuideSummary {
                    slug: guide.slug,
                    title: guide.config.title,
                    schema_version: guide.config.schema_version,
                    style: style.aesthetic,
                    language: style.language,
                    output: guide.config.output,
                    sources: guide.sources.len(),
                    source_count: metrics.source_count,
                    guide_kind: metrics.guide_kind,
                    case_count: metrics.case_count,
                    content_words: metrics.content_words,
                    section_count: metrics.section_count,
                    valid: true,
                    error: None,
                });
            }
            Err(error) => {
                let title = read_title(&path.join("config.json")).unwrap_or_default();
                summaries.push(GuideSummary {
                    slug: slug.to_string(),
                    title,
                    schema_version: 0,
                    style: "unknown".to_string(),
                    language: String::new(),
                    output: String::new(),
                    sources: 0,
                    source_count: 0,
                    guide_kind: "unknown".to_string(),
                    case_count: 0,
                    content_words: 0,
                    section_count: 0,
                    valid: false,
                    error: Some(error.to_string()),
                });
            }
        }
    }
    summaries.sort_by(|left, right| left.slug.cmp(&right.slug));
    Ok(summaries)
}

#[derive(Debug, Clone, Copy)]
enum PathKind {
    Read,
    Write,
}

fn resolve_guide_path(
    workspace: &Workspace,
    dir: &Path,
    raw: &str,
    kind: PathKind,
) -> Result<PathBuf> {
    let path = Path::new(raw);
    if path.is_absolute() {
        return Err(Error::Config {
            path: dir.join("config.json"),
            message: format!("path must be relative to the guide: {raw:?}"),
        });
    }
    let joined = dir.join(path);
    match kind {
        PathKind::Read => workspace.resolve_read(joined),
        PathKind::Write => workspace.resolve_write(joined),
    }
}

fn resolve_optional(
    workspace: &Workspace,
    dir: &Path,
    raw: Option<&str>,
    kind: PathKind,
) -> Result<Option<PathBuf>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    resolve_guide_path(workspace, dir, raw, kind).map(Some)
}

fn require_extension(config: &Path, path: &Path, expected: &str) -> Result<()> {
    let actual = path.extension().and_then(|value| value.to_str());
    if actual.is_some_and(|value| value.eq_ignore_ascii_case(expected)) {
        Ok(())
    } else {
        Err(config_error(
            config,
            format!("expected a .{expected} file, got {}", path.display()),
        ))
    }
}

fn expected_content_extension(_schema_version: u32) -> &'static str {
    "md"
}

pub fn validate_target_pages(range: &str) -> Result<()> {
    let invalid = || Error::InvalidTargetPages {
        range: range.to_string(),
    };
    let range = range.trim();
    if range.is_empty() {
        return Err(invalid());
    }
    if let Some((start, end)) = range.split_once('-') {
        let start: u32 = start.trim().parse().map_err(|_| invalid())?;
        let end: u32 = end.trim().parse().map_err(|_| invalid())?;
        if start == 0 || end < start {
            return Err(invalid());
        }
    } else {
        let page: u32 = range.parse().map_err(|_| invalid())?;
        if page == 0 {
            return Err(invalid());
        }
    }
    Ok(())
}

/// Atomically replace a JSON config file with a unique temp file and fsync.
pub fn write_config_atomic(path: &Path, value: &serde_json::Value) -> Result<()> {
    use std::io::Write;
    let io = |source| Error::Io {
        path: path.to_path_buf(),
        source,
    };
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(io)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|source| Error::Config {
            path: path.to_path_buf(),
            message: format!("system clock before Unix epoch: {source}"),
        })?
        .as_nanos();
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("config.json");
    let temporary = parent.join(format!(".{name}.{}.{stamp}.tmp", std::process::id()));
    let text = serde_json::to_string_pretty(value).map_err(|source| Error::Json {
        path: path.to_path_buf(),
        source,
    })?;
    {
        let mut file = std::fs::File::create(&temporary).map_err(io)?;
        file.write_all(text.as_bytes()).map_err(io)?;
        file.write_all(b"\n").map_err(io)?;
        file.sync_all().map_err(io)?;
    }
    std::fs::rename(&temporary, path).map_err(io)?;
    std::fs::File::open(parent)
        .map_err(io)?
        .sync_all()
        .map_err(io)?;
    Ok(())
}

fn prose_words(markdown: &str) -> usize {
    markdown
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with('#')
                && !line.starts_with('|')
                && !line.starts_with(":::")
                && !line.starts_with("```")
                && !line.starts_with("---")
        })
        .map(|line| line.split_whitespace().count())
        .sum()
}

fn read_title(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    value.get("title")?.as_str().map(ToString::to_string)
}

fn config_error(path: &Path, message: impl Into<String>) -> Error {
    Error::Config {
        path: path.to_path_buf(),
        message: message.into(),
    }
}

fn default_schema_version() -> u32 {
    1
}

fn default_language() -> String {
    "tr".to_string()
}

fn is_design_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

fn default_aesthetic() -> String {
    "paper".to_string()
}

fn default_structure() -> String {
    "a-g".to_string()
}

fn default_source_language() -> String {
    "tr".to_string()
}

fn default_voice() -> String {
    "academic".to_string()
}

fn default_study_mode() -> String {
    "exam".to_string()
}

fn default_domain() -> String {
    "general".to_string()
}

fn default_citation() -> String {
    "page-ref".to_string()
}

fn default_theme() -> String {
    "paper".to_string()
}

#[cfg(test)]
mod metrics_tests {
    use super::guide_metrics;

    #[test]
    fn irac_cases_and_h3_sections_are_counted() {
        let markdown = "## Olay haritası\n\n## Olay 1 — Stajyer\n\n### Sorun\n\n### Kural\n\n## Olay 2 — Zincir\n\n### Sorun\n";
        let metrics = guide_metrics(markdown, "irac", 1);
        assert_eq!(metrics.case_count, 2);
        assert_eq!(metrics.section_count, 3);
        assert_eq!(metrics.source_count, 1);
    }
}
