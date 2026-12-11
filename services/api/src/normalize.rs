use std::collections::HashSet;
use unicode_normalization::UnicodeNormalization;

const EDITION_MARKERS: &[&str] = &[
    "official",
    "colored",
    "full color",
    "color",
    "digital",
    "digital colored",
    "webtoon",
    "uncensored",
    "raw",
    "scan",
];

fn strip_edition_brackets(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    loop {
        let trimmed = s.trim_end();
        let (open, close) = if trimmed.ends_with(')') {
            ('(', ')')
        } else if trimmed.ends_with(']') {
            ('[', ']')
        } else {
            break;
        };
        let Some(idx) = trimmed.rfind(open) else {
            break;
        };
        let inner = trimmed[idx + 1..trimmed.len() - close.len_utf8()]
            .trim()
            .to_lowercase();
        if EDITION_MARKERS.iter().any(|m| inner.contains(m)) {
            let prefix = trimmed[..idx].trim_end();
            if prefix.is_empty() {
                break;
            }
            s = prefix.to_string();
        } else {
            break;
        }
    }
    s
}

/// Deterministic title/author normalization aligned with `msync-core` & `mihon-sync`.
pub fn normalize_text(raw: &str) -> String {
    let nfkc: String = raw.nfkc().collect();
    let stripped = strip_edition_brackets(&nfkc);
    let mut out = String::with_capacity(stripped.len());
    let mut last_was_space = true;
    for ch in stripped.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            last_was_space = false;
        } else if !last_was_space {
            out.push(' ');
            last_was_space = true;
        }
    }
    out.trim().to_string()
}

/// Computes trigram Jaccard similarity in `[0.0, 1.0]` (same principle as PostgreSQL `pg_trgm`).
pub fn trigram_similarity(a: &str, b: &str) -> f64 {
    let na = normalize_text(a);
    let nb = normalize_text(b);
    if na.is_empty() || nb.is_empty() {
        return 0.0;
    }
    if na == nb {
        return 1.0;
    }
    let ta = trigrams(&na);
    let tb = trigrams(&nb);
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let intersection = ta.intersection(&tb).count() as f64;
    let union = ta.union(&tb).count() as f64;
    if union == 0.0 {
        0.0
    } else {
        intersection / union
    }
}

fn trigrams(s: &str) -> HashSet<String> {
    let padded = format!("  {} ", s);
    let chars: Vec<char> = padded.chars().collect();
    let mut set = HashSet::new();
    if chars.len() < 3 {
        return set;
    }
    for win in chars.windows(3) {
        set.insert(win.iter().collect());
    }
    set
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_punctuation_nfkc_and_edition_suffixes() {
        assert_eq!(
            normalize_text("Solo Leveling: Arise!"),
            "solo leveling arise"
        );
        assert_eq!(normalize_text("  One-Piece  "), "one piece");
        assert_eq!(
            normalize_text("Ｓｏｌｏ Leveling (Official) [Full Color]"),
            "solo leveling"
        );
        // Non-edition parentheses stay intact
        assert_eq!(
            normalize_text("Hunter x Hunter (2011)"),
            "hunter x hunter 2011"
        );
    }

    #[test]
    fn trigram_similarity_matches_near_duplicates_and_rejects_unrelated() {
        let near = trigram_similarity("Solo Leveling", "Solo Leveling (Official)");
        assert_eq!(near, 1.0);

        let exact = trigram_similarity("Berserk", "BERSERK!");
        assert_eq!(exact, 1.0);

        let unrelated = trigram_similarity("One Piece", "Vagabond");
        assert!(
            unrelated < 0.25,
            "expected unrelated < 0.25, got {unrelated}"
        );
    }
}
