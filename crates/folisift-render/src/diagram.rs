//! D2 diagram contract, source generation, manifest and SVG post-processing.
//!
//! The renderer never runs D2. The CLI owns the external render step; the
//! build path only reads validated manifests and SVG assets.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::assets::sanitize_svg;
use crate::error::{Error, Result};

pub const D2_VERSION: &str = "v0.12.0";
pub const SPEC_SCHEMA_VERSION: u32 = 3;
pub const SUPPORTED_SPEC_SCHEMA_VERSIONS: &[u32] = &[2, 3];
pub const POSTPROCESS_VERSION: u32 = 1;
pub const TALA_SEEDS: &str = "1,2,3";
pub const MAX_NODES: usize = 24;
pub const MAX_EDGES: usize = 40;
pub const MAX_DEPTH: usize = 8;
pub const MAX_SEQUENCE_ACTORS: usize = 6;
pub const MAX_SEQUENCE_MESSAGES: usize = 10;
pub const MAX_CLASSES: usize = 6;
pub const MAX_CLASS_MEMBERS: usize = 12;
pub const MAX_TABLES: usize = 6;
pub const MAX_COLUMNS: usize = 12;
pub const DEFAULT_LAYOUT: &str = "tala";
/// Default D2 `--pad` in pixels.
pub const DEFAULT_PAD: u32 = 20;
/// Maximum container nesting depth (root container = 1).
pub const MAX_GROUP_DEPTH: usize = 3;

/// Node shapes exposed by the spec contract.
///
/// `stored_data` is the documented spec spelling; the generator emits D2's
/// canonical `stored-data`.
pub const SHAPES: &[&str] = &[
    "rectangle",
    "square",
    "page",
    "parallelogram",
    "document",
    "cylinder",
    "queue",
    "package",
    "step",
    "callout",
    "stored_data",
    "person",
    "c4-person",
    "diamond",
    "oval",
    "circle",
    "hexagon",
    "cloud",
];

const DEFAULT_DIRECTION: &str = "right";

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DiagramSpec {
    #[serde(default = "default_schema")]
    pub schema_version: u32,
    pub id: String,
    pub kind: String,
    pub title: String,
    pub caption: String,
    pub alt: String,
    pub source: String,
    #[serde(default)]
    pub direction: Option<String>,
    #[serde(default = "default_layout")]
    pub layout: String,
    /// Layout hint. When `direction` is absent, a portrait ratio selects
    /// `down` and a landscape ratio selects `right`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f32>,
    /// Permit a diagram that is estimated to take more than one page.
    #[serde(default, skip_serializing_if = "is_false")]
    pub allow_page_span: bool,
    /// Optional size contract consumed by diagram fit/preview reporting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_height: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<String>,
    /// Root grid container dimensions; both are optional, at least one is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<GridSpec>,
    /// D2 `vars` map for repeated palette values.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub vars: BTreeMap<String, String>,
    /// Local D2 import paths, relative to `data/d2`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub imports: Vec<String>,
    /// D2 class styles used by `node_meta.<id>.class`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub class_styles: BTreeMap<String, ClassStyle>,
    /// Opt-in D2 hand-drawn rendering. Off by default.
    #[serde(default, skip_serializing_if = "is_false")]
    pub sketch: bool,
    /// Opt-in label syntax: `plain` (default), `markdown` or `math`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_format: Option<String>,
    /// Spacing knobs forwarded to the D2 invocation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<Spacing>,
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub actors: Vec<Actor>,
    #[serde(default)]
    pub messages: Vec<Message>,
    #[serde(default)]
    pub notes: Vec<SequenceNote>,
    #[serde(default)]
    pub classes: Vec<ClassSpec>,
    #[serde(default)]
    pub tables: Vec<TableSpec>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub node_meta: BTreeMap<String, NodeMeta>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct NodeMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Local icon path or data URI; remote URLs are rejected for offline builds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Named D2 class from `class_styles`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GridSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<u8>,
}

