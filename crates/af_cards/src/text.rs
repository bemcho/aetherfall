pub fn words(text: &str) -> u32 {
    text.split_whitespace()
        .filter(|token| token.chars().any(char::is_alphanumeric))
        .count() as u32
}

fn abbreviated(text: &str, abbreviations: &[String]) -> bool {
    abbreviations.iter().any(|a| {
        text.strip_suffix(a)
            .is_some_and(|prefix| !prefix.ends_with(char::is_alphanumeric))
    })
}

pub fn first_sentence<'a>(text: &'a str, abbreviations: &[String]) -> &'a str {
    let text = text.trim();
    for (i, stop) in text.match_indices(['.', '?', '!']) {
        let end = i + stop.len();
        let rest = text[end..].trim_start_matches(['"', '\'', '”', '’', '»', '›', ')', ']', '}']);
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            continue;
        }
        if stop == "." && abbreviated(&text[..end], abbreviations) {
            continue;
        }
        return &text[..text.len() - rest.len()];
    }
    text
}

pub fn sentences<'a>(mut text: &'a str, abbreviations: &[String]) -> Vec<&'a str> {
    let mut result = Vec::new();
    text = text.trim();
    while !text.is_empty() {
        let sentence = first_sentence(text, abbreviations);
        result.push(sentence);
        text = text[sentence.len()..].trim_start();
    }
    result
}
