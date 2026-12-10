use std::collections::HashSet;

/// Deterministic title/author normalization matching `mihon-sync`'s `CanonicalMetadataMapper`.
pub fn normalize_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut last_was_space = true;
    for ch in raw.chars() {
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
    fn normalizes_punctuation_and_casing() {
        assert_eq!(
            normalize_text("Solo Leveling: Arise!"),
            "solo leveling arise"
        );
        assert_eq!(normalize_text("  One-Piece  "), "one piece");
    }

    #[test]
    fn trigram_similarity_matches_near_duplicates_and_rejects_unrelated() {
        let near = trigram_similarity("Solo Leveling", "Solo Leveling (Official)");
        assert!(near > 0.55, "expected near similarity > 0.55, got {near}");

        let exact = trigram_similarity("Berserk", "BERSERK!");
        assert_eq!(exact, 1.0);

        let unrelated = trigram_similarity("One Piece", "Vagabond");
        assert!(
            unrelated < 0.25,
            "expected unrelated < 0.25, got {unrelated}"
        );
    }
}