/// Spacing knobs for the D2 invocation.
///
/// `pad` applies to every layout; the Dagre and ELK knobs are only accepted
/// when the spec selects that layout.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Spacing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dagre_nodesep: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dagre_edgesep: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elk_node_between_layers: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elk_edge_node_between_layers: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ClassStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_color: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: String,
    #[serde(default)]
    pub label: String,
    /// Explicit line breaks; mutually exclusive with a non-empty `label`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub label_lines: Vec<String>,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub shape: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub arrowhead: Option<String>,
    #[serde(default)]
    pub line: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Actor {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub from: String,
    pub to: String,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SequenceNote {
    pub actor: String,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClassSpec {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub fields: Vec<String>,
    #[serde(default)]
    pub methods: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TableSpec {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub columns: Vec<Column>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub name: String,
    #[serde(rename = "type")]
    pub type_name: String,
    #[serde(default)]
    pub constraint: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub nodes: Vec<String>,
    /// Parent container; groups nest up to [`MAX_GROUP_DEPTH`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Per-container direction; falls back to the diagram direction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DiagramTheme {
    pub ink: String,
    pub muted: String,
    pub accent: String,
    pub paper: String,
    pub rule: String,
    pub font: String,
    pub label_size: f64,
    pub edge_size: f64,
}

impl Default for DiagramTheme {
    fn default() -> Self {
        Self {
            ink: "#211E19".to_string(),
            muted: "#5E574B".to_string(),
            accent: "#8A3E2F".to_string(),
            paper: "#FAF6EC".to_string(),
            rule: "#D8CEBD".to_string(),
            font: "Inter".to_string(),
            label_size: 28.0,
            edge_size: 22.0,
        }
    }
}

impl DiagramTheme {
    pub fn from_tokens(tokens: &serde_json::Value, font: &str) -> Self {
        let palette = tokens.get("palette");
        let get = |key: &str, fallback: &str| {
            palette
                .and_then(|value| value.get(key))
                .and_then(serde_json::Value::as_str)
                .unwrap_or(fallback)
                .to_string()
        };
        let size = |key: &str, fallback: f64| {
            tokens
                .get("diagram")
                .and_then(|value| value.get(key))
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(fallback)
                .clamp(14.0, 48.0)
        };
        Self {
            ink: get("ink", "#211E19"),
            muted: get("muted", "#5E574B"),
            accent: get("accent", "#8A3E2F"),
            paper: get("paper", "#FAF6EC"),
            rule: get("rule", "#D8CEBD"),
            font: font.to_string(),
            label_size: size("label_size", 28.0),
            edge_size: size("edge_size", 22.0),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DiagramManifest {
    pub schema_version: u32,
    pub id: String,
    pub kind: String,
    pub title: String,
    pub caption: String,
    pub alt: String,
    pub source: String,
    pub spec_sha256: String,
    pub svg_sha256: String,
    pub svg: String,
    pub d2_version: String,
    pub layout: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f32>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub allow_page_span: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub sketch: bool,
    #[serde(default)]
    pub tala_seeds: String,
    pub salt: String,
    pub fonts: Vec<String>,
    #[serde(default)]
    pub font_digest: String,
    #[serde(default)]
    pub theme_digest: String,
    pub postprocess_version: u32,
}

#[derive(Debug, Clone)]
pub struct DiagramAsset {
    pub id: String,
    pub path: String,
    pub caption: String,
    pub alt: String,
    pub source: String,
    /// Spec-level defaults; directive attributes override them.
    pub width: Option<String>,
    pub max_width: Option<String>,
    pub max_height: Option<String>,
    pub fit: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DiagramState {
    Ok,
    Missing,
    Stale,
    Invalid,
    EngineMismatch,
    MissingSpec,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagramStatus {
    pub id: String,
    pub state: DiagramState,
    pub spec: String,
    pub manifest: Option<String>,
    pub svg: Option<String>,
    pub command: String,
    pub message: Option<String>,
}

/// One stable result envelope shared by CLI and MCP diagram actions.
///
/// `state` is the single state field. `cache_hit`/`status` are compatibility
/// aliases for one release; new hosts should read `state`, `ok` and `cached`.
pub const DIAGRAM_RESULT_SCHEMA_VERSION: u32 = 1;

pub fn result_item(
    id: &str,
    state: DiagramState,
    cached: bool,
    svg: Option<String>,
    errors: Vec<String>,
    warnings: Vec<String>,
    extra: serde_json::Value,
) -> serde_json::Value {
    let ok = state == DiagramState::Ok;
    let mut value = serde_json::json!({
        "id": id,
        "ok": ok,
        "state": state,
        "cached": cached,
        "cache_hit": cached,
        "status": state,
        "svg": svg,
        "errors": errors,
        "warnings": warnings,
        "schema_version": DIAGRAM_RESULT_SCHEMA_VERSION,
    });
    if let (Some(target), Some(extra)) = (value.as_object_mut(), extra.as_object()) {
        for (key, item) in extra {
            target.insert(key.clone(), item.clone());
        }
    }
    value
}

pub fn status_value(status: &DiagramStatus) -> serde_json::Value {
    result_item(
        &status.id,
        status.state.clone(),
        status.state == DiagramState::Ok,
        status.svg.clone(),
        status.message.clone().into_iter().collect(),
        Vec::new(),
        serde_json::json!({
            "spec": status.spec,
            "manifest": status.manifest,
            "command": status.command,
        }),
    )
}

/// Estimate whether a rendered diagram fits one content page.
///
/// The estimate is geometric (SVG aspect ratio + requested width) and is
/// deliberately conservative: it reports the page share and never runs D2.
pub fn fit_report(
    id: &str,
    spec: &DiagramSpec,
    svg: &str,
    content_width_mm: f64,
    content_height_mm: f64,
    width_percent: f64,
) -> Result<serde_json::Value> {
    let (source_width, source_height) = svg_size(svg).ok_or_else(|| {
        Error::Diagram(format!("diagram {id:?} SVG has no width/height or viewBox"))
    })?;
    let aspect = source_width / source_height.max(1.0);
    let rendered_width_mm = content_width_mm * (width_percent / 100.0);
    let fit_mode = spec.fit.as_deref().unwrap_or("contain");
    let max_height_mm = spec
        .max_height
        .as_deref()
        .and_then(parse_dimension_mm)
        .unwrap_or(140.0);
    let rendered_height_unbounded = rendered_width_mm / aspect.max(0.01);
    let height_mm = match fit_mode {
        "width" => rendered_height_unbounded,
        "height" => max_height_mm,
        _ => rendered_height_unbounded.min(max_height_mm),
    };
    let page_share = height_mm / content_height_mm.max(1.0);
    let fits_one_page = page_share <= 1.0;
    let scale = rendered_width_mm / (source_width * 25.4 / 96.0).max(1.0);
    let effective_font_pt = 28.0 * scale;
    let fit_width = (max_height_mm * aspect / content_width_mm.max(1.0) * 100.0).clamp(50.0, 100.0);
    let suggested_width_percent = if fits_one_page {
        width_percent.clamp(50.0, 100.0)
    } else {
        fit_width
    };
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    if !fits_one_page {
        warnings.push(format!(
            "estimated height {height_mm:.1} mm exceeds the {content_height_mm:.1} mm content height; reduce width or split the diagram"
        ));
    }
    if effective_font_pt < 6.5 {
        errors.push(format!(
            "effective font size {effective_font_pt:.1} pt is below the 6.5 pt floor; split the diagram"
        ));
    }
    Ok(serde_json::json!({
        "id": id,
        "ok": fits_one_page && errors.is_empty(),
        "state": if fits_one_page && errors.is_empty() { "ok" } else { "invalid" },
        "cached": true,
        "status": if fits_one_page && errors.is_empty() { "ok" } else { "invalid" },
        "schema_version": DIAGRAM_RESULT_SCHEMA_VERSION,
        "width_percent": width_percent,
        "fit": fit_mode,
        "max_height_mm": max_height_mm,
        "suggested_width_percent": suggested_width_percent,
        "effective_font_pt": effective_font_pt,
        "source_width": source_width,
        "source_height": source_height,
        "aspect_ratio": aspect,
        "rendered_width_mm": rendered_width_mm,
        "rendered_height_mm": height_mm,
        "page_share": page_share,
        "fits_one_page": fits_one_page,
        "allow_page_span": false,
        "warnings": warnings,
        "errors": errors,
        "svg": null,
    }))
}

fn parse_dimension_mm(value: &str) -> Option<f64> {
    let value = value.trim();
    let (number, factor) = if let Some(number) = value.strip_suffix("mm") {
        (number, 1.0)
    } else if let Some(number) = value.strip_suffix("cm") {
        (number, 10.0)
    } else if let Some(number) = value.strip_suffix("pt") {
        (number, 25.4 / 72.0)
    } else if let Some(number) = value.strip_suffix("px") {
        (number, 25.4 / 96.0)
    } else {
        (value, 1.0)
    };
    number
        .trim()
        .parse::<f64>()
        .ok()
        .map(|value| value * factor)
}

fn svg_size(svg: &str) -> Option<(f64, f64)> {
    let start = svg.find("<svg")?;
    let end = svg[start..].find('>')? + start;
    let root = &svg[start..end];
    let attribute = |name: &str| -> Option<f64> {
        let needle = format!("{name}=\"");
        let value_start = root.find(&needle)? + needle.len();
        let value = &root[value_start..];
        let value_end = value.find('"')?;
        value[..value_end].trim_end_matches("px").parse().ok()
    };
    if let (Some(width), Some(height)) = (attribute("width"), attribute("height")) {
        return Some((width, height));
    }
    let view_box = root.find("viewBox=\"")? + "viewBox=\"".len();
    let view_box = &root[view_box..];
    let view_box = &view_box[..view_box.find('"')?];
    let values = view_box
        .split_whitespace()
        .filter_map(|value| value.parse::<f64>().ok())
        .collect::<Vec<_>>();
    (values.len() == 4 && values[2] > 0.0 && values[3] > 0.0).then(|| (values[2], values[3]))
}

pub fn default_schema() -> u32 {
    SPEC_SCHEMA_VERSION
}

fn is_false(value: &bool) -> bool {
    !*value
}

pub fn default_layout() -> String {
    DEFAULT_LAYOUT.to_string()
}

pub fn theme_digest(theme: &DiagramTheme) -> Result<String> {
    let bytes = serde_json::to_vec(theme)
        .map_err(|error| Error::Diagram(format!("diagram theme serialise: {error}")))?;
    Ok(blake3::hash(&bytes).to_hex().to_string())
}

pub fn spec_path(guide_root: &Path, id: &str) -> PathBuf {
    guide_root.join("diagrams").join(format!("{id}.json"))
}

pub fn d2_path(guide_root: &Path, id: &str) -> PathBuf {
    guide_root.join("data/d2").join(format!("{id}.d2"))
}

pub fn manifest_path(guide_root: &Path, id: &str) -> PathBuf {
    guide_root.join("data/diagrams").join(format!("{id}.json"))
}

pub fn spec_from_json(text: &str) -> Result<DiagramSpec> {
    let spec: DiagramSpec = serde_json::from_str(text)
        .map_err(|error| Error::Diagram(format!("diagram spec JSON: {error}")))?;
    validate_spec(&spec)?;
    Ok(spec)
}

pub fn spec_to_json(spec: &DiagramSpec) -> Result<String> {
    serde_json::to_string_pretty(spec)
        .map(|text| format!("{text}\n"))
        .map_err(|error| Error::Diagram(format!("diagram spec serialise: {error}")))
}

pub fn spec_hash(spec: &DiagramSpec) -> Result<String> {
    // Hash a canonical value so v2 specs without the new v3 fields keep their
    // old manifest hash. Empty new arrays/null option fields are omitted.
    let mut value = serde_json::to_value(spec)
        .map_err(|error| Error::Diagram(format!("diagram spec hash: {error}")))?;
    if let Some(object) = value.as_object_mut() {
        for key in [
            "actors",
            "messages",
            "notes",
            "classes",
            "tables",
            "imports",
            "class_styles",
            "vars",
        ] {
            let empty = object.get(key).is_some_and(|value| {
                value.as_array().is_some_and(Vec::is_empty)
                    || value.as_object().is_some_and(serde_json::Map::is_empty)
            });
            if empty {
                object.remove(key);
            }
        }
        for key in [
            "aspect_ratio",
            "width",
            "height",
            "max_width",
            "max_height",
            "fit",
            "grid",
            "node_meta",
        ] {
            if object.get(key).is_some_and(serde_json::Value::is_null) {
                object.remove(key);
            }
        }
        if object
            .get("allow_page_span")
            .and_then(serde_json::Value::as_bool)
            == Some(false)
        {
            object.remove("allow_page_span");
        }
        if let Some(nodes) = object
            .get_mut("nodes")
            .and_then(serde_json::Value::as_array_mut)
        {
            for node in nodes {
                if let Some(node) = node.as_object_mut() {
                    if node.get("shape").is_some_and(serde_json::Value::is_null) {
                        node.remove("shape");
                    }
                    if node
                        .get("label_lines")
                        .and_then(serde_json::Value::as_array)
                        .is_some_and(Vec::is_empty)
                    {
                        node.remove("label_lines");
                    }
                }
            }
        }
        if let Some(edges) = object
            .get_mut("edges")
            .and_then(serde_json::Value::as_array_mut)
        {
            for edge in edges {
                if let Some(edge) = edge.as_object_mut() {
                    for key in ["arrowhead", "line"] {
                        if edge.get(key).is_some_and(serde_json::Value::is_null) {
                            edge.remove(key);
                        }
                    }
                }
            }
        }
    }
    let text = serde_json::to_vec(&value)
        .map_err(|error| Error::Diagram(format!("diagram spec hash: {error}")))?;
    Ok(blake3::hash(&text).to_hex().to_string())
}

pub fn salt(spec_hash: &str) -> String {
    format!("fsl-{}", &spec_hash[..12.min(spec_hash.len())])
}

pub fn validate_spec(spec: &DiagramSpec) -> Result<()> {
    if !SUPPORTED_SPEC_SCHEMA_VERSIONS.contains(&spec.schema_version) {
        return Err(Error::Diagram(format!(
            "diagram schema_version is {}, expected one of {SUPPORTED_SPEC_SCHEMA_VERSIONS:?}",
            spec.schema_version
        )));
    }
    validate_id(&spec.id)?;
    if !matches!(
        spec.kind.as_str(),
        "flow" | "concept" | "tree" | "decision" | "sequence" | "class" | "erd"
    ) {
        return Err(Error::Diagram(format!(
            "unsupported diagram kind {:?}; use flow, concept, tree, decision, sequence, class or erd",
            spec.kind
        )));
    }
    for (name, value) in [
        ("title", &spec.title),
        ("caption", &spec.caption),
        ("alt", &spec.alt),
        ("source", &spec.source),
    ] {
        if value.trim().is_empty() {
            return Err(Error::Diagram(format!("{name} must not be empty")));
        }
    }
    if spec.alt.trim().to_lowercase().starts_with("image of")
        || spec.alt.trim().to_lowercase().starts_with("resim")
    {
        return Err(Error::Diagram(
            "alt must describe the takeaway, not say “image of”".to_string(),
        ));
    }
    if !matches!(spec.layout.as_str(), "tala" | "dagre" | "elk") {
        return Err(Error::Diagram(format!(
            "unsupported D2 layout {:?}; use tala, dagre or elk",
            spec.layout
        )));
    }
    if let Some(direction) = &spec.direction
        && !matches!(direction.as_str(), "right" | "down" | "left" | "up")
    {
        return Err(Error::Diagram(format!(
            "unsupported direction {direction:?}; use right, down, left or up"
        )));
    }
    if let Some(ratio) = spec.aspect_ratio
        && (!ratio.is_finite() || !(0.2..=5.0).contains(&ratio))
    {
        return Err(Error::Diagram(format!(
            "aspect_ratio must be between 0.2 and 5.0, got {ratio}"
        )));
    }
    for (name, value) in [
        ("width", &spec.width),
        ("height", &spec.height),
        ("max_width", &spec.max_width),
        ("max_height", &spec.max_height),
    ] {
        if let Some(value) = value {
            validate_dimension(name, value)?;
        }
    }
    if spec.allow_page_span {
        return Err(Error::Diagram(
            "E_DIAGRAM_PAGE_SPAN: allow_page_span is not supported; split the diagram into one-page specs"
                .to_string(),
        ));
    }
    if let Some(fit) = &spec.fit
        && !matches!(fit.as_str(), "contain" | "width" | "height")
    {
        return Err(Error::Diagram(format!(
            "unsupported fit {fit:?}; use contain, width or height"
        )));
    }
    if let Some(grid) = &spec.grid {
        if grid.rows.is_none() && grid.columns.is_none() {
            return Err(Error::Diagram("grid needs rows or columns".to_string()));
        }
        for (name, value) in [("rows", grid.rows), ("columns", grid.columns)] {
            if let Some(value) = value
                && !(1..=6).contains(&value)
            {
                return Err(Error::Diagram(format!(
                    "grid {name} must be between 1 and 6, got {value}"
                )));
            }
        }
        if grid.gap.is_some_and(|gap| gap > 100) {
            return Err(Error::Diagram("grid gap must be at most 100".to_string()));
        }
    }
    if let Some(format) = &spec.label_format
        && !matches!(format.as_str(), "plain" | "markdown" | "math")
    {
        return Err(Error::Diagram(format!(
            "unsupported label_format {format:?}; use plain, markdown or math"
        )));
    }
    if let Some(spacing) = &spec.spacing {
        for (name, value, max) in [
            ("pad", spacing.pad, 200),
            ("dagre_nodesep", spacing.dagre_nodesep, 500),
            ("dagre_edgesep", spacing.dagre_edgesep, 500),
            (
                "elk_node_between_layers",
                spacing.elk_node_between_layers,
                500,
            ),
            (
                "elk_edge_node_between_layers",
                spacing.elk_edge_node_between_layers,
                500,
            ),
        ] {
            if let Some(value) = value
                && value > max
            {
                return Err(Error::Diagram(format!(
                    "spacing {name} must be at most {max}, got {value}"
                )));
            }
        }
        if (spacing.dagre_nodesep.is_some() || spacing.dagre_edgesep.is_some())
            && spec.layout != "dagre"
        {
            return Err(Error::Diagram(
                "dagre spacing knobs require layout \"dagre\"".to_string(),
            ));
        }
        if (spacing.elk_node_between_layers.is_some()
            || spacing.elk_edge_node_between_layers.is_some())
            && spec.layout != "elk"
        {
            return Err(Error::Diagram(
                "ELK spacing knobs require layout \"elk\"".to_string(),
            ));
        }
    }
    if spec.vars.len() > 20 {
        return Err(Error::Diagram("too many vars (max 20)".to_string()));
    }
    for (name, value) in &spec.vars {
        validate_id(name)?;
        if value.chars().count() > 200 {
            return Err(Error::Diagram(format!(
                "var {name:?} is longer than 200 characters"
            )));
        }
    }
    if spec.imports.len() > 8 {
        return Err(Error::Diagram("too many imports (max 8)".to_string()));
    }
    for import in &spec.imports {
        let path = Path::new(import);
        if path.is_absolute()
            || path
                .components()
                .any(|component| !matches!(component, std::path::Component::Normal(_)))
            || path.extension().and_then(|value| value.to_str()) != Some("d2")
        {
            return Err(Error::Diagram(format!(
                "import {import:?} must be a relative .d2 path under data/d2"
            )));
        }
    }
    for (name, style) in &spec.class_styles {
        validate_id(name)?;
        for (field, value) in [
            ("fill", &style.fill),
            ("stroke", &style.stroke),
            ("font_color", &style.font_color),
        ] {
            if let Some(value) = value
                && !is_hex_color(value)
            {
                return Err(Error::Diagram(format!(
                    "class {name:?} {field} must be a #RRGGBB colour, got {value:?}"
                )));
            }
        }
    }
    match spec.kind.as_str() {
        "flow" | "concept" | "tree" | "decision" => validate_graph(spec),
        "sequence" if !spec.actors.is_empty() || !spec.messages.is_empty() => {
            validate_sequence(spec)
        }
        "sequence" => validate_graph(spec),
        "class" => validate_class(spec),
        "erd" => validate_erd(spec),
        _ => unreachable!("kind checked above"),
    }
}

fn validate_dimension(name: &str, value: &str) -> Result<()> {
    let value = value.trim();
    let valid = if let Some(percent) = value.strip_suffix('%') {
        percent
            .parse::<f32>()
            .is_ok_and(|number| (10.0..=100.0).contains(&number))
    } else if let Some(number) = value
        .strip_suffix("cm")
        .or_else(|| value.strip_suffix("mm"))
        .or_else(|| value.strip_suffix("in"))
        .or_else(|| value.strip_suffix("pt"))
    {
        number.parse::<f32>().is_ok_and(|number| number > 0.0)
    } else {
        value.parse::<f32>().is_ok_and(|number| number > 0.0)
    };
    if !valid {
        return Err(Error::Diagram(format!(
            "{name} must be a percentage (10%-100%), a positive number or a cm/mm/in/pt length; got {value:?}"
        )));
    }
    Ok(())
}

fn is_hex_color(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(u8::is_ascii_hexdigit)
}

fn diagram_direction(spec: &DiagramSpec) -> &str {
    if let Some(direction) = &spec.direction {
        return direction;
    }
    match spec.aspect_ratio {
        Some(ratio) if ratio < 0.9 => "down",
        Some(ratio) if ratio > 1.1 => "right",
        _ if spec.kind == "tree" => "down",
        _ => DEFAULT_DIRECTION,
    }
}

fn validate_graph(spec: &DiagramSpec) -> Result<()> {
    for (id, meta) in &spec.node_meta {
        if !spec.nodes.iter().any(|node| &node.id == id) {
            return Err(Error::Diagram(format!(
                "node_meta references unknown node {id:?}"
            )));
        }
        if let Some(icon) = &meta.icon {
            if icon.starts_with("http://") || icon.starts_with("https://") {
                return Err(Error::Diagram(
                    "remote icon URLs are rejected; use a local path under the guide".to_string(),
                ));
            }
            let path = Path::new(icon);
            if path.is_absolute()
                || path
                    .components()
                    .any(|component| !matches!(component, std::path::Component::Normal(_)))
            {
                return Err(Error::Diagram(format!(
                    "icon {icon:?} must be a relative path inside the guide"
                )));
            }
        }
        if let Some(class) = &meta.class
            && !spec.class_styles.contains_key(class)
        {
            return Err(Error::Diagram(format!(
                "node_meta {id:?} uses unknown class {class:?}"
            )));
        }
        for (name, value) in [("width", &meta.width), ("height", &meta.height)] {
            if let Some(value) = value {
                validate_dimension(name, value)?;
            }
        }
    }
    if spec.nodes.is_empty() || spec.nodes.len() > MAX_NODES {
        return Err(Error::Diagram(format!(
            "diagram must have 1-{MAX_NODES} nodes (found {})",
            spec.nodes.len()
        )));
    }
    if spec.edges.len() > MAX_EDGES {
        return Err(Error::Diagram(format!(
            "diagram has too many edges ({} > {MAX_EDGES}); split it",
            spec.edges.len()
        )));
    }
    let ids = spec
        .nodes
        .iter()
        .map(|node| node.id.as_str())
        .collect::<HashSet<_>>();
    if ids.len() != spec.nodes.len() {
        return Err(Error::Diagram("duplicate node id".to_string()));
    }
    for node in &spec.nodes {
        if node.label.trim().is_empty() && node.label_lines.is_empty() {
            return Err(Error::Diagram(format!(
                "node {:?} has an empty label",
                node.id
            )));
        }
        if !node.label.trim().is_empty() && !node.label_lines.is_empty() {
            return Err(Error::Diagram(format!(
                "node {:?} has both label and label_lines; choose one",
                node.id
            )));
        }
        if node.label_lines.len() > 4 {
            return Err(Error::Diagram(format!(
                "node {:?} has too many label_lines (max 4)",
                node.id
            )));
        }
        for line in &node.label_lines {
            if line.chars().count() > 80 {
                return Err(Error::Diagram(format!(
                    "node {:?} label line is longer than 80 characters",
                    node.id
                )));
            }
        }
        if let Some(shape) = &node.shape
            && !SHAPES.contains(&shape.as_str())
        {
            return Err(Error::Diagram(format!(
                "unsupported node shape {shape:?}; use one of {}",
                SHAPES.join(", ")
            )));
        }
    }
    for edge in &spec.edges {
        if !ids.contains(edge.from.as_str()) || !ids.contains(edge.to.as_str()) {
            return Err(Error::Diagram(format!(
                "edge {:?} -> {:?} references an unknown node",
                edge.from, edge.to
            )));
        }
        validate_edge_style(edge)?;
    }
    if spec.kind == "tree" {
        validate_tree(spec)?;
    }
    let group_ids = spec
        .groups
        .iter()
        .map(|group| group.id.as_str())
        .collect::<HashSet<_>>();
    if group_ids.len() != spec.groups.len() {
        return Err(Error::Diagram("duplicate group id".to_string()));
    }
    let mut grouped_nodes = HashSet::new();
    for group in &spec.groups {
        validate_id(&group.id)?;
        if group.label.trim().is_empty() {
            return Err(Error::Diagram(format!(
                "group {:?} has an empty label",
                group.id
            )));
        }
        if let Some(parent) = &group.parent
            && !group_ids.contains(parent.as_str())
        {
            return Err(Error::Diagram(format!(
                "group {:?} references unknown parent group {parent:?}",
                group.id
            )));
        }
        if let Some(direction) = &group.direction {
            if !matches!(direction.as_str(), "right" | "down" | "left" | "up") {
                return Err(Error::Diagram(format!(
                    "group {:?} has unsupported direction {direction:?}; use right, down, left or up",
                    group.id
                )));
            }
            if spec.layout != "tala" {
                return Err(Error::Diagram(format!(
                    "group {:?} sets direction, which only TALA honours; use layout \"tala\"",
                    group.id
                )));
            }
        }
        for (name, value) in [("width", &group.width), ("height", &group.height)] {
            if let Some(value) = value {
                validate_dimension(name, value)?;
            }
        }
        let mut local_nodes = HashSet::new();
        for id in &group.nodes {
            if !ids.contains(id.as_str()) {
                return Err(Error::Diagram(format!(
                    "group {:?} references unknown node {id:?}",
                    group.id
                )));
            }
            if !local_nodes.insert(id.as_str()) || !grouped_nodes.insert(id.as_str()) {
                return Err(Error::Diagram(format!(
                    "node {id:?} belongs to more than one group"
                )));
            }
        }
    }
    validate_group_nesting(&spec.groups)?;
    Ok(())
}

fn validate_group_nesting(groups: &[Group]) -> Result<()> {
    let by_id = groups
        .iter()
        .map(|group| (group.id.as_str(), group))
        .collect::<HashMap<_, _>>();
    for group in groups {
        let mut depth = 1;
        let mut current = group;
        let mut seen = HashSet::from([group.id.as_str()]);
        while let Some(parent) = current.parent.as_deref() {
            let Some(parent_group) = by_id.get(parent) else {
                return Err(Error::Diagram(format!(
                    "group {:?} references unknown parent group {parent:?}",
                    current.id
                )));
            };
            if !seen.insert(parent) {
                return Err(Error::Diagram(format!(
                    "group nesting cycle at {:?}",
                    current.id
                )));
            }
            depth += 1;
            if depth > MAX_GROUP_DEPTH {
                return Err(Error::Diagram(format!(
                    "group nesting is deeper than {MAX_GROUP_DEPTH} levels at {:?}",
                    group.id
                )));
            }
            current = parent_group;
        }
    }
    Ok(())
}

fn validate_sequence(spec: &DiagramSpec) -> Result<()> {
    if !spec.nodes.is_empty() || !spec.edges.is_empty() || !spec.groups.is_empty() {
        return Err(Error::Diagram(
            "sequence diagrams use actors/messages, not nodes/edges/groups".to_string(),
        ));
    }
    if spec.actors.len() < 2 || spec.actors.len() > MAX_SEQUENCE_ACTORS {
        return Err(Error::Diagram(format!(
            "sequence needs 2-{MAX_SEQUENCE_ACTORS} actors (found {})",
            spec.actors.len()
        )));
    }
    if spec.messages.is_empty() || spec.messages.len() > MAX_SEQUENCE_MESSAGES {
        return Err(Error::Diagram(format!(
            "sequence needs 1-{MAX_SEQUENCE_MESSAGES} messages (found {})",
            spec.messages.len()
        )));
    }
    let ids = spec
        .actors
        .iter()
        .map(|actor| actor.id.as_str())
        .collect::<HashSet<_>>();
    if ids.len() != spec.actors.len() {
        return Err(Error::Diagram("duplicate actor id".to_string()));
    }
    for actor in &spec.actors {
        validate_id(&actor.id)?;
        if actor.label.trim().is_empty() {
            return Err(Error::Diagram(format!(
                "actor {:?} has an empty label",
                actor.id
            )));
        }
    }
    for message in &spec.messages {
        if !ids.contains(message.from.as_str()) || !ids.contains(message.to.as_str()) {
            return Err(Error::Diagram(format!(
                "message {:?} -> {:?} references an unknown actor",
                message.from, message.to
            )));
        }
        if message.label.trim().is_empty() {
            return Err(Error::Diagram(
                "message label must not be empty".to_string(),
            ));
        }
    }
    for note in &spec.notes {
        if !ids.contains(note.actor.as_str()) {
            return Err(Error::Diagram(format!(
                "note references unknown actor {:?}",
                note.actor
            )));
        }
        if note.label.trim().is_empty() {
            return Err(Error::Diagram("note label must not be empty".to_string()));
        }
    }
    Ok(())
}

fn validate_class(spec: &DiagramSpec) -> Result<()> {
    if !spec.nodes.is_empty() || !spec.actors.is_empty() || !spec.messages.is_empty() {
        return Err(Error::Diagram(
            "class diagrams use classes/edges, not nodes/actors/messages".to_string(),
        ));
    }
    if spec.classes.is_empty() || spec.classes.len() > MAX_CLASSES {
        return Err(Error::Diagram(format!(
            "class diagram needs 1-{MAX_CLASSES} classes (found {})",
            spec.classes.len()
        )));
    }
    let ids = spec
        .classes
        .iter()
        .map(|class| class.id.as_str())
        .collect::<HashSet<_>>();
    if ids.len() != spec.classes.len() {
        return Err(Error::Diagram("duplicate class id".to_string()));
    }
    for class in &spec.classes {
        validate_id(&class.id)?;
        if class.label.trim().is_empty() {
            return Err(Error::Diagram(format!(
                "class {:?} has an empty label",
                class.id
            )));
        }
        if class.fields.len() + class.methods.len() > MAX_CLASS_MEMBERS {
            return Err(Error::Diagram(format!(
                "class {:?} has too many members (max {MAX_CLASS_MEMBERS})",
                class.id
            )));
        }
    }
    for edge in &spec.edges {
        if !ids.contains(edge.from.as_str()) || !ids.contains(edge.to.as_str()) {
            return Err(Error::Diagram(format!(
                "class edge {:?} -> {:?} references an unknown class",
                edge.from, edge.to
            )));
        }
        validate_edge_style(edge)?;
    }
    Ok(())
}

fn validate_erd(spec: &DiagramSpec) -> Result<()> {
    if !spec.nodes.is_empty() || !spec.actors.is_empty() || !spec.messages.is_empty() {
        return Err(Error::Diagram(
            "ERD diagrams use tables/edges, not nodes/actors/messages".to_string(),
        ));
    }
    if spec.tables.is_empty() || spec.tables.len() > MAX_TABLES {
        return Err(Error::Diagram(format!(
            "ERD needs 1-{MAX_TABLES} tables (found {})",
            spec.tables.len()
        )));
    }
    let ids = spec
        .tables
        .iter()
        .map(|table| table.id.as_str())
        .collect::<HashSet<_>>();
    if ids.len() != spec.tables.len() {
        return Err(Error::Diagram("duplicate table id".to_string()));
    }
    for table in &spec.tables {
        validate_id(&table.id)?;
        if table.label.trim().is_empty() {
            return Err(Error::Diagram(format!(
                "table {:?} has an empty label",
                table.id
            )));
        }
        if table.columns.is_empty() || table.columns.len() > MAX_COLUMNS {
            return Err(Error::Diagram(format!(
                "table {:?} needs 1-{MAX_COLUMNS} columns",
                table.id
            )));
        }
        for column in &table.columns {
            if column.name.trim().is_empty() || column.type_name.trim().is_empty() {
                return Err(Error::Diagram(format!(
                    "table {:?} has a column with an empty name/type",
                    table.id
                )));
            }
            if let Some(constraint) = &column.constraint
                && !matches!(constraint.as_str(), "PK" | "FK" | "UNQ")
            {
                return Err(Error::Diagram(format!(
                    "unsupported column constraint {constraint:?}; use PK, FK or UNQ"
                )));
            }
        }
    }
    for edge in &spec.edges {
        validate_table_reference(&edge.from, spec)?;
        validate_table_reference(&edge.to, spec)?;
        validate_edge_style(edge)?;
    }
    Ok(())
}

fn validate_table_reference(reference: &str, spec: &DiagramSpec) -> Result<()> {
    let Some((table, column)) = reference.split_once('.') else {
        return Err(Error::Diagram(format!(
            "ERD reference {reference:?} must be table.column"
        )));
    };
    let Some(table) = spec.tables.iter().find(|candidate| candidate.id == table) else {
        return Err(Error::Diagram(format!(
            "ERD reference {reference:?} uses an unknown table"
        )));
    };
    if !table
        .columns
        .iter()
        .any(|candidate| candidate.name == column)
    {
        return Err(Error::Diagram(format!(
            "ERD reference {reference:?} uses an unknown column"
        )));
    }
    Ok(())
}

fn validate_edge_style(edge: &Edge) -> Result<()> {
    if let Some(arrowhead) = &edge.arrowhead
        && !matches!(
            arrowhead.as_str(),
            "triangle" | "none" | "cf-one" | "cf-many" | "cf-one-required" | "cf-many-required"
        )
    {
        return Err(Error::Diagram(format!(
            "unsupported arrowhead {arrowhead:?}"
        )));
    }
    if let Some(line) = &edge.line
        && !matches!(line.as_str(), "solid" | "dashed")
    {
        return Err(Error::Diagram(format!("unsupported line style {line:?}")));
    }
    Ok(())
}

fn validate_id(id: &str) -> Result<()> {
    let valid = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
        && id.chars().all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || character == '_'
                || character == '-'
        });
    if valid {
        Ok(())
    } else {
        Err(Error::Diagram(format!(
            "diagram id must match ^[a-z0-9][a-z0-9_-]{{0,63}}$: {id:?}"
        )))
    }
}

fn validate_tree(spec: &DiagramSpec) -> Result<()> {
    let mut incoming = HashSet::new();
    for edge in &spec.edges {
        incoming.insert(edge.to.as_str());
    }
    let roots = spec
        .nodes
        .iter()
        .filter(|node| !incoming.contains(node.id.as_str()))
        .count();
    if roots != 1 {
        return Err(Error::Diagram(
            "tree needs exactly one root (no incoming edges)".to_string(),
        ));
    }
    let mut parent_count = HashMap::<&str, usize>::new();
    for edge in &spec.edges {
        *parent_count.entry(edge.to.as_str()).or_default() += 1;
    }
    if parent_count.values().any(|count| *count > 1) {
        return Err(Error::Diagram(
            "tree node has multiple parents; use concept/flow or split it".to_string(),
        ));
    }
    let depth = tree_depth(spec);
    if depth > MAX_DEPTH {
        return Err(Error::Diagram(format!(
            "tree depth {depth} exceeds {MAX_DEPTH}; split it"
        )));
    }
    Ok(())
}

fn tree_depth(spec: &DiagramSpec) -> usize {
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut incoming = HashSet::new();
    for edge in &spec.edges {
        children
            .entry(edge.from.as_str())
            .or_default()
            .push(edge.to.as_str());
        incoming.insert(edge.to.as_str());
    }
    fn walk(id: &str, children: &HashMap<&str, Vec<&str>>, seen: &mut HashSet<String>) -> usize {
        if !seen.insert(id.to_string()) {
            return MAX_DEPTH + 1;
        }
        let depth = children
            .get(id)
            .into_iter()
            .flatten()
            .map(|child| walk(child, children, seen))
            .max()
            .unwrap_or(0)
            + 1;
        seen.remove(id);
        depth
    }
    spec.nodes
        .iter()
        .filter(|node| !incoming.contains(node.id.as_str()))
        .map(|node| walk(&node.id, &children, &mut HashSet::new()))
        .max()
        .unwrap_or(0)
}

pub fn d2_source(spec: &DiagramSpec, theme: &DiagramTheme) -> Result<String> {
    validate_spec(spec)?;
    let hash = spec_hash(spec)?;
    let mut out = String::new();
    out.push_str(&format!("# spec_sha256: {hash}\n"));
    out.push_str(&format!("# engine: d2 {D2_VERSION}\n"));
    match spec.kind.as_str() {
        "sequence" if !spec.actors.is_empty() || !spec.messages.is_empty() => {
            sequence_source(spec, &mut out)?;
        }
        "class" => class_source(spec, theme, &mut out)?,
        "erd" => erd_source(spec, theme, &mut out)?,
        _ => graph_source(spec, theme, &mut out)?,
    }
    ensure_source_allowlist(&out)?;
    Ok(out)
}

fn ensure_source_allowlist(source: &str) -> Result<()> {
    let mut block_pipes = 0;
    for line in source.lines() {
        let trimmed = line.trim_start();
        if block_pipes > 0 {
            let pipes = trimmed
                .chars()
                .take_while(|character| *character == '|')
                .count();
            if pipes >= block_pipes {
                block_pipes = 0;
            }
            continue;
        }
        let trimmed_end = line.trim_end();
        for tag in ["|md", "|latex", "|tex"] {
            if let Some(before) = trimmed_end.strip_suffix(tag) {
                block_pipes = 1 + before
                    .chars()
                    .rev()
                    .take_while(|character| *character == '|')
                    .count();
                break;
            }
        }
        if block_pipes > 0 {
            continue;
        }
        for forbidden in ["layers:", "scenarios:", "steps:", "animate"] {
            if trimmed.starts_with(forbidden) {
                return Err(Error::Diagram(format!(
                    "generated D2 source contains forbidden directive {forbidden:?}"
                )));
            }
        }
    }
    Ok(())
}

fn sequence_source(spec: &DiagramSpec, out: &mut String) -> Result<()> {
    // v0.12 `layout: sequence` with numbering off keeps the v0.9 message
    // order and look while avoiding the legacy `sequence_diagram` shape.
    out.push_str("layout: sequence\nlayout.numbered: false\n");
    let format = label_format(spec);
    let keys = spec
        .actors
        .iter()
        .enumerate()
        .map(|(index, actor)| (actor.id.as_str(), format!("a{index}")))
        .collect::<HashMap<_, _>>();
    for actor in &spec.actors {
        let key = &keys[actor.id.as_str()];
        if format == "plain" {
            out.push_str(&format!("{key}: {}\n", d2_quote(&actor.label)));
        } else {
            block_label(out, "", &format!("{key}: "), format, &actor.label, "")?;
        }
    }
    for message in &spec.messages {
        let from = &keys[message.from.as_str()];
        let to = &keys[message.to.as_str()];
        if format == "plain" {
            out.push_str(&format!("{from} -> {to}: {}\n", d2_quote(&message.label)));
        } else {
            block_label(
                out,
                "",
                &format!("{from} -> {to}: "),
                format,
                &message.label,
                "",
            )?;
        }
    }
    for note in &spec.notes {
        let key = &keys[note.actor.as_str()];
        if format == "plain" {
            out.push_str(&format!("{key}: {{ note: {} }}\n", d2_quote(&note.label)));
        } else {
            block_label(
                out,
                "",
                &format!("{key}: {{ note: "),
                format,
                &note.label,
                " }",
            )?;
        }
    }
    Ok(())
}

fn class_source(spec: &DiagramSpec, theme: &DiagramTheme, out: &mut String) -> Result<()> {
    write_imports_vars(spec, out);
    out.push_str(&format!("direction: {}\n", diagram_direction(spec)));
    let format = label_format(spec);
    let keys = spec
        .classes
        .iter()
        .enumerate()
        .map(|(index, class)| (class.id.as_str(), format!("c{index}")))
        .collect::<HashMap<_, _>>();
    for class in &spec.classes {
        let key = &keys[class.id.as_str()];
        if format == "plain" {
            out.push_str(&format!(
                "{key}: {} {{\n  shape: class\n",
                d2_quote(&class.label)
            ));
        } else {
            out.push_str(&format!("{key}: {{\n"));
            block_label(out, "  ", "label: ", format, &class.label, "")?;
            out.push_str("  shape: class\n");
        }
        for field in &class.fields {
            let (key, value) = split_member(field);
            out.push_str(&format!("  {}: {}\n", d2_quote(key), d2_quote(value)));
        }
        for method in &class.methods {
            let (key, value) = split_member(method);
            out.push_str(&format!("  {}: {}\n", d2_quote(key), d2_quote(value)));
        }
        out.push_str("}\n");
    }
    for edge in &spec.edges {
        write_edge(
            out,
            &keys[edge.from.as_str()],
            &keys[edge.to.as_str()],
            edge,
            format,
        )?;
    }
    apply_graph_style(spec, theme, out);
    Ok(())
}

fn erd_source(spec: &DiagramSpec, theme: &DiagramTheme, out: &mut String) -> Result<()> {
    write_imports_vars(spec, out);
    out.push_str(&format!("direction: {}\n", diagram_direction(spec)));
    let format = label_format(spec);
    let keys = spec
        .tables
        .iter()
        .enumerate()
        .map(|(index, table)| (table.id.as_str(), format!("t{index}")))
        .collect::<HashMap<_, _>>();
    for table in &spec.tables {
        let key = &keys[table.id.as_str()];
        if format == "plain" {
            out.push_str(&format!(
                "{key}: {} {{\n  shape: sql-table\n",
                d2_quote(&table.label)
            ));
        } else {
            out.push_str(&format!("{key}: {{\n"));
            block_label(out, "  ", "label: ", format, &table.label, "")?;
            out.push_str("  shape: sql-table\n");
        }
        for column in &table.columns {
            let constraint = column
                .constraint
                .as_deref()
                .map(|value| match value {
                    "PK" => "primary_key",
                    "FK" => "foreign_key",
                    "UNQ" => "unique",
                    other => other,
                })
                .map(|value| format!(" {{constraint: {value}}}"))
                .unwrap_or_default();
            out.push_str(&format!(
                "  {}: {}{}\n",
                d2_quote(&column.name),
                d2_quote(&column.type_name),
                constraint
            ));
        }
        out.push_str("}\n");
    }
    for edge in &spec.edges {
        let from = table_reference(&edge.from, &keys);
        let to = table_reference(&edge.to, &keys);
        write_edge(out, &from, &to, edge, format)?;
    }
    apply_graph_style(spec, theme, out);
    Ok(())
}

fn graph_source(spec: &DiagramSpec, theme: &DiagramTheme, out: &mut String) -> Result<()> {
    write_imports_vars(spec, out);
    let format = label_format(spec);
    let node_keys = spec
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.id.as_str(), format!("n{index}")))
        .collect::<HashMap<_, _>>();
    let group_keys = spec
        .groups
        .iter()
        .enumerate()
        .map(|(index, group)| (group.id.as_str(), format!("g{index}")))
        .collect::<HashMap<_, _>>();
    let groups_by_id = spec
        .groups
        .iter()
        .map(|group| (group.id.as_str(), group))
        .collect::<HashMap<_, _>>();
    let mut group_children = HashMap::<Option<&str>, Vec<&Group>>::new();
    for group in &spec.groups {
        group_children
            .entry(group.parent.as_deref())
            .or_default()
            .push(group);
    }
    if spec.kind == "sequence" {
        out.push_str("layout: sequence\nlayout.numbered: false\n");
    } else {
        out.push_str(&format!("direction: {}\n", diagram_direction(spec)));
    }
    if let Some(grid) = &spec.grid {
        if let Some(rows) = grid.rows {
            out.push_str(&format!("grid-rows: {rows}\n"));
        }
        if let Some(columns) = grid.columns {
            out.push_str(&format!("grid-columns: {columns}\n"));
        }
        if let Some(gap) = grid.gap {
            out.push_str(&format!("grid-gap: {gap}\n"));
        }
    }
    let mut grouped: HashMap<&str, &str> = HashMap::new();
    for group in &spec.groups {
        for node in &group.nodes {
            grouped.insert(node.as_str(), group.id.as_str());
        }
    }
    for group in group_children.get(&None).into_iter().flatten() {
        write_group(
            out,
            "",
            group,
            spec,
            &node_keys,
            &group_keys,
            &group_children,
            format,
        )?;
    }
    for node in &spec.nodes {
        if grouped.contains_key(node.id.as_str()) {
            continue;
        }
        write_node(
            out,
            "",
            &node_keys[node.id.as_str()],
            node,
            spec.node_meta.get(&node.id),
            format,
        )?;
    }
    write_class_styles(spec, out);
    for edge in &spec.edges {
        write_edge(
            out,
            &d2_reference(
                edge.from.as_str(),
                &node_keys,
                &group_keys,
                &grouped,
                &groups_by_id,
            ),
            &d2_reference(
                edge.to.as_str(),
                &node_keys,
                &group_keys,
                &grouped,
                &groups_by_id,
            ),
            edge,
            format,
        )?;
    }
    apply_graph_style(spec, theme, out);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_group(
    out: &mut String,
    indent: &str,
    group: &Group,
    spec: &DiagramSpec,
    node_keys: &HashMap<&str, String>,
    group_keys: &HashMap<&str, String>,
    group_children: &HashMap<Option<&str>, Vec<&Group>>,
    format: &str,
) -> Result<()> {
    let key = &group_keys[group.id.as_str()];
    if format == "plain" {
        out.push_str(&format!("{indent}{key}: {} {{\n", d2_quote(&group.label)));
    } else {
        out.push_str(&format!("{indent}{key}: {{\n"));
        block_label(
            out,
            &format!("{indent}  "),
            "label: ",
            format,
            &group.label,
            "",
        )?;
    }
    if let Some(direction) = &group.direction {
        out.push_str(&format!("{indent}  direction: {direction}\n"));
    }
    for (name, value) in [("width", &group.width), ("height", &group.height)] {
        if let Some(value) = value {
            out.push_str(&format!("{indent}  {name}: {value}\n"));
        }
    }
    for child in group_children
        .get(&Some(group.id.as_str()))
        .into_iter()
        .flatten()
    {
        write_group(
            out,
            &format!("{indent}  "),
            child,
            spec,
            node_keys,
            group_keys,
            group_children,
            format,
        )?;
    }
    for node in &group.nodes {
        let Some(node_spec) = spec.nodes.iter().find(|candidate| &candidate.id == node) else {
            continue;
        };
        write_node(
            out,
            &format!("{indent}  "),
            &node_keys[node_spec.id.as_str()],
            node_spec,
            spec.node_meta.get(&node_spec.id),
            format,
        )?;
    }
    out.push_str(&format!("{indent}}}\n"));
    Ok(())
}

fn write_imports_vars(spec: &DiagramSpec, out: &mut String) {
    for import in &spec.imports {
        out.push_str(&format!("...@{import}\n"));
    }
    if !spec.vars.is_empty() {
        out.push_str("vars: {\n");
        for (name, value) in &spec.vars {
            out.push_str(&format!("  {name}: {}\n", d2_quote(value)));
        }
        out.push_str("}\n");
    }
}

fn write_class_styles(spec: &DiagramSpec, out: &mut String) {
    if spec.class_styles.is_empty() {
        return;
    }
    out.push_str("classes: {\n");
    for (name, style) in &spec.class_styles {
        out.push_str(&format!("  {name}: {{\n    style: {{\n"));
        for (field, value) in [
            ("fill", &style.fill),
            ("stroke", &style.stroke),
            ("font-color", &style.font_color),
        ] {
            if let Some(value) = value {
                out.push_str(&format!("      {field}: {}\n", d2_quote(value)));
            }
        }
        out.push_str("    }\n  }\n");
    }
    out.push_str("}\n");
}

fn write_node(
    out: &mut String,
    indent: &str,
    key: &str,
    node: &Node,
    meta: Option<&NodeMeta>,
    format: &str,
) -> Result<()> {
    let label = if node.label_lines.is_empty() {
        node.label.clone()
    } else {
        node.label_lines.join("\n")
    };
    let has_block = format != "plain"
        || node.shape.is_some()
        || meta.is_some_and(|meta| {
            meta.tooltip.is_some()
                || meta.link.is_some()
                || meta.icon.is_some()
                || meta.class.is_some()
                || meta.width.is_some()
                || meta.height.is_some()
        });
    if has_block {
        if format == "plain" {
            out.push_str(&format!("{indent}{key}: {} {{\n", d2_quote(&label)));
        } else {
            out.push_str(&format!("{indent}{key}: {{\n"));
            block_label(out, &format!("{indent}  "), "label: ", format, &label, "")?;
        }
        if let Some(shape) = &node.shape {
            out.push_str(&format!("{indent}  shape: {}\n", d2_shape(shape)));
        }
        if let Some(meta) = meta {
            if let Some(tooltip) = &meta.tooltip {
                out.push_str(&format!("{indent}  tooltip: {}\n", d2_quote(tooltip)));
            }
            if let Some(link) = &meta.link {
                out.push_str(&format!("{indent}  link: {}\n", d2_quote(link)));
            }
            if let Some(icon) = &meta.icon {
                out.push_str(&format!("{indent}  icon: {}\n", d2_quote(icon)));
            }
            if let Some(class) = &meta.class {
                out.push_str(&format!("{indent}  class: {class}\n"));
            }
            for (name, value) in [("width", &meta.width), ("height", &meta.height)] {
                if let Some(value) = value {
                    out.push_str(&format!("{indent}  {name}: {value}\n"));
                }
            }
        }
        out.push_str(&format!("{indent}}}\n"));
    } else {
        out.push_str(&format!("{indent}{key}: {}\n", d2_quote(&label)));
    }
    Ok(())
}

fn write_edge(out: &mut String, from: &str, to: &str, edge: &Edge, format: &str) -> Result<()> {
    let connection = if edge.arrowhead.as_deref() == Some("none") {
        format!("{from} -- {to}")
    } else {
        format!("{from} -> {to}")
    };
    let mut style = String::new();
    if let Some(arrowhead) = &edge.arrowhead
        && arrowhead != "none"
        && arrowhead != "triangle"
    {
        style.push_str(&format!("  target-arrowhead.shape: {arrowhead}\n"));
    }
    if edge.line.as_deref() == Some("dashed") {
        style.push_str("  style.stroke-dash: 4\n");
    }
    if format != "plain"
        && let Some(label) = edge.label.as_deref().filter(|label| !label.is_empty())
    {
        let suffix = if style.is_empty() { "" } else { " {" };
        block_label(out, "", &format!("{connection}: "), format, label, suffix)?;
        if !style.is_empty() {
            out.push_str(&style);
            out.push_str("}\n");
        }
        return Ok(());
    }
    let label = edge
        .label
        .as_deref()
        .map(|label| format!(": {}", d2_quote(label)))
        .unwrap_or_default();
    if style.is_empty() {
        out.push_str(&format!("{connection}{label}\n"));
    } else {
        out.push_str(&format!("{connection}{label} {{\n{style}}}\n"));
    }
    Ok(())
}

fn apply_graph_style(spec: &DiagramSpec, theme: &DiagramTheme, out: &mut String) {
    if spec.kind == "sequence" {
        return;
    }
    out.push_str(&format!("style: {{ fill: {} }}\n", d2_quote(&theme.paper)));
    out.push_str("*.style: {\n");
    out.push_str(&format!("  fill: {}\n", d2_quote(&theme.paper)));
    out.push_str(&format!("  stroke: {}\n", d2_quote(&theme.accent)));
    out.push_str(&format!("  font-color: {}\n", d2_quote(&theme.ink)));
    out.push_str(&format!("  font-size: {:.0}\n", theme.label_size));
    out.push_str("  border-radius: 3\n");
    out.push_str("}\n");
    out.push_str("(* -> *)[*].style: {\n");
    out.push_str(&format!("  stroke: {}\n", d2_quote(&theme.accent)));
    out.push_str(&format!("  font-color: {}\n", d2_quote(&theme.muted)));
    out.push_str(&format!("  font-size: {:.0}\n", theme.edge_size));
    out.push_str("}\n");
}

fn split_member(member: &str) -> (&str, &str) {
    member
        .split_once(':')
        .map(|(key, value)| (key.trim(), value.trim()))
        .unwrap_or((member.trim(), "void"))
}

fn table_reference(reference: &str, keys: &HashMap<&str, String>) -> String {
    let Some((table, column)) = reference.split_once('.') else {
        return reference.to_string();
    };
    let key = keys
        .get(table)
        .cloned()
        .unwrap_or_else(|| table.to_string());
    format!("{key}.{column}")
}

fn d2_reference(
    id: &str,
    node_keys: &HashMap<&str, String>,
    group_keys: &HashMap<&str, String>,
    grouped: &HashMap<&str, &str>,
    groups_by_id: &HashMap<&str, &Group>,
) -> String {
    let key = node_keys.get(id).cloned().unwrap_or_else(|| d2_key(id));
    match grouped.get(id) {
        Some(group) => {
            let path = group_path(group, group_keys, groups_by_id);
            format!("{path}.{key}")
        }
        None => key,
    }
}

/// Full D2 path for a container, walking `parent` links outermost first.
fn group_path(
    id: &str,
    group_keys: &HashMap<&str, String>,
    groups_by_id: &HashMap<&str, &Group>,
) -> String {
    let mut parts = Vec::new();
    let mut current = Some(id);
    while let Some(id) = current {
        parts.push(group_keys.get(id).cloned().unwrap_or_else(|| d2_key(id)));
        current = groups_by_id
            .get(id)
            .and_then(|group| group.parent.as_deref());
    }
    parts.reverse();
    parts.join(".")
}

fn d2_key(id: &str) -> String {
    let mut key = String::from("n");
    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric() {
            key.push(byte as char);
        } else {
            key.push('_');
        }
    }
    key
}

fn d2_quote(value: &str) -> String {
    let mut out = String::from("\"");
    for character in value.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '$' => out.push_str("\\$"),
            '\n' | '\r' => out.push_str("\\n"),
            _ => out.push(character),
        }
    }
    out.push('"');
    out
}

/// Spec shape spelling to the canonical D2 shape name.
fn d2_shape(shape: &str) -> &str {
    match shape {
        "stored_data" => "stored-data",
        other => other,
    }
}

fn label_format(spec: &DiagramSpec) -> &str {
    spec.label_format.as_deref().unwrap_or("plain")
}

/// Write a D2 block-string label (`|md` / `|latex`) with the content indented
/// under it. The pipe delimiter grows when the content itself has lines that
/// start with `|` (for example a Markdown table row).
fn block_label(
    out: &mut String,
    indent: &str,
    prefix: &str,
    format: &str,
    value: &str,
    suffix: &str,
) -> Result<()> {
    let tag = match format {
        "markdown" => "md",
        "math" => "latex",
        other => {
            return Err(Error::Diagram(format!(
                "label_format {other:?} has no block-string syntax"
            )));
        }
    };
    let leading_pipes = value
        .lines()
        .map(|line| {
            line.trim_start()
                .chars()
                .take_while(|character| *character == '|')
                .count()
        })
        .max()
        .unwrap_or(0);
    let delimiter = "|".repeat(leading_pipes + 1);
    out.push_str(&format!("{indent}{prefix}{delimiter}{tag}\n"));
    for line in value.lines() {
        if line.trim().is_empty() {
            out.push('\n');
        } else {
            out.push_str(&format!("{indent}  {line}\n"));
        }
    }
    out.push_str(&format!("{indent}{delimiter}{suffix}\n"));
    Ok(())
}

pub fn postprocess_svg(
    svg: &str,
    title: &str,
    alt: &str,
    paper: &str,
    key: &str,
) -> Result<String> {
    let root_start = svg
        .find("<svg")
        .ok_or_else(|| Error::Diagram("D2 output has no <svg> root".to_string()))?;
    let root_end = svg[root_start..]
        .find('>')
        .map(|offset| root_start + offset)
        .ok_or_else(|| Error::Diagram("D2 SVG root is not closed".to_string()))?;
    let root = &svg[root_start..root_end];
    let title_id = format!("diagram-{key}-title");
    let desc_id = format!("diagram-{key}-desc");
    let mut root = root.to_string();
    if !root.contains("role=") {
        root = root.replacen("<svg", "<svg role=\"img\"", 1);
    }
    if !root.contains("aria-labelledby=") {
        root = root.replacen(
            "<svg",
            &format!("<svg aria-labelledby=\"{title_id} {desc_id}\""),
            1,
        );
    }
    let mut out = String::new();
    out.push_str(&svg[..root_start]);
    out.push_str(&root);
    out.push('>');
    out.push_str(&format!(
        "<title id=\"{title_id}\">{}</title><desc id=\"{desc_id}\">{}</desc>",
        xml_escape(title),
        xml_escape(alt)
    ));
    out.push_str(&svg[root_end + 1..]);
    let attrs = format!(
        "paint-order=\"stroke\" stroke=\"{}\" stroke-width=\"4\" stroke-linejoin=\"round\"",
        xml_escape(paper)
    );
    for class in ["class=\"text-italic fill-N2\"", "class=\"text-italic\""] {
        out = out.replace(class, &format!("{class} {attrs}"));
    }
    sanitize_svg(&out, Path::new("<d2-generated>"))?;
    Ok(out)
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn write_spec(guide_root: &Path, spec: &DiagramSpec) -> Result<PathBuf> {
    validate_spec(spec)?;
    let path = spec_path(guide_root, &spec.id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| Error::Io {
            path: parent.to_path_buf(),
            source: error,
        })?;
    }
    std::fs::write(&path, spec_to_json(spec)?).map_err(|error| Error::Io {
        path: path.clone(),
        source: error,
    })?;
    Ok(path)
}

pub fn write_d2_source(
    guide_root: &Path,
    spec: &DiagramSpec,
    theme: &DiagramTheme,
) -> Result<PathBuf> {
    let path = d2_path(guide_root, &spec.id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| Error::Io {
            path: parent.to_path_buf(),
            source: error,
        })?;
    }
    for import in &spec.imports {
        let import_path = path.parent().unwrap_or_else(|| Path::new(".")).join(import);
        if !import_path.is_file() {
            return Err(Error::Diagram(format!(
                "diagram {:?} import {import:?} is missing under data/d2",
                spec.id
            )));
        }
    }
    std::fs::write(&path, d2_source(spec, theme)?).map_err(|error| Error::Io {
        path: path.clone(),
        source: error,
    })?;
    Ok(path)
}

pub fn read_spec(guide_root: &Path, id: &str) -> Result<DiagramSpec> {
    let path = spec_path(guide_root, id);
    let text = std::fs::read_to_string(&path).map_err(|error| Error::Io {
        path: path.clone(),
        source: error,
    })?;
    let spec = spec_from_json(&text)?;
    if spec.id != id {
        return Err(Error::Diagram(format!(
            "spec id {:?} does not match filename {:?}",
            spec.id, id
        )));
    }
    Ok(spec)
}

pub fn read_specs(guide_root: &Path) -> Result<Vec<DiagramSpec>> {
    let directory = guide_root.join("diagrams");
    if !directory.is_dir() {
        return Ok(Vec::new());
    }
    let mut specs = Vec::new();
    for entry in std::fs::read_dir(&directory).map_err(|error| Error::Io {
        path: directory.clone(),
        source: error,
    })? {
        let entry = entry.map_err(|error| Error::Io {
            path: directory.clone(),
            source: error,
        })?;
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some("json") {
            continue;
        }
        let id = path
            .file_stem()
            .and_then(|value| value.to_str())
            .ok_or_else(|| Error::Diagram(format!("invalid spec filename: {}", path.display())))?;
        specs.push(read_spec(guide_root, id)?);
    }
    specs.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(specs)
}

pub fn load_assets(guide_root: &Path) -> Result<HashMap<String, DiagramAsset>> {
    load_assets_filtered(guide_root, None, None)
}

/// Load only diagrams referenced by a Markdown body. Drafts with a spec but no
/// manifest therefore do not block an unrelated build.
pub fn load_assets_for(guide_root: &Path, markdown: &str) -> Result<HashMap<String, DiagramAsset>> {
    load_assets_with_theme(guide_root, markdown, None)
}

/// Load referenced diagrams and reject a manifest built with another theme.
pub fn load_assets_with_theme(
    guide_root: &Path,
    markdown: &str,
    theme_digest: Option<&str>,
) -> Result<HashMap<String, DiagramAsset>> {
    let ids = referenced_ids(markdown);
    load_assets_filtered(guide_root, Some(&ids), theme_digest)
}

pub fn referenced_ids(markdown: &str) -> HashSet<String> {
    let mut ids = HashSet::new();
    for line in markdown.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix(":::") else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(rest) = rest.strip_prefix("diagram") else {
            continue;
        };
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        for token in rest.split_whitespace() {
            if let Some(value) = token.strip_prefix("id=") {
                let value = value.trim_matches(['"', '\'']);
                if !value.is_empty() {
                    ids.insert(value.to_string());
                }
            }
        }
    }
    ids
}

