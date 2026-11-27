//! Typed build-gate reports shared by CLI and MCP.

use serde::Serialize;

use folisift_parse::layout::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GateStatus {
    Pass,
    Fail,
    Blocked,
    NotRun,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GateIssue {
    pub code: String,
    pub severity: Severity,
    pub page: Option<usize>,
    pub path: Option<String>,
    pub bbox: Option<Rect>,
    pub report_ref: Option<String>,
    pub message: String,
}

impl GateIssue {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            severity: Severity::Error,
            page: None,
            path: None,
            bbox: None,
            report_ref: None,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GateResult {
    pub name: String,
    pub status: GateStatus,
    pub blocked_by: Option<String>,
    pub reason: Option<String>,
    pub issues: Vec<GateIssue>,
    pub report_ref: Option<String>,
}

impl GateResult {
    pub fn pass(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            status: GateStatus::Pass,
            blocked_by: None,
            reason: None,
            issues: Vec::new(),
            report_ref: None,
        }
    }

    pub fn fail(name: impl Into<String>, issues: Vec<GateIssue>) -> Self {
        Self {
            name: name.into(),
            status: GateStatus::Fail,
            blocked_by: None,
            reason: None,
            issues,
            report_ref: None,
        }
    }

    pub fn blocked(name: impl Into<String>, blocked_by: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            status: GateStatus::Blocked,
            blocked_by: Some(blocked_by.into()),
            reason: None,
            issues: Vec::new(),
            report_ref: None,
        }
    }

    pub fn not_run(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            status: GateStatus::NotRun,
            blocked_by: None,
            reason: None,
            issues: Vec::new(),
            report_ref: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GateReport {
    pub passed: bool,
    pub draft_path: Option<String>,
    pub gates: Vec<GateResult>,
}

impl GateReport {
    pub fn new() -> Self {
        Self {
            passed: false,
            draft_path: None,
            gates: Vec::new(),
        }
    }

    pub fn push(&mut self, result: GateResult) {
        self.gates.push(result);
    }

    pub fn finish(mut self, passed: bool, draft_path: Option<String>) -> Self {
        self.passed = passed;
        self.draft_path = draft_path;
        self
    }

    pub fn complete_missing(&mut self) {
        for name in [
            "grammar",
            "content-pua",
            "rendered-artifact",
            "page-budget",
            "config",
            "inventory",
            "visual",
            "coverage",
        ] {
            if !self.gates.iter().any(|gate| gate.name == name) {
                self.push(GateResult::not_run(name));
            }
        }
    }

    pub fn block(&mut self, names: &[&str], blocked_by: &str) {
        for name in names {
            if !self.gates.iter().any(|gate| gate.name == *name) {
                self.push(GateResult::blocked(*name, blocked_by));
            }
        }
    }

    pub fn failures(&self) -> Vec<&GateResult> {
        self.gates
            .iter()
            .filter(|gate| gate.status == GateStatus::Fail)
            .collect()
    }
}

impl Default for GateReport {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_completion_preserves_blocked_gates() {
        let mut report = GateReport::new();
        report.push(GateResult::blocked("visual", "inventory"));
        report.complete_missing();
        assert_eq!(report.gates.len(), 8);
        assert_eq!(report.gates[0].status, GateStatus::Blocked);
        assert!(
            report
                .gates
                .iter()
                .any(|gate| gate.status == GateStatus::NotRun)
        );
    }

    #[test]
    fn report_distinguishes_fail_blocked_and_not_run() {
        let mut report = GateReport::new();
        report.push(GateResult::pass("grammar"));
        report.push(GateResult::fail(
            "coverage",
            vec![GateIssue::new("COVERAGE_MISSING", "one section is missing")],
        ));
        report.push(GateResult::blocked("visual", "inventory"));
        report.push(GateResult::not_run("page-budget"));
        let report = report.finish(false, Some("output/demo_draft.pdf".to_string()));
        assert!(!report.passed);
        assert_eq!(report.failures().len(), 1);
        assert_eq!(report.gates[2].status, GateStatus::Blocked);
        assert_eq!(report.gates[3].status, GateStatus::NotRun);
    }
}
