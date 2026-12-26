//! Invisible-character and text-watermark sanitization.
//!
//! Covers three classes of hidden tracking payloads:
//! 1. Zero-width / invisible Unicode (ZWSP, ZWNJ, ZWJ, BOM, word-joiner, etc.)
//!    used to fingerprint copy-pasted text.
//! 2. "Variation selector" steganography (U+FE00..U+FE0F, U+E0100..U+E01EF)
//!    which some tools use to smuggle hidden bytes inside emoji.
//! 5. Homoglyph normalization for a small set of commonly-abused lookalikes
//!    (Cyrillic/Greek letters that render identically to Latin ones), so
//!    invisible substitution-based watermarking can't hide inside normal text.

/// Returns true if `c` is an invisible/zero-width character used for
/// tracking or steganographic watermarking rather than legitimate text.
pub fn is_invisible_tracker(c: char) -> bool {
    matches!(
        c as u32,
        0x200B..=0x200F   // ZWSP, ZWNJ, ZWJ, LRM, RLM
        | 0x202A..=0x202E // directional embedding/override controls
        | 0x2060..=0x2064 // word joiner, invisible +/=/x separators
        | 0x2066..=0x2069 // isolate controls
        | 0xFEFF          // BOM / zero-width no-break space
        | 0x00AD          // soft hyphen
        | 0xFE00..=0xFE0F // variation selectors (emoji-smuggling range)
        | 0xE0100..=0xE01EF // variation selectors supplement (used in
                             // documented Unicode steganography attacks)
        | 0x180E          // Mongolian vowel separator
    )
}

/// Non-breaking / unusual space characters that visually pass as a normal
/// space but are commonly inserted as a watermark or copy-fingerprint.
/// These are normalized to a regular space rather than deleted, so line
/// structure and word spacing survive.
fn is_disguised_space(c: char) -> bool {
    matches!(
        c as u32,
        0x00A0  // no-break space
        | 0x2000
            ..=0x200A // en quad .. hair space
        | 0x202F // narrow no-break space
        | 0x205F // medium mathematical space
        | 0x3000 // ideographic space
    )
}

/// A small, deliberately conservative table of homoglyphs: characters from
/// other scripts that are visually indistinguishable from ASCII letters and
/// are sometimes substituted into text as an invisible-to-the-eye watermark
/// (e.g. swapping a Latin 'a' for a Cyrillic 'а'). Only exact 1:1 lookalikes
/// are included to avoid mangling legitimate non-Latin text.
fn homoglyph_to_ascii(c: char) -> Option<char> {
    Some(match c {
        '\u{0430}' => 'a', // Cyrillic а
        '\u{0435}' => 'e', // Cyrillic е
        '\u{043E}' => 'o', // Cyrillic о
        '\u{0440}' => 'p', // Cyrillic р
        '\u{0441}' => 'c', // Cyrillic с
        '\u{0445}' => 'x', // Cyrillic х
        '\u{0455}' => 's', // Cyrillic ѕ
        '\u{0456}' => 'i', // Cyrillic і
        '\u{0458}' => 'j', // Cyrillic ј
        '\u{04BB}' => 'h', // Cyrillic һ
        '\u{0501}' => 'd', // Cyrillic ԁ
        '\u{0475}' => 'v', // Cyrillic ѵ
        '\u{0410}' => 'A',
        '\u{0412}' => 'B',
        '\u{0415}' => 'E',
        '\u{041A}' => 'K',
        '\u{041C}' => 'M',
        '\u{041D}' => 'H',
        '\u{041E}' => 'O',
        '\u{0420}' => 'P',
        '\u{0421}' => 'C',
        '\u{0422}' => 'T',
        '\u{0425}' => 'X',
        '\u{0391}' => 'A', // Greek Alpha
        '\u{0392}' => 'B', // Greek Beta
        '\u{0395}' => 'E', // Greek Epsilon
        '\u{0396}' => 'Z', // Greek Zeta
        '\u{0397}' => 'H', // Greek Eta
        '\u{0399}' => 'I', // Greek Iota
        '\u{039A}' => 'K', // Greek Kappa
        '\u{039C}' => 'M', // Greek Mu
        '\u{039D}' => 'N', // Greek Nu
        '\u{039F}' => 'O', // Greek Omicron
        '\u{03A1}' => 'P', // Greek Rho
        '\u{03A4}' => 'T', // Greek Tau
        '\u{03A5}' => 'Y', // Greek Upsilon
        '\u{03A7}' => 'X', // Greek Chi
        _ => return None,
    })
}

pub struct TextScrubReport {
    pub invisible_removed: usize,
    pub spaces_normalized: usize,
    pub homoglyphs_normalized: usize,
}

/// Strips invisible tracking characters, normalizes disguised whitespace,
/// and (optionally) folds known homoglyphs back to plain ASCII.
pub fn scrub_text(input: &str, normalize_homoglyphs: bool) -> (String, TextScrubReport) {
    let mut out = String::with_capacity(input.len());
    let mut invisible_removed = 0usize;
    let mut spaces_normalized = 0usize;
    let mut homoglyphs_normalized = 0usize;

    for c in input.chars() {
        if is_invisible_tracker(c) {
            invisible_removed += 1;
            continue;
        }
        if is_disguised_space(c) {
            spaces_normalized += 1;
            out.push(' ');
            continue;
        }
        if normalize_homoglyphs {
            if let Some(ascii) = homoglyph_to_ascii(c) {
                homoglyphs_normalized += 1;
                out.push(ascii);
                continue;
            }
        }
        out.push(c);
    }

    (
        out,
        TextScrubReport {
            invisible_removed,
            spaces_normalized,
            homoglyphs_normalized,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_zero_width_space() {
        let input = "hello\u{200B}world";
        let (out, report) = scrub_text(input, false);
        assert_eq!(out, "helloworld");
        assert_eq!(report.invisible_removed, 1);
    }

    #[test]
    fn normalizes_nbsp_to_space() {
        let input = "hello\u{00A0}world";
        let (out, report) = scrub_text(input, false);
        assert_eq!(out, "hello world");
        assert_eq!(report.spaces_normalized, 1);
    }

    #[test]
    fn folds_cyrillic_homoglyph() {
        // "\u{0430}pple" -- Cyrillic а + pple, visually "apple"
        let input = "\u{0430}pple";
        let (out, report) = scrub_text(input, true);
        assert_eq!(out, "apple");
        assert_eq!(report.homoglyphs_normalized, 1);
    }

    #[test]
    fn leaves_normal_text_untouched() {
        let input = "The quick brown fox jumps over the lazy dog.";
        let (out, report) = scrub_text(input, true);
        assert_eq!(out, input);
        assert_eq!(report.invisible_removed, 0);
        assert_eq!(report.spaces_normalized, 0);
        assert_eq!(report.homoglyphs_normalized, 0);
    }
}