fn load_assets_filtered(
    guide_root: &Path,
    wanted: Option<&HashSet<String>>,
    expected_theme: Option<&str>,
) -> Result<HashMap<String, DiagramAsset>> {
    let slug = guide_slug(guide_root);
    let mut assets = HashMap::new();
    for spec in read_specs(guide_root)? {
        if wanted.is_some_and(|ids| !ids.contains(&spec.id)) {
            continue;
        }
        let manifest = read_manifest(guide_root, &spec.id)?.ok_or_else(|| {
            Error::Diagram(format!(
                "diagram {:?} has no manifest; run `folisift diagram build --guide {slug} --id {}`",
                spec.id, spec.id
            ))
        })?;
        let expected = spec_hash(&spec)?;
        if manifest.spec_sha256 != expected {
            return Err(Error::Diagram(format!(
                "diagram {:?} is stale; run `folisift diagram build --guide {slug} --id {}`",
                spec.id, spec.id
            )));
        }
        if manifest.d2_version != D2_VERSION
            || manifest.postprocess_version != POSTPROCESS_VERSION
            || manifest.sketch != spec.sketch
            || manifest.tala_seeds != TALA_SEEDS
            || manifest.theme_digest.is_empty()
        {
            return Err(Error::Diagram(format!(
                "diagram {:?} was built with a different engine/post-processor; rebuild it with `folisift diagram build --guide {slug} --id {}`",
                spec.id, spec.id
            )));
        }
        if expected_theme.is_some_and(|digest| manifest.theme_digest != digest) {
            return Err(Error::Diagram(format!(
                "diagram {:?} was built with a different palette/font theme; rebuild it with `folisift diagram build --guide {slug} --id {}`",
                spec.id, spec.id
            )));
        }
        let svg_path = safe_asset_path(guide_root, &manifest.svg)?;
        let svg = std::fs::read(&svg_path).map_err(|error| {
            Error::Diagram(format!(
                "diagram {:?} SVG is missing ({}); run `folisift diagram build --guide {slug} --id {}`",
                spec.id,
                error,
                spec.id
            ))
        })?;
        let actual = blake3::hash(&svg).to_hex().to_string();
        if actual != manifest.svg_sha256 {
            return Err(Error::Diagram(format!(
                "diagram {:?} SVG hash mismatch; run `folisift diagram build --guide {slug} --id {}`",
                spec.id, spec.id
            )));
        }
        assets.insert(
            spec.id.clone(),
            DiagramAsset {
                id: spec.id.clone(),
                path: manifest.svg.clone(),
                caption: compose_caption(&spec),
                alt: spec.alt.clone(),
                source: spec.source.clone(),
                width: spec.width.clone(),
                max_width: spec.max_width.clone(),
                max_height: spec.max_height.clone().or_else(|| spec.height.clone()),
                fit: spec.fit.clone(),
            },
        );
    }
    Ok(assets)
}

