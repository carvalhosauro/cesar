//! Text helpers shared by search and storage.

/// Lowercase without accents, for matching ("Música" → "musica"). Decomposed input
/// (letter + combining accent) folds the same as composed, and common Latin letters
/// without a decomposition (ß, ł, ø, æ, œ, đ) map to their plain spelling.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            '\u{300}'..='\u{36f}' => {} // combining diacritical marks
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' | 'ą' | 'ā' | 'ă' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' | 'ę' | 'ě' | 'ē' => out.push('e'),
            'í' | 'ì' | 'î' | 'ï' | 'ī' | 'ı' => out.push('i'),
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'ő' | 'ō' | 'ø' => out.push('o'),
            'ú' | 'ù' | 'û' | 'ü' | 'ű' | 'ů' | 'ū' => out.push('u'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'ñ' | 'ń' | 'ň' => out.push('n'),
            'ś' | 'š' | 'ş' => out.push('s'),
            'ź' | 'ż' | 'ž' => out.push('z'),
            'ý' | 'ÿ' => out.push('y'),
            'ł' => out.push('l'),
            'đ' | 'ď' => out.push('d'),
            'ř' => out.push('r'),
            'ť' => out.push('t'),
            'ğ' => out.push('g'),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod fold_tests {
    use super::fold;

    #[test]
    fn decomposed_accents_fold_like_composed() {
        assert_eq!(fold("A\u{301}gil"), "agil");
        assert_eq!(fold("Ágil"), fold("A\u{301}gil"));
    }

    #[test]
    fn letters_beyond_portuguese_fold() {
        assert_eq!(fold("Łódź"), "lodz");
        assert_eq!(fold("Straße"), "strasse");
        assert_eq!(fold("Søren Æble"), "soren aeble");
        assert_eq!(fold("Šárka Œuvre"), "sarka oeuvre");
    }
}
