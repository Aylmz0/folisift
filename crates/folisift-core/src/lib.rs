//! Core domain model, configuration validation and workspace path safety.
//!
//! This crate deliberately has no dependency on the CLI, MCP, PDF parser or
//! renderer. Those layers call into these types.

pub mod artifact_lock;
pub mod cards;
pub mod claims;
pub mod config;
pub mod date;
pub mod diagnostic;
pub mod error;
pub mod gates;
pub mod genre;
pub mod guide_plan;
pub mod intent;
pub mod paths;
pub mod scaffold;
pub mod structures;
pub mod version;

pub use artifact_lock::{ArtifactLock, ArtifactLocks, atomic_write, sync_directory};
pub use config::{
    AuditPolicy, Guide, GuideConfig, GuideMetrics, GuideSummary, SUPPORTED_SCHEMA_VERSIONS,
    StyleProfile, guide_metrics, list_guides,
};
pub use diagnostic::{Diagnostic, ErrorCode};
pub use error::{Error, Result};
pub use paths::{Workspace, validate_slug};
pub use scaffold::{ScaffoldOptions, scaffold};
pub use version::{BUILD, MCP_TOOL_SCHEMA_VERSION, VERSION, VersionInfo};
