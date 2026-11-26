//! Machine-readable diagnostics for host integrations.
//!
//! The engine still returns human-readable errors; this module maps them to a
//! stable code and bounded JSON envelope so a host can branch without parsing
//! prose. Unknown messages are preserved, never guessed as success.

use serde::Serialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    PageBudget,
    Underfilled,
    Overflow,
    Structure,
    Coverage,
    Markdown,
    MarkdownPua,
    Visual,
    Diagram,
    ChapterSplit,
    TableWidths,
    DiagramWidth,
    DiagramPageSpan,
    Io,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Diagnostic {
    pub code: ErrorCode,
    pub message: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
    pub codepoint: Option<u32>,
    pub page: Option<usize>,
    pub block_id: Option<String>,
    pub directive_stack: Vec<String>,
    pub details: Value,
    pub suggestions: Vec<String>,
}

impl Diagnostic {
    pub fn from_message(message: &str) -> Self {
        let lower = message.to_lowercase();
        let code = if lower.contains("e_markdown_pua") {
            ErrorCode::MarkdownPua
        } else if lower.contains("e_table_widths") || lower.contains("widths must sum") {
            ErrorCode::TableWidths
        } else if lower.contains("e_diagram_width") || lower.contains("diagram width") {
            ErrorCode::DiagramWidth
        } else if lower.contains("e_diagram_page_span") {
            ErrorCode::DiagramPageSpan
        } else if lower.contains("underfilled") {
            ErrorCode::Underfilled
        } else if lower.contains("page count")
            || lower.contains("target pages")
            || lower.contains("page range")
        {
            ErrorCode::PageBudget
        } else if lower.contains("coverage gate failed")
            || lower.contains("missing") && lower.contains("heading")
        {
            ErrorCode::Coverage
        } else if lower.contains("structure") && lower.contains("failed") {
            ErrorCode::Structure
        } else if lower.contains("e_markdown")
            || lower.contains("markdown")
            || lower.contains("directive")
        {
            ErrorCode::Markdown
        } else if lower.contains("diagram") {
            ErrorCode::Diagram
        } else if lower.contains("visual audit") {
            ErrorCode::Visual
        } else if lower.contains("chapter") && lower.contains("split") {
            ErrorCode::ChapterSplit
        } else if lower.contains("outside")
            || lower.contains("overflow")
            || lower.contains("lines above")
        {
            ErrorCode::Overflow
        } else if lower.contains("i/o error") || lower.contains("no such file") {
            ErrorCode::Io
        } else {
            ErrorCode::Unknown
        };
        let line = message
            .split("line ")
            .nth(1)
            .and_then(|value| {
                value
                    .split(|character: char| !character.is_ascii_digit())
                    .next()
            })
            .and_then(|value| value.parse().ok());
        let column = message
            .split("column ")
            .nth(1)
            .and_then(|value| {
                value
                    .split(|character: char| !character.is_ascii_digit())
                    .next()
            })
            .and_then(|value| value.parse().ok());
        let codepoint = message
            .split("U+")
            .nth(1)
            .and_then(|value| {
                value
                    .split(|character: char| !character.is_ascii_hexdigit())
                    .next()
            })
            .and_then(|value| u32::from_str_radix(value, 16).ok());
        let page = message
            .split("pages: [")
            .nth(1)
            .and_then(|value| {
                value
                    .split(|character: char| !character.is_ascii_digit())
                    .next()
            })
            .and_then(|value| value.parse().ok())
            .or_else(|| {
                message
                    .split("page ")
                    .nth(1)
                    .and_then(|value| {
                        value
                            .split(|character: char| !character.is_ascii_digit())
                            .next()
                    })
                    .and_then(|value| value.parse().ok())
            });
        let suggestions = match code {
            ErrorCode::Underfilled => {
                vec!["move a figure/table or cut the largest section".to_string()]
            }
            ErrorCode::Coverage => {
                vec!["add the missing section or update the reviewed manifest".to_string()]
            }
            ErrorCode::TableWidths => vec!["make the widths list sum to 100%".to_string()],
            ErrorCode::Structure => {
                vec!["use the heading level declared by the structure pack".to_string()]
            }
            ErrorCode::PageBudget => vec!["run `folisift budget --guide <slug>`".to_string()],
            ErrorCode::MarkdownPua => vec![
                "replace the PUA/control character with reviewed Unicode text or remove it"
                    .to_string(),
                "tab, LF and CR are the only allowed control whitespace".to_string(),
            ],
            _ => Vec::new(),
        };
        Self {
            code,
            message: message.to_string(),
            line,
            column,
            codepoint,
            page,
            block_id: None,
            directive_stack: Vec::new(),
            details: codepoint.map_or_else(
                || json!({}),
                |codepoint| json!({ "codepoint": codepoint, "codepoint_hex": format!("U+{codepoint:04X}") }),
            ),
            suggestions,
        }
    }