pub fn compose_caption(spec: &DiagramSpec) -> String {
    format!("{} [{}]", spec.caption, spec.source)
}

pub fn read_manifest(guide_root: &Path, id: &str) -> Result<Option<DiagramManifest>> {
    let path = manifest_path(guide_root, id);
    if !path.is_file() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path).map_err(|error| Error::Io {
        path: path.clone(),
        source: error,
    })?;
    let manifest = serde_json::from_str(&text)
        .map_err(|error| Error::Diagram(format!("diagram manifest {id:?}: {error}")))?;
    Ok(Some(manifest))
}

pub fn statuses(guide_slug: &str, guide_root: &Path) -> Result<Vec<DiagramStatus>> {
    let mut statuses = Vec::new();
    let mut known = HashSet::new();
    let directory = guide_root.join("diagrams");
    if directory.is_dir() {
        for entry in std::fs::read_dir(&directory).map_err(|error| Error::Io {
            path: directory.clone(),
            source: error,
        })? {
            let entry = entry.map_err(|error| Error::Io {
                path: directory.clone(),
                source: error,
            })?;
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) != Some("json") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|value| value.to_str()) else {
                continue;
            };
            known.insert(id.to_string());
            match read_spec(guide_root, id) {
                Ok(spec) => statuses.push(status_for_spec(guide_slug, guide_root, &spec)?),
                Err(error) => statuses.push(DiagramStatus {
                    id: id.to_string(),
                    state: DiagramState::Invalid,
                    spec: path.display().to_string(),
                    manifest: None,
                    svg: None,
                    command: format!("folisift diagram status --guide {guide_slug}"),
                    message: Some(error.to_string()),
                }),
            }
        }
    }
    let manifests = guide_root.join("data/diagrams");
    if manifests.is_dir() {
        for entry in std::fs::read_dir(&manifests).map_err(|error| Error::Io {
            path: manifests.clone(),
            source: error,
        })? {
            let entry = entry.map_err(|error| Error::Io {
                path: manifests.clone(),
                source: error,
            })?;
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) != Some("json") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|value| value.to_str()) else {
                continue;
            };
            if !known.contains(id) {
                statuses.push(DiagramStatus {
                    id: id.to_string(),
                    state: DiagramState::MissingSpec,
                    spec: spec_path(guide_root, id).display().to_string(),
                    manifest: Some(path.display().to_string()),
                    svg: None,
                    command: format!("folisift diagram status --guide {guide_slug}"),
                    message: Some("manifest has no matching spec".to_string()),
                });
            }
        }
    }
    statuses.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(statuses)
}

