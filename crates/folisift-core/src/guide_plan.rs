//! Serializable, derived guide plan DTO.
//!
//! The plan is a snapshot of source evidence and structure decisions. Guide
//! frontmatter remains authoritative for scope and coverage; a stale plan is
//! advisory and never overwrites host content.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceScopeMode {
    Declaration,
    PageCitations,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SectionPlacement {
    Guide,
    PlanOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeadingConfidence {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanHeadingEvidence {
    Heading,
    Inline,
    TableCell,
    Layout,
    Toc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRange {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRef {
    pub source: String,
    pub page: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedHeading {
    pub number: Option<String>,
    pub title: String,
    pub page: usize,
    pub level: u8,
    pub evidence: PlanHeadingEvidence,
    pub block_id: Option<String>,
    pub confidence: HeadingConfidence,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceUnit {
    pub source: String,
    pub pages: PageRange,
    pub headings: Vec<PlannedHeading>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanSection {
    pub id: String,
    pub title: String,
    pub level: u8,
    pub placement: SectionPlacement,
    pub source: Option<String>,
    pub source_page_refs: Vec<PageRef>,
    pub required_by: Option<String>,
    pub todo_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TodoItem {
    pub id: String,
    pub section_id: String,
    pub source: Option<String>,
    pub page: Option<usize>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuidePlan {
    pub schema_version: u32,
    pub guide: String,
    pub structure: String,
    pub inventory_digest: String,
    pub content_digest: String,
    pub config_digest: String,
    pub source_scope: Option<String>,
    pub source_scope_mode: Option<SourceScopeMode>,
    pub sources: Vec<SourceUnit>,
    pub sections: Vec<PlanSection>,
    pub todos: Vec<TodoItem>,
}

impl GuidePlan {
    pub const SCHEMA_VERSION: u32 = 1;

    pub fn read(path: &std::path::Path) -> crate::Result<Self> {
        let text =
            std::fs::read_to_string(path).map_err(|source| crate::error::io(path, source))?;
        let plan: Self = serde_json::from_str(&text).map_err(|source| crate::Error::Json {
            path: path.to_path_buf(),
            source,
        })?;
        if plan.schema_version != Self::SCHEMA_VERSION {
            return Err(crate::Error::Config {
                path: path.to_path_buf(),
                message: format!("unsupported guide plan schema {}", plan.schema_version),
            });
        }
        Ok(plan)
    }

    pub fn write(&self, path: &std::path::Path) -> crate::Result<()> {
        super::config::write_config_atomic(
            path,
            &serde_json::to_value(self).map_err(|source| crate::Error::Json {
                path: path.to_path_buf(),
                source,
            })?,
        )
    }

    pub fn stale(&self, inventory_digest: &str, content_digest: &str, config_digest: &str) -> bool {
        self.inventory_digest != inventory_digest
            || self.content_digest != content_digest
            || self.config_digest != config_digest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> GuidePlan {
        GuidePlan {
            schema_version: GuidePlan::SCHEMA_VERSION,
            guide: "demo".to_string(),
            structure: "a-g".to_string(),
            inventory_digest: "i".to_string(),
            content_digest: "c".to_string(),
            config_digest: "g".to_string(),
            source_scope: None,
            source_scope_mode: Some(SourceScopeMode::Declaration),
            sources: Vec::new(),
            sections: Vec::new(),
            todos: Vec::new(),
        }
    }

    #[test]
    fn plan_roundtrips_and_detects_staleness() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("guide-plan.json");
        let plan = fixture();
        plan.write(&path).expect("write");
        let loaded = GuidePlan::read(&path).expect("read");
        assert_eq!(loaded, plan);
        assert!(!loaded.stale("i", "c", "g"));
        assert!(loaded.stale("changed", "c", "g"));
    }
}
