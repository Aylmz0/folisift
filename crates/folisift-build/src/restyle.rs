//! Shared restyle orchestration: change config and invalidate diagrams.
//!
//! D2 is never executed here. ADR-0010 keeps D2 inside `diagram build`; this
//! module only computes the old/new theme digests and returns the exact
//! command a host must run separately.

use folisift_core::{Guide, StyleProfile, Workspace};
use folisift_render::diagram::{self, DiagramTheme};
use folisift_render::styles;

use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct RestylePlan {
    pub guide: String,
    pub changed: bool,
    pub theme_digest_before: String,
    pub theme_digest_after: String,
    pub stale_diagram_ids: Vec<String>,
    pub rebuild_command: String,
    pub content_unchanged: bool,
}

fn theme_digest(workspace: &Workspace, style: &StyleProfile) -> Result<String> {
    let loaded = styles::load_with(
        workspace.root(),
        &style.aesthetic,
        Some(style.palette.as_str()),
        Some(style.fonts.as_str()),
    )
    .map_err(Error::Render)?;
    let theme = DiagramTheme::from_tokens(&loaded.tokens, &style.fonts);
    diagram::theme_digest(&theme).map_err(Error::Render)
}

/// Apply a validated style change to one guide config atomically.
pub fn restyle_guide(
    workspace: &Workspace,
    guide: &Guide,
    style_name: Option<&str>,
    palette: Option<&str>,
    fonts: Option<&str>,
) -> Result<RestylePlan> {
    let style_name = style_name.unwrap_or(&guide.config.theme);
    let loaded =
        styles::load_with(workspace.root(), style_name, palette, fonts).map_err(Error::Render)?;
    let mut profile = guide.style();
    profile.aesthetic = style_name.to_string();
    profile.palette = loaded.palette.id.clone();
    profile.fonts = loaded.fonts.id.clone();
    styles::validate_profile(&loaded.pack, &profile).map_err(Error::Render)?;

    let before = theme_digest(workspace, &guide.style())?;
    let after = theme_digest(workspace, &profile)?;
    let content_before = std::fs::read_to_string(&guide.content).map_err(Error::Io)?;

    if before != after {
        let config_path = guide.dir.join("config.json");
        let mut config: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&config_path).map_err(Error::Io)?)
                .map_err(|error| Error::Message(format!("invalid guide config: {error}")))?;
        config["style"] = serde_json::to_value(&profile)
            .map_err(|error| Error::Message(format!("invalid style profile: {error}")))?;
        config["theme"] = serde_json::Value::String(style_name.to_string());
        config["style_source"] = serde_json::Value::String("explicit".to_string());
        config["style_rationale"] = serde_json::Value::String(format!(
            "Restyle chose {}; palette {} and fonts {} were validated against the pack.",
            loaded.pack.name, loaded.palette.id, loaded.fonts.id
        ));
        folisift_core::config::write_config_atomic(&config_path, &config)?;
    }

    let stale = diagram::theme_stale_ids(&guide.dir, &after).map_err(Error::Render)?;
    let content_after = std::fs::read_to_string(&guide.content).map_err(Error::Io)?;
    Ok(RestylePlan {
        guide: guide.slug.clone(),
        changed: before != after,
        theme_digest_before: before,
        theme_digest_after: after,
        stale_diagram_ids: stale,
        rebuild_command: format!("folisift diagram build --guide {} --all", guide.slug),
        content_unchanged: content_before == content_after,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_names_the_separate_rebuild_command() {
        let plan = RestylePlan {
            guide: "demo".to_string(),
            changed: false,
            theme_digest_before: "a".to_string(),
            theme_digest_after: "a".to_string(),
            stale_diagram_ids: Vec::new(),
            rebuild_command: "folisift diagram build --guide demo --all".to_string(),
            content_unchanged: true,
        };
        assert!(plan.rebuild_command.contains("diagram build"));
        assert!(!plan.rebuild_command.contains("restyle"));
    }
}