/// IDs whose pre-generated SVG was rendered with another theme digest.
pub fn theme_stale_ids(guide_root: &Path, current_digest: &str) -> Result<Vec<String>> {
    let mut stale = Vec::new();
    let directory = guide_root.join("data/diagrams");
    if !directory.is_dir() {
        return Ok(stale);
    }
    for entry in std::fs::read_dir(&directory).map_err(|error| Error::Io {
        path: directory.clone(),
        source: error,
    })? {
        let path = entry
            .map_err(|error| Error::Io {
                path: directory.clone(),
                source: error,
            })?
            .path();
        if path.extension().and_then(|value| value.to_str()) != Some("json") {
            continue;
        }
        let Some(id) = path.file_stem().and_then(|value| value.to_str()) else {
            continue;
        };
        if let Ok(Some(manifest)) = read_manifest(guide_root, id)
            && manifest.theme_digest != current_digest
        {
            stale.push(id.to_string());
        }
    }
    stale.sort();
    Ok(stale)
}

fn guide_slug(guide_root: &Path) -> String {
    guide_root
        .file_name()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("<guide>")
        .to_string()
}

fn status_for_spec(
    guide_slug: &str,
    guide_root: &Path,
    spec: &DiagramSpec,
) -> Result<DiagramStatus> {
    let command = format!(
        "folisift diagram build --guide {guide_slug} --id {}",
        spec.id
    );
    let manifest = match read_manifest(guide_root, &spec.id) {
        Ok(Some(manifest)) => manifest,
        Ok(None) => {
            return Ok(DiagramStatus {
                id: spec.id.clone(),
                state: DiagramState::Missing,
                spec: spec_path(guide_root, &spec.id).display().to_string(),
                manifest: None,
                svg: None,
                command,
                message: Some("no manifest".to_string()),
            });
        }
        Err(error) => {
            return Ok(DiagramStatus {
                id: spec.id.clone(),
                state: DiagramState::Invalid,
                spec: spec_path(guide_root, &spec.id).display().to_string(),
                manifest: Some(manifest_path(guide_root, &spec.id).display().to_string()),
                svg: None,
                command,
                message: Some(error.to_string()),
            });
        }
    };
    if manifest.spec_sha256 != spec_hash(spec)?
        || manifest.svg_sha256.is_empty()
        || manifest.svg.is_empty()
        || !d2_path(guide_root, &spec.id).is_file()
    {
        return Ok(DiagramStatus {
            id: spec.id.clone(),
            state: DiagramState::Stale,
            spec: spec_path(guide_root, &spec.id).display().to_string(),
            manifest: Some(manifest_path(guide_root, &spec.id).display().to_string()),
            svg: Some(manifest.svg),
            command,
            message: Some("spec or hash is stale".to_string()),
        });
    }
    if manifest.d2_version != D2_VERSION
        || manifest.postprocess_version != POSTPROCESS_VERSION
        || manifest.sketch != spec.sketch
        || manifest.tala_seeds != TALA_SEEDS
        || manifest.theme_digest.is_empty()
    {
        return Ok(DiagramStatus {
            id: spec.id.clone(),
            state: DiagramState::EngineMismatch,
            spec: spec_path(guide_root, &spec.id).display().to_string(),
            manifest: Some(manifest_path(guide_root, &spec.id).display().to_string()),
            svg: Some(manifest.svg),
            command,
            message: Some(format!(
                "engine {} postprocess {}",
                manifest.d2_version, manifest.postprocess_version
            )),
        });
    }
    let svg_path = safe_asset_path(guide_root, &manifest.svg)?;
    let valid_svg = std::fs::read(&svg_path)
        .map(|bytes| blake3::hash(&bytes).to_hex().to_string() == manifest.svg_sha256)
        .unwrap_or(false);
    if !valid_svg {
        return Ok(DiagramStatus {
            id: spec.id.clone(),
            state: DiagramState::Stale,
            spec: spec_path(guide_root, &spec.id).display().to_string(),
            manifest: Some(manifest_path(guide_root, &spec.id).display().to_string()),
            svg: Some(manifest.svg),
            command,
            message: Some("SVG missing or hash mismatch".to_string()),
        });
    }
    Ok(DiagramStatus {
        id: spec.id.clone(),
        state: DiagramState::Ok,
        spec: spec_path(guide_root, &spec.id).display().to_string(),
        manifest: Some(manifest_path(guide_root, &spec.id).display().to_string()),
        svg: Some(manifest.svg),
        command,
        message: None,
    })
}