    /// Targeted guide lint for private-use and unwanted control characters.
    /// Tab, LF and CR are allowed; every diagnostic carries a 1-based line and
    /// column plus the exact Unicode scalar.
    pub fn lint_pua_and_controls(text: &str) -> Vec<Diagnostic> {
        let mut diagnostics = Vec::new();
        let mut line = 1usize;
        let mut column = 1usize;
        for character in text.chars() {
            let codepoint = character as u32;
            let private_use = matches!(
                codepoint,
                0xE000..=0xF8FF | 0xF0000..=0xFFFFD | 0x100000..=0x10FFFD
            );
            let unwanted_control =
                character.is_control() && !matches!(character, '\t' | '\n' | '\r');
            if private_use || unwanted_control {
                let kind = if private_use { "PUA" } else { "control" };
                diagnostics.push(Diagnostic::from_message(&format!(
                    "E_MARKDOWN_PUA at line {line}, column {column}: U+{codepoint:04X} {kind} character is not allowed"
                )));
            }
            if character == '\n' {
                line += 1;
                column = 1;
            } else {
                column += 1;
            }
        }
        diagnostics
    }

    pub fn envelope(&self) -> Value {
        json!({
            "ok": false,
            "code": self.code,
            "diagnostic": self,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_widths_map_to_a_stable_code_and_suggestion() {
        let diagnostic = Diagnostic::from_message(
            "E_TABLE_WIDTHS: table widths (2 columns) sum to 62%, expected 100%",
        );
        assert_eq!(diagnostic.code, ErrorCode::TableWidths);
        assert!(diagnostic.suggestions[0].contains("100%"));
        assert_eq!(diagnostic.envelope()["ok"], false);
    }

    #[test]
    fn markdown_errors_map_to_markdown_with_a_line() {
        let diagnostic =
            Diagnostic::from_message("E_MARKDOWN at line 196: diagram \"x\" has no built asset");
        assert_eq!(diagnostic.code, ErrorCode::Markdown);
        assert_eq!(diagnostic.line, Some(196));
    }

    #[test]
    fn pua_and_control_lint_reports_exact_positions() {
        let diagnostics = Diagnostic::lint_pua_and_controls("A\t\n\r\u{0000}\u{0085}\u{f0ae}");
        assert_eq!(diagnostics.len(), 3);
        assert_eq!(diagnostics[0].code, ErrorCode::MarkdownPua);
        assert_eq!(diagnostics[0].line, Some(2));
        assert_eq!(diagnostics[0].column, Some(2));
        assert_eq!(diagnostics[0].codepoint, Some(0));
        assert_eq!(diagnostics[1].codepoint, Some(0x85));
        assert_eq!(diagnostics[2].codepoint, Some(0xF0AE));
        assert_eq!(diagnostics[2].line, Some(2));
        assert_eq!(diagnostics[2].column, Some(4));
        assert!(Diagnostic::lint_pua_and_controls("tab\tline\nreturn\r").is_empty());
    }

    #[test]
    fn pua_message_maps_to_stable_code_and_details() {
        let diagnostic = Diagnostic::from_message(
            "E_MARKDOWN_PUA at line 7, column 12: U+F0AE PUA character is not allowed",
        );
        assert_eq!(diagnostic.code, ErrorCode::MarkdownPua);
        assert_eq!(diagnostic.line, Some(7));
        assert_eq!(diagnostic.column, Some(12));
        assert_eq!(diagnostic.codepoint, Some(0xF0AE));
        assert_eq!(diagnostic.details["codepoint_hex"], "U+F0AE");
    }

    #[test]
    fn underfilled_pages_and_lines_are_extracted() {
        let diagnostic = Diagnostic::from_message("underfilled body pages: [17] on line 42");
        assert_eq!(diagnostic.code, ErrorCode::Underfilled);
        assert_eq!(diagnostic.page, Some(17));
        assert_eq!(diagnostic.line, Some(42));
        assert!(!diagnostic.suggestions.is_empty());
    }
}
