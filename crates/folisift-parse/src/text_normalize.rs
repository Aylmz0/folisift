//! Font-program-aware source text normalization.
//!
//! PUA characters are meaningless without the embedded font program that gave
//! them their glyph. This module therefore keys reviewed mappings by the raw
//! character code and the SHA-256 digest of the embedded font program. Base font
//! names are deliberately not part of the lookup.

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

/// Version of the normalization pipeline. Cache, inventory and layout artifacts
/// carry this value and are stale when it changes.
pub const TEXT_NORMALIZATION_VERSION: u32 = 1;
/// Version of the reviewed font-code mapping corpus below.
pub const FONT_MAPPING_CORPUS_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphIdentity {
    pub char_code: u32,
    pub unicode: u32,
    pub font_program_hash: Option<String>,
    pub font_resource: Option<String>,
    pub has_to_unicode: bool,
    /// True when the source content stream itself carried this character code
    /// for the glyph. Reviewed code mappings are only applied when it is set;
    /// otherwise the program identity is still reported but the code is
    /// PDFium's unverified view.
    pub code_verified: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mapping {
    Unicode(&'static str),
    Ambiguous,
}

#[derive(Debug, Clone, Copy)]
struct MappingEntry {
    font_program_hash: &'static str,
    char_code: u32,
    unicode: u32,
    mapping: Mapping,
}

// Reviewed against the embedded OpenSymbol programs and their glyph outlines in
// the v6 production snapshot. The pd1 U+F06C program is intentionally ambiguous:
// its outline evidence does not identify one safe Unicode replacement.
const REVIEWED_MAPPINGS: &[MappingEntry] = &[
    MappingEntry {
        font_program_hash: "b0df84b60e113778006ff5c5e5f0afee56d8902481019a57bbe5105cdd17bb37",
        char_code: 0x03,
        unicode: 0xF06C,
        mapping: Mapping::Unicode("λ"),
    },
    MappingEntry {
        font_program_hash: "36a4fc2ba70716fdccf810bd72c07030866532fef33e1918081968654c92a3eb",
        char_code: 0x04,
        unicode: 0xF06C,
        mapping: Mapping::Ambiguous,
    },
    MappingEntry {
        font_program_hash: "72d5284ea14c62b82c04fccc7a84184b0af9bd7eb70d4afbe60203655e73d1f7",
        char_code: 0x03,
        unicode: 0xF0DE,
        mapping: Mapping::Unicode("⇒"),
    },
    MappingEntry {
        font_program_hash: "f0fdfa81bfbfd5da71fee1a210972ca29caf6812b4309d5deeff528521972611",
        char_code: 0x01,
        unicode: 0xF0C8,
        mapping: Mapping::Unicode("∪"),
    },
    MappingEntry {
        font_program_hash: "435232d13c30c3d7e9bb38b7d075a95542e90d3cab6e90f42136f2ff4566fcbd",
        char_code: 0x01,
        unicode: 0xF044,
        mapping: Mapping::Unicode("Δ"),
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontCodeResolution {
    Mapped,
    Ambiguous,
    Unknown,
    Uncorrelated,
}

impl FontCodeResolution {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mapped => "mapped",
            Self::Ambiguous => "ambiguous",
            Self::Unknown => "unknown",
            Self::Uncorrelated => "uncorrelated",
        }
    }
}

pub fn is_pua(character: char) -> bool {
    matches!(character as u32, 0xE000..=0xF8FF | 0xF0000..=0xFFFFD | 0x100000..=0x10FFFD)
}

/// Only tab, LF and CR are accepted control whitespace. NUL, the remaining C0
/// controls and all C1 controls stay visible as diagnostics/markers.
pub fn is_allowed_control(character: char) -> bool {
    matches!(character, '\t' | '\n' | '\r')
}

pub fn is_unwanted_control(character: char) -> bool {
    character.is_control() && !is_allowed_control(character)
}

pub fn mapping_for(
    font_program_hash: Option<&str>,
    char_code: u32,
    unicode: u32,
) -> (FontCodeResolution, Option<&'static str>) {
    let Some(hash) = font_program_hash else {
        return (FontCodeResolution::Uncorrelated, None);
    };
    // The mapping key is the embedded program plus the source character code
    // (see the v6 remediation contract). PDFium's PUA Unicode value is only
    // supporting evidence; the same code in one program is one glyph.
    let Some(entry) = REVIEWED_MAPPINGS
        .iter()
        .filter(|entry| entry.font_program_hash == hash && entry.char_code == char_code)
        .min_by_key(|entry| u32::from(entry.unicode != unicode))
    else {
        return (FontCodeResolution::Unknown, None);
    };
    match entry.mapping {
        Mapping::Unicode(replacement) => (FontCodeResolution::Mapped, Some(replacement)),
        Mapping::Ambiguous => (FontCodeResolution::Ambiguous, None),
    }
}

/// Replace a suspicious character with a visible, auditable marker.
pub fn suspicious_marker(character: char, font_program_hash: Option<&str>) -> String {
    let kind = if is_pua(character) { "PUA" } else { "CONTROL" };
    let hash = font_program_hash.unwrap_or("unresolved");
    format!("[{kind} U+{:04X}; font-program={hash}]", character as u32)
}

/// Normalize one text fragment before projection or block flattening.
///
/// `identity_for` receives the scalar index, an optional raw character-code hint
/// and the observed Unicode scalar. It must return an identity only when the
/// occurrence has been correlated by geometry and source character code; a base
/// font name is never sufficient.
pub fn normalize_text_with(
    text: &str,
    char_codes: Option<&[u32]>,
    mut identity_for: impl FnMut(usize, Option<u32>, u32) -> Option<GlyphIdentity>,
) -> String {
    let scalar_count = text.chars().count();
    let aligned_codes = char_codes.filter(|codes| codes.len() == scalar_count);
    let mut out = String::with_capacity(text.len());
    for (index, character) in text.chars().enumerate() {
        if !is_pua(character) && !is_unwanted_control(character) {
            out.push(character);
            continue;
        }
        let code_hint = aligned_codes.and_then(|codes| codes.get(index).copied());
        let identity = identity_for(index, code_hint, character as u32);
        let hash = identity
            .as_ref()
            .and_then(|identity| identity.font_program_hash.as_deref());
        let raw_code = identity
            .as_ref()
            .map_or(code_hint.unwrap_or(0), |identity| identity.char_code);
        if is_pua(character)
            && identity
                .as_ref()
                .is_none_or(|identity| identity.code_verified)
            && let (FontCodeResolution::Mapped, Some(replacement)) =
                mapping_for(hash, raw_code, character as u32)
        {
            out.push_str(replacement);
        } else {
            out.push_str(&suspicious_marker(character, hash));
        }
    }
    // NFKC is deliberately a second pass. It never participates in font-code
    // identity or mapping decisions.
    out.nfkc().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAMBDA_HASH: &str = "b0df84b60e113778006ff5c5e5f0afee56d8902481019a57bbe5105cdd17bb37";
    const AMBIGUOUS_HASH: &str = "36a4fc2ba70716fdccf810bd72c07030866532fef33e1918081968654c92a3eb";

    fn identity(hash: &str, unicode: u32, code: u32) -> GlyphIdentity {
        GlyphIdentity {
            char_code: code,
            unicode,
            font_program_hash: Some(hash.to_string()),
            font_resource: Some("F5".to_string()),
            has_to_unicode: true,
            code_verified: true,
        }
    }

    #[test]
    fn same_pua_and_code_use_different_font_program_outcomes() {
        let mapped = normalize_text_with("\u{f06c}", Some(&[3]), |_, _, _| {
            Some(identity(LAMBDA_HASH, 0xF06C, 3))
        });
        assert_eq!(mapped, "λ");

        let ambiguous = normalize_text_with("\u{f06c}", Some(&[4]), |_, _, _| {
            Some(identity(AMBIGUOUS_HASH, 0xF06C, 4))
        });
        assert_eq!(
            ambiguous,
            format!("[PUA U+F06C; font-program={AMBIGUOUS_HASH}]")
        );
    }

    #[test]
    fn reviewed_v6_mappings_use_raw_codes_and_exact_hashes() {
        let cases = [
            (
                "72d5284ea14c62b82c04fccc7a84184b0af9bd7eb70d4afbe60203655e73d1f7",
                3,
                0xF0DE,
                "⇒",
            ),
            (
                "f0fdfa81bfbfd5da71fee1a210972ca29caf6812b4309d5deeff528521972611",
                1,
                0xF0C8,
                "∪",
            ),
            (
                "435232d13c30c3d7e9bb38b7d075a95542e90d3cab6e90f42136f2ff4566fcbd",
                1,
                0xF044,
                "Δ",
            ),
        ];
        for (hash, code, unicode, expected) in cases {
            let text = char::from_u32(unicode).unwrap().to_string();
            let normalized = normalize_text_with(&text, Some(&[code]), move |_, _, _| {
                Some(identity(hash, unicode, code))
            });
            assert_eq!(normalized, expected);
        }
    }

    #[test]
    fn mapping_key_is_program_and_code_not_pdfium_unicode() {
        // PDFium's PUA scalar is evidence only: code 3 in the reviewed lambda
        // program is the lambda glyph whatever PUA value accompanies it.
        let text = normalize_text_with("\u{f0ae}", Some(&[3]), |_, _, _| {
            Some(identity(LAMBDA_HASH, 0xF0AE, 3))
        });
        assert_eq!(text, "λ");
    }

    #[test]
    fn unverified_code_keeps_program_marker_instead_of_applying_mapping() {
        let mut unverified = identity(LAMBDA_HASH, 0xF06C, 3);
        unverified.code_verified = false;
        let text = normalize_text_with("\u{f06c}", Some(&[3]), |_, _, _| Some(unverified.clone()));
        assert_eq!(text, format!("[PUA U+F06C; font-program={LAMBDA_HASH}]"));
    }

    #[test]
    fn unknown_and_uncorrelated_codes_remain_visible() {
        let unknown = normalize_text_with("\u{f0ae}", Some(&[1]), |_, _, _| {
            Some(identity("different-program", 0xF0AE, 1))
        });
        assert_eq!(unknown, "[PUA U+F0AE; font-program=different-program]");
        let uncorrelated = normalize_text_with("\u{f0ae}", Some(&[1]), |_, _, _| None);
        assert_eq!(uncorrelated, "[PUA U+F0AE; font-program=unresolved]");
    }

    #[test]
    fn controls_keep_only_allowed_whitespace_and_nfkc_is_second() {
        let normalized = normalize_text_with("A\t\n\r\u{0000}\u{0085}①", None, |_, _, _| None);
        assert_eq!(
            normalized,
            "A\t\n\r[CONTROL U+0000; font-program=unresolved][CONTROL U+0085; font-program=unresolved]1"
        );
    }

    #[test]
    fn turkish_text_is_unchanged_by_the_second_pass() {
        let text = "Işık, ışığın, İstanbul ve çğıöşü";
        assert_eq!(normalize_text_with(text, None, |_, _, _| None), text);
    }
}