pub fn safe_asset_path(guide_root: &Path, relative: &str) -> Result<PathBuf> {
    let path = Path::new(relative);
    if path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return Err(Error::Diagram(format!(
            "diagram asset path must stay inside the guide: {relative:?}"
        )));
    }
    Ok(guide_root.join(path))
}

pub fn write_manifest(guide_root: &Path, manifest: &DiagramManifest) -> Result<PathBuf> {
    let path = manifest_path(guide_root, &manifest.id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| Error::Io {
            path: parent.to_path_buf(),
            source: error,
        })?;
    }
    let text = serde_json::to_string_pretty(manifest)
        .map_err(|error| Error::Diagram(format!("manifest serialise: {error}")))?;
    std::fs::write(&path, format!("{text}\n")).map_err(|error| Error::Io {
        path: path.clone(),
        source: error,
    })?;
    Ok(path)
}

pub fn write_asset(guide_root: &Path, hash: &str, svg: &str) -> Result<PathBuf> {
    let path = guide_root
        .join("assets/generated")
        .join(format!("{hash}.svg"));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| Error::Io {
            path: parent.to_path_buf(),
            source: error,
        })?;
    }
    let tmp = path.with_extension("svg.tmp");
    std::fs::write(&tmp, svg).map_err(|error| Error::Io {
        path: tmp.clone(),
        source: error,
    })?;
    std::fs::rename(&tmp, &path).map_err(|error| Error::Io {
        path: path.clone(),
        source: error,
    })?;
    Ok(path)
}

