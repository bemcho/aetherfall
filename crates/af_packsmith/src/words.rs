pub fn contains_term(text: &str, term: &str) -> bool {
    let text_words = tokens(text);
    let term_words = tokens(term);
    if term_words.is_empty() || text_words.len() < term_words.len() {
        return false;
    }

    let plural = format!("{}s", term_words.last().unwrap());
    let plural_es = format!("{}es", term_words.last().unwrap());
    for start in 0..=text_words.len() - term_words.len() {
        let candidate = &text_words[start..start + term_words.len()];
        if candidate == term_words.as_slice() {
            return true;
        }
        if candidate[..candidate.len() - 1] == term_words[..term_words.len() - 1]
            && (candidate.last() == Some(&plural) || candidate.last() == Some(&plural_es))
        {
            return true;
        }
    }
    false
}

fn tokens(text: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut token = String::new();
    for character in text.chars() {
        if character.is_alphanumeric() {
            token.extend(character.to_lowercase());
        } else if !token.is_empty() {
            result.push(std::mem::take(&mut token));
        }
    }
    if !token.is_empty() {
        result.push(token);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::contains_term;

    #[test]
    fn terms_match_whole_words_with_a_plural() {
        assert!(contains_term("Two cyclones turn.", "cyclone"));
        assert!(contains_term("The boxes are stacked.", "box"));
        assert!(!contains_term("A cyclonic flow.", "cyclone"));
        assert!(!contains_term("Boxers compete.", "box"));
        assert!(contains_term("The Jet Streams moved.", "jet stream"));
    }

    #[test]
    fn terms_match_case_insensitively_and_respect_possessive_boundaries() {
        assert!(contains_term("AETHER's edge", "aether"));
        assert!(contains_term("The box's lid", "box"));
        assert!(contains_term("The boxes' lids", "box"));
        assert!(contains_term("The Link guides it.", "the link"));
        assert!(!contains_term("linked results", "the link"));
        assert!(!contains_term("The boxer's glove", "box"));
    }
}