pub fn ensure_no_inline_diagrams(markdown: &str) -> Result<()> {
    let mut fenced = false;
    for (index, line) in markdown.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            if trimmed.trim_start_matches(['`', '~']).trim() == "diagram" {
                return Err(Error::Markdown {
                    line: index + 1,
                    message: "inline diagram blocks are retired; move the JSON to diagrams/<id>.json and use ::: diagram id=\"<id>\"".to_string(),
                });
            }
            continue;
        }
        if fenced {
            continue;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> DiagramSpec {
        DiagramSpec {
            schema_version: SPEC_SCHEMA_VERSION,
            id: "pipeline".to_string(),
            kind: "flow".to_string(),
            title: "Derleme hattı".to_string(),
            caption: "Kaynak programdan amaç koda dönüşüm.".to_string(),
            alt: "Kaynak program analizden geçerek amaç koda dönüşür.".to_string(),
            source: "PD0, s. 35".to_string(),
            direction: Some("right".to_string()),
            layout: DEFAULT_LAYOUT.to_string(),
            aspect_ratio: None,
            allow_page_span: false,
            width: None,
            height: None,
            max_width: None,
            max_height: None,
            fit: None,
            grid: None,
            vars: BTreeMap::new(),
            imports: Vec::new(),
            class_styles: BTreeMap::new(),
            sketch: false,
            label_format: None,
            spacing: None,
            nodes: vec![
                Node {
                    id: "src".to_string(),
                    label: "Kaynak program".to_string(),
                    label_lines: Vec::new(),
                    group: None,
                    shape: None,
                },
                Node {
                    id: "lex".to_string(),
                    label: "Sözcüksel analiz".to_string(),
                    label_lines: Vec::new(),
                    group: None,
                    shape: None,
                },
                Node {
                    id: "code".to_string(),
                    label: "Kod üretimi".to_string(),
                    label_lines: Vec::new(),
                    group: None,
                    shape: None,
                },
            ],
            edges: vec![
                Edge {
                    from: "src".to_string(),
                    to: "lex".to_string(),
                    label: Some("karakterler".to_string()),
                    arrowhead: None,
                    line: None,
                },
                Edge {
                    from: "lex".to_string(),
                    to: "code".to_string(),
                    label: Some("tokenlar".to_string()),
                    arrowhead: None,
                    line: None,
                },
            ],
            groups: Vec::new(),
            actors: Vec::new(),
            messages: Vec::new(),
            notes: Vec::new(),
            classes: Vec::new(),
            tables: Vec::new(),
            node_meta: BTreeMap::new(),
        }
    }

    #[test]
    fn referenced_diagrams_ignore_unrelated_drafts() {
        let markdown =
            "::: diagram id=\"pipeline\" caption=\"x\"\n:::\n\n::: note\nid=other\n:::\n";
        let ids = referenced_ids(markdown);
        assert!(ids.contains("pipeline"));
        assert!(!ids.contains("other"));
    }

    #[test]
    fn validates_and_generates_deterministic_d2() {
        let spec = spec();
        assert!(validate_spec(&spec).is_ok());
        let theme = DiagramTheme::default();
        let first = d2_source(&spec, &theme).expect("d2");
        let second = d2_source(&spec, &theme).expect("d2");
        assert_eq!(first, second);
        assert!(first.contains("direction: right"));
        assert!(first.contains("n1:"));
        assert!(first.contains("karakterler"));
        assert!(first.contains("spec_sha256"));
    }

    #[test]
    fn accepts_twenty_four_nodes_and_rejects_twenty_five() {
        let mut spec = spec();
        spec.nodes = (0..24)
            .map(|index| Node {
                id: format!("n{index}"),
                label: format!("Node {index}"),
                label_lines: Vec::new(),
                group: None,
                shape: None,
            })
            .collect();
        spec.edges.clear();
        for layout in ["tala", "dagre", "elk"] {
            spec.layout = layout.to_string();
            assert!(validate_spec(&spec).is_ok(), "{layout}");
        }
        spec.layout = "tala".to_string();
        assert!(validate_spec(&spec).is_ok());
        spec.nodes.push(Node {
            id: "extra".to_string(),
            label: "Extra".to_string(),
            label_lines: Vec::new(),
            group: None,
            shape: None,
        });
        assert!(validate_spec(&spec).is_err());
    }

    #[test]
    fn rejects_too_many_nodes_and_bad_ids() {
        let mut spec = spec();
        spec.nodes = (0..25)
            .map(|index| Node {
                id: format!("n{index}"),
                label: format!("Node {index}"),
                label_lines: Vec::new(),
                group: None,
                shape: None,
            })
            .collect();
        spec.edges.clear();
        assert!(validate_spec(&spec).is_err());
        spec.nodes.truncate(1);
        spec.id = "Bad ID".to_string();
        assert!(validate_spec(&spec).is_err());
    }

    #[test]
    fn sequence_uses_sequence_shape() {
        let mut spec = spec();
        spec.kind = "sequence".to_string();
        spec.edges = vec![Edge {
            from: "src".to_string(),
            to: "lex".to_string(),
            label: Some("istek".to_string()),
            arrowhead: None,
            line: None,
        }];
        let source = d2_source(&spec, &DiagramTheme::default()).expect("sequence");

        assert!(source.contains("layout: sequence"));
        assert!(source.contains("layout.numbered: false"));
        assert!(source.contains(" -> "));
    }

    #[test]
    fn sequence_v3_uses_actors_messages_and_notes() {
        let mut spec = spec();
        spec.kind = "sequence".to_string();
        spec.nodes.clear();
        spec.edges.clear();
        spec.actors = vec![
            Actor {
                id: "client".to_string(),
                label: "Client".to_string(),
            },
            Actor {
                id: "server".to_string(),
                label: "Server".to_string(),
            },
        ];
        spec.messages = vec![Message {
            from: "client".to_string(),
            to: "server".to_string(),
            label: "SYN".to_string(),
        }];
        spec.notes = vec![SequenceNote {
            actor: "client".to_string(),
            label: "seq = x".to_string(),
        }];
        let source = d2_source(&spec, &DiagramTheme::default()).expect("sequence");

        assert!(source.contains("layout: sequence"));
        assert!(source.contains("a0: \"Client\""));
        assert!(source.contains("a0 -> a1: \"SYN\""));
        assert!(source.contains("note: \"seq = x\""));
    }

    #[test]
    fn class_v3_uses_class_shape_and_fields() {
        let mut spec = spec();
        spec.kind = "class".to_string();
        spec.nodes.clear();
        spec.edges.clear();
        spec.classes = vec![
            ClassSpec {
                id: "expr".to_string(),
                label: "Expr".to_string(),
                fields: vec!["span: Span".to_string()],
                methods: vec!["eval(): Value".to_string()],
            },
            ClassSpec {
                id: "literal".to_string(),
                label: "Literal".to_string(),
                fields: vec!["value: Value".to_string()],
                methods: Vec::new(),
            },
        ];
        spec.edges = vec![Edge {
            from: "literal".to_string(),
            to: "expr".to_string(),
            label: Some("inherits".to_string()),
            arrowhead: Some("triangle".to_string()),
            line: None,
        }];
        let source = d2_source(&spec, &DiagramTheme::default()).expect("class");

        assert!(source.contains("shape: class"));
        assert!(source.contains("\"span\": \"Span\""));
        assert!(source.contains("\"eval()\": \"Value\""));
        assert!(source.contains("c1 -> c0"));
    }

    #[test]
    fn erd_v3_uses_sql_table_and_constraints() {
        let mut spec = spec();
        spec.kind = "erd".to_string();
        spec.nodes.clear();
        spec.edges.clear();
        spec.tables = vec![
            TableSpec {
                id: "customers".to_string(),
                label: "customers".to_string(),
                columns: vec![Column {
                    name: "id".to_string(),
                    type_name: "int".to_string(),
                    constraint: Some("PK".to_string()),
                }],
            },
            TableSpec {
                id: "orders".to_string(),
                label: "orders".to_string(),
                columns: vec![Column {
                    name: "customer_id".to_string(),
                    type_name: "int".to_string(),
                    constraint: Some("FK".to_string()),
                }],
            },
        ];
        spec.edges = vec![Edge {
            from: "orders.customer_id".to_string(),
            to: "customers.id".to_string(),
            label: Some("many-to-one".to_string()),
            arrowhead: Some("cf-many".to_string()),
            line: None,
        }];
        let source = d2_source(&spec, &DiagramTheme::default()).expect("erd");

        assert!(source.contains("shape: sql-table"));
        assert!(source.contains("constraint: primary_key"));
        assert!(source.contains("t1.customer_id -> t0.id"));
        assert!(source.contains("target-arrowhead.shape: cf-many"));
    }

    #[test]
    fn postprocess_adds_accessibility_and_label_background() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><text class="text-italic fill-N2" x="1" y="1">etiket</text></svg>"#;
        let out =
            postprocess_svg(svg, "Başlık", "Açıklama", "#FAF6EC", "abc").expect("postprocess");
        assert!(out.contains("role=\"img\""));
        assert!(out.contains("aria-labelledby"));
        assert!(out.contains("<title"));
        assert!(out.contains("<desc"));
        assert!(out.contains("paint-order=\"stroke\""));
    }

    #[test]
    fn node_meta_writes_tooltip_link_and_local_icon() {
        let mut spec = spec();
        spec.node_meta.insert(
            "src".to_string(),
            NodeMeta {
                tooltip: Some("kaynak".to_string()),
                link: Some("https://example.invalid".to_string()),
                icon: Some("assets/source.svg".to_string()),
                ..NodeMeta::default()
            },
        );
        let out = d2_source(&spec, &DiagramTheme::default()).expect("d2");
        assert!(out.contains("tooltip: \"kaynak\""));
        assert!(out.contains("icon: \"assets/source.svg\""));
    }

    #[test]
    fn label_lines_are_joined_with_explicit_breaks() {
        let mut spec = spec();
        spec.nodes[0].label.clear();
        spec.nodes[0].label_lines = vec!["Haklı neden?".to_string(), "m.24".to_string()];
        let out = d2_source(&spec, &DiagramTheme::default()).expect("d2");
        assert!(out.contains("Haklı neden?\\nm.24"), "{out}");
        spec.nodes[0].label = "both".to_string();
        assert!(validate_spec(&spec).is_err());
    }

    #[test]
    fn aspect_ratio_resolves_direction_when_absent() {
        let mut spec = spec();
        spec.direction = None;
        spec.aspect_ratio = Some(0.5);
        assert!(
            d2_source(&spec, &DiagramTheme::default())
                .expect("portrait")
                .contains("direction: down")
        );
        spec.aspect_ratio = Some(2.0);
        assert!(
            d2_source(&spec, &DiagramTheme::default())
                .expect("landscape")
                .contains("direction: right")
        );
    }

    #[test]
    fn d2_classes_grid_vars_imports_and_dimensions_are_emitted() {
        let mut spec = spec();
        spec.imports = vec!["theme/base.d2".to_string()];
        spec.vars
            .insert("branch".to_string(), "#e8f5e9".to_string());
        spec.grid = Some(GridSpec {
            rows: Some(2),
            columns: Some(2),
            gap: Some(10),
        });
        spec.class_styles.insert(
            "valid".to_string(),
            ClassStyle {
                fill: Some("#e8f5e9".to_string()),
                stroke: Some("#2e7d32".to_string()),
                font_color: Some("#211E19".to_string()),
            },
        );
        spec.node_meta.insert(
            "src".to_string(),
            NodeMeta {
                class: Some("valid".to_string()),
                width: Some("120".to_string()),
                height: Some("60".to_string()),
                ..NodeMeta::default()
            },
        );
        spec.groups.push(Group {
            id: "g1".to_string(),
            label: "Worker".to_string(),
            nodes: vec!["src".to_string()],
            parent: None,
            direction: Some("down".to_string()),
            width: Some("160".to_string()),
            height: Some("120".to_string()),
        });
        spec.nodes[0].group = Some("g1".to_string());
        let out = d2_source(&spec, &DiagramTheme::default()).expect("d2");
        assert!(out.contains("...@theme/base.d2"));
        assert!(out.contains("vars: {"));
        assert!(out.contains("grid-rows: 2"));
        assert!(out.contains("classes: {"));
        assert!(out.contains("class: valid"));
        assert!(out.contains("width: 120"));
        assert!(out.contains("height: 60"));
        assert!(out.contains("width: 160"));
    }

    #[test]
    fn fit_report_rejects_a_tall_diagram_and_page_span_is_invalid() {
        let mut spec = spec();
        spec.fit = Some("width".to_string());
        let svg = r#"<svg width="100" height="400" viewBox="0 0 100 400"></svg>"#;
        let report = fit_report("tall", &spec, svg, 175.0, 250.0, 90.0).expect("fit");
        assert_eq!(report["fits_one_page"], false);
        assert_eq!(report["ok"], false);
        assert!(report["suggested_width_percent"].as_f64().is_some());
        let mut allowed = spec.clone();
        allowed.allow_page_span = true;
        let error = validate_spec(&allowed).expect_err("page span");
        assert!(error.to_string().contains("E_DIAGRAM_PAGE_SPAN"));
    }

    #[test]
    fn fit_honours_max_height_and_contain() {
        let mut spec = spec();
        spec.max_height = Some("14cm".to_string());
        spec.fit = Some("contain".to_string());
        let svg = r#"<svg width="100" height="400" viewBox="0 0 100 400"></svg>"#;
        let report = fit_report("tall", &spec, svg, 175.0, 250.0, 90.0).expect("fit");
        assert_eq!(report["max_height_mm"], 140.0);
        assert!(report["rendered_height_mm"].as_f64().unwrap() <= 140.0);
    }

    #[test]
    fn width_changes_the_geometric_page_share() {
        let spec = spec();
        let svg = r#"<svg width="100" height="100" viewBox="0 0 100 100"></svg>"#;
        let narrow = fit_report("wide", &spec, svg, 175.0, 250.0, 60.0).expect("narrow");
        let wide = fit_report("wide", &spec, svg, 175.0, 250.0, 90.0).expect("wide");
        assert!(narrow["page_share"].as_f64().unwrap() < wide["page_share"].as_f64().unwrap());
    }

    #[test]
    fn invalid_fit_and_remote_icon_are_rejected() {
        let mut spec = spec();
        spec.fit = Some("stretch".to_string());
        assert!(validate_spec(&spec).is_err());
        spec.fit = None;
        spec.node_meta.insert(
            "src".to_string(),
            NodeMeta {
                icon: Some("https://example.invalid/icon.svg".to_string()),
                ..NodeMeta::default()
            },
        );
        assert!(validate_spec(&spec).is_err());
    }

    #[test]
    fn multiline_labels_are_escaped_for_d2() {
        let mut spec = spec();
        spec.nodes[0].label = "birinci satır\nikinci satır".to_string();
        let mut out = String::new();
        graph_source(&spec, &DiagramTheme::default(), &mut out).expect("graph");
        assert!(out.contains("birinci satır\\nikinci satır"), "{out}");
    }

    #[test]
    fn dollar_signs_are_escaped_for_d2() {
        let mut spec = spec();
        spec.nodes[0].label = "değişken ${name} ve $5".to_string();
        let mut out = String::new();
        graph_source(&spec, &DiagramTheme::default(), &mut out).expect("graph");
        assert!(out.contains("\\${name}"), "{out}");
        assert!(out.contains("\\$5"), "{out}");
    }

    #[test]
    fn sketch_is_opt_in_and_changes_the_spec_hash() {
        let base = spec();
        let mut sketched = base.clone();
        sketched.sketch = true;
        assert_ne!(
            spec_hash(&base).expect("base"),
            spec_hash(&sketched).expect("sketch")
        );
        let value = serde_json::to_value(&base).expect("spec");
        assert!(
            value.get("sketch").is_none(),
            "false sketch must be omitted"
        );
    }

    #[test]
    fn group_direction_is_written_and_invalid_values_rejected() {
        let mut spec = spec();
        let node_id = spec.nodes[0].id.clone();
        spec.nodes[0].group = Some("g1".to_string());
        spec.groups.push(Group {
            id: "g1".to_string(),
            label: "Worker".to_string(),
            nodes: vec![node_id],
            direction: Some("down".to_string()),
            ..Group::default()
        });
        let mut out = String::new();
        graph_source(&spec, &DiagramTheme::default(), &mut out).expect("graph");
        assert!(out.contains("direction: down"), "{out}");
        spec.groups[0].direction = Some("diagonal".to_string());
        assert!(validate_spec(&spec).is_err());
    }

    #[test]
    fn accepts_supported_layouts_and_rejects_unknown_ones() {
        let mut value = serde_json::to_value(spec()).expect("value");
        value["engine"] = serde_json::json!("graphviz");
        assert!(spec_from_json(&value.to_string()).is_err());
        for layout in ["tala", "dagre", "elk"] {
            let mut value = serde_json::to_value(spec()).expect("value");
            value["layout"] = serde_json::json!(layout);
            assert!(spec_from_json(&value.to_string()).is_ok(), "{layout}");
        }
        let mut value = serde_json::to_value(spec()).expect("value");
        value["layout"] = serde_json::json!("unknown");
        assert!(spec_from_json(&value.to_string()).is_err());
    }

    #[test]
    fn tree_rejects_multiple_parents() {
        let mut spec = spec();
        spec.kind = "tree".to_string();
        spec.edges.push(Edge {
            from: "src".to_string(),
            to: "code".to_string(),
            label: None,
            arrowhead: None,
            line: None,
        });
        let error = validate_spec(&spec).expect_err("multi-parent tree");
        assert!(error.to_string().contains("multiple parents"), "{error}");
    }

    #[test]
    fn inline_diagram_blocks_are_rejected() {
        let error = ensure_no_inline_diagrams("```diagram\n{}\n```\n").expect_err("reject");
        assert!(error.to_string().contains("inline diagram"));
    }

    #[test]
    fn every_documented_shape_is_accepted_and_unknown_shapes_are_rejected() {
        let mut spec = spec();
        for shape in SHAPES {
            spec.nodes[0].shape = Some((*shape).to_string());
            assert!(validate_spec(&spec).is_ok(), "{shape}");
        }
        spec.nodes[0].shape = Some("timeline".to_string());
        let error = validate_spec(&spec).expect_err("unknown shape");
        assert!(error.to_string().contains("unsupported node shape"));
    }

    #[test]
    fn stored_data_is_emitted_with_its_canonical_d2_name() {
        let mut spec = spec();
        spec.nodes[0].shape = Some("stored_data".to_string());
        let source = d2_source(&spec, &DiagramTheme::default()).expect("d2");
        assert!(source.contains("shape: stored-data"), "{source}");
        assert!(!source.contains("shape: stored_data"), "{source}");
    }

    #[test]
    fn nested_groups_emit_nested_containers_and_qualified_edges() {
        let mut spec = spec();
        spec.groups = vec![
            Group {
                id: "outer".to_string(),
                label: "Outer".to_string(),
                ..Group::default()
            },
            Group {
                id: "inner".to_string(),
                label: "Inner".to_string(),
                nodes: vec!["src".to_string()],
                parent: Some("outer".to_string()),
                direction: Some("down".to_string()),
                ..Group::default()
            },
        ];
        spec.nodes[0].group = Some("inner".to_string());
        let source = d2_source(&spec, &DiagramTheme::default()).expect("d2");

        let outer = source.find("g0: \"Outer\" {").expect("outer container");
        let inner = source.find("g1: \"Inner\" {").expect("inner container");
        assert!(outer < inner, "{source}");
        assert!(source[inner..].contains("direction: down"), "{source}");
        assert!(source.contains("g0.g1.n0 -> n1"), "{source}");
    }

    #[test]
    fn nested_group_depth_and_cycles_are_rejected() {
        let mut spec = spec();
        let mut groups = Vec::new();
        for index in 0..=MAX_GROUP_DEPTH {
            groups.push(Group {
                id: format!("g{index}"),
                label: format!("G{index}"),
                parent: (index > 0).then(|| format!("g{}", index - 1)),
                ..Group::default()
            });
        }
        spec.groups = groups;
        let error = validate_spec(&spec).expect_err("too deep");
        assert!(error.to_string().contains("nesting"), "{error}");

        spec.groups = vec![
            Group {
                id: "a".to_string(),
                label: "A".to_string(),
                parent: Some("b".to_string()),
                ..Group::default()
            },
            Group {
                id: "b".to_string(),
                label: "B".to_string(),
                parent: Some("a".to_string()),
                ..Group::default()
            },
        ];
        let error = validate_spec(&spec).expect_err("cycle");
        assert!(error.to_string().contains("cycle"), "{error}");
    }

    #[test]
    fn group_direction_requires_tala() {
        let mut spec = spec();
        spec.layout = "dagre".to_string();
        spec.groups = vec![Group {
            id: "g1".to_string(),
            label: "Worker".to_string(),
            direction: Some("down".to_string()),
            ..Group::default()
        }];
        let error = validate_spec(&spec).expect_err("direction needs TALA");
        assert!(error.to_string().contains("TALA"), "{error}");
    }

    #[test]
    fn label_format_markdown_and_math_emit_block_strings() {
        let mut spec = spec();
        spec.label_format = Some("markdown".to_string());
        spec.nodes[0].label = "**Bold**".to_string();
        let source = d2_source(&spec, &DiagramTheme::default()).expect("markdown");
        assert!(source.contains("|md"), "{source}");
        assert!(source.contains("  **Bold**"), "{source}");

        spec.label_format = Some("math".to_string());
        spec.nodes[0].label = "x^2 + y^2".to_string();
        let source = d2_source(&spec, &DiagramTheme::default()).expect("math");
        assert!(source.contains("|latex"), "{source}");
        assert!(source.contains("  x^2 + y^2"), "{source}");
    }

    #[test]
    fn label_format_rejects_invalid_values() {
        let mut spec = spec();
        spec.label_format = Some("html".to_string());
        assert!(validate_spec(&spec).is_err());
    }

    #[test]
    fn label_format_grows_the_block_delimiter_for_pipe_lines() {
        let mut spec = spec();
        spec.label_format = Some("markdown".to_string());
        spec.nodes[0].label = "first\n| second\n|| third".to_string();
        let source = d2_source(&spec, &DiagramTheme::default()).expect("markdown");
        assert!(source.contains("|||md"), "{source}");
        assert!(source.contains("  | second"), "{source}");
        assert!(source.contains("  || third"), "{source}");
    }

    #[test]
    fn block_label_content_is_not_mistaken_for_a_forbidden_directive() {
        let mut spec = spec();
        spec.label_format = Some("markdown".to_string());
        spec.nodes[0].label = "steps: one\nlayers: two".to_string();
        let source = d2_source(&spec, &DiagramTheme::default()).expect("markdown");
        assert!(source.contains("steps: one"), "{source}");
    }

    #[test]
    fn spacing_is_validated_against_the_selected_layout() {
        let mut spec = spec();
        spec.spacing = Some(Spacing {
            pad: Some(40),
            ..Spacing::default()
        });
        assert!(validate_spec(&spec).is_ok());

        spec.spacing = Some(Spacing {
            dagre_nodesep: Some(80),
            ..Spacing::default()
        });
        assert!(validate_spec(&spec).is_err(), "dagre knob under TALA");
        spec.layout = "dagre".to_string();
        assert!(validate_spec(&spec).is_ok());

        spec.layout = "elk".to_string();
        spec.spacing = Some(Spacing {
            elk_node_between_layers: Some(90),
            ..Spacing::default()
        });
        assert!(validate_spec(&spec).is_ok());

        spec.spacing = Some(Spacing {
            pad: Some(10_000),
            ..Spacing::default()
        });
        assert!(validate_spec(&spec).is_err());
    }
}
