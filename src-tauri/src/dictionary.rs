//! The person's own names and terms, so they come out spelled their way.
//!
//! A term is used in three places: as a hint to cloud speech-to-text, as a rule for the
//! cleanup model, and as a direct fix on the transcript. The direct fix needs no model,
//! so it also works in local mode with cleanup switched off.

use crate::store::Term;

/// Whisper reads only the last couple of hundred tokens of its prompt.
const HINT_CHARS: usize = 600;

/// Splits "hash trust, hashtrusts" into the spellings to look for.
pub fn heard_as(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in text.split([',', ';', '\n']) {
        let part = part.split_whitespace().collect::<Vec<_>>().join(" ");
        if !part.is_empty() && !out.iter().any(|o| same(o, &part)) {
            out.push(part);
        }
    }
    out
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Checks a new term against the ones already saved and tidies it.
pub fn new_term(existing: &[Term], word: &str, heard: &str) -> Result<(String, Vec<String>), String> {
    let word = word.split_whitespace().collect::<Vec<_>>().join(" ");
    if word.is_empty() {
        return Err("A term needs a word.".into());
    }
    if word.chars().count() > 80 {
        return Err("That is too long for one term.".into());
    }
    if existing.iter().any(|t| same(&t.word, &word)) {
        return Err(format!("{word} is already in the dictionary."));
    }
    // A spelling that is the word itself adds nothing.
    let heard: Vec<String> = heard_as(heard).into_iter().filter(|h| !same(h, &word)).collect();
    Ok((word, heard))
}

/// A word whose capitals carry meaning beyond a leading one, such as "GitHub" or "iPhone".
/// Only these are re-cased wherever they appear: a plain name like "Will" is also an
/// ordinary word, and capitalising every "will" would be wrong.
fn has_own_casing(word: &str) -> bool {
    word.chars().skip(1).any(|c| c.is_uppercase())
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

/// If `pattern` starts at `at` in `text`, ignoring case, returns where the match ends.
/// A space in the pattern matches any run of spaces or hyphens, and the match must
/// start and end on a word boundary.
fn match_at(text: &[char], at: usize, pattern: &[char]) -> Option<usize> {
    if at > 0 && is_word_char(text[at - 1]) {
        return None;
    }
    let mut i = at;
    for &p in pattern {
        if p == ' ' {
            let start = i;
            while i < text.len() && (text[i].is_whitespace() || text[i] == '-') {
                i += 1;
            }
            if i == start {
                return None;
            }
        } else {
            let c = *text.get(i)?;
            if !c.to_lowercase().eq(p.to_lowercase()) {
                return None;
            }
            i += 1;
        }
    }
    if i < text.len() && is_word_char(text[i]) {
        return None;
    }
    Some(i)
}

/// Replaces every "sounds like" spelling with its term, and restores the casing of
/// terms like "GitHub". Longer spellings win over shorter ones that start the same way.
pub fn apply(text: &str, terms: &[Term]) -> String {
    let mut rules: Vec<(Vec<char>, &str)> = Vec::new();
    for term in terms {
        for heard in &term.heard_as {
            rules.push((heard.chars().collect(), &term.word));
        }
        if has_own_casing(&term.word) {
            rules.push((term.word.chars().collect(), &term.word));
        }
    }
    if rules.is_empty() {
        return text.to_string();
    }
    rules.sort_by_key(|(pattern, _)| std::cmp::Reverse(pattern.len()));

    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    'scan: while i < chars.len() {
        for (pattern, word) in &rules {
            if let Some(end) = match_at(&chars, i, pattern) {
                out.push_str(word);
                i = end;
                continue 'scan;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// The hint for cloud speech-to-text: the terms as a short list, newest first so the
/// ones most likely to matter survive the length limit.
pub fn speech_hint(terms: &[Term]) -> String {
    let mut out = String::new();
    for term in terms.iter().rev() {
        let extra = if out.is_empty() { 0 } else { 2 };
        if out.chars().count() + extra + term.word.chars().count() > HINT_CHARS {
            break;
        }
        if extra > 0 {
            out.push_str(", ");
        }
        out.push_str(&term.word);
    }
    out
}

/// What the cleanup model is told about the terms. Empty when there are none.
pub fn cleanup_block(terms: &[Term]) -> String {
    if terms.is_empty() {
        return String::new();
    }
    let list: Vec<String> = terms
        .iter()
        .map(|t| {
            if t.heard_as.is_empty() {
                format!("- {}", t.word)
            } else {
                format!("- {} (may be heard as: {})", t.word, t.heard_as.join(", "))
            }
        })
        .collect();
    format!(
        "\n\nThe speaker's own names and terms. When the transcript has a word or phrase that sounds like one of these, write it exactly as spelled here. Do not add them where the speaker did not say them:\n{}",
        list.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(word: &str, heard: &[&str]) -> Term {
        Term {
            id: word.into(),
            word: word.into(),
            heard_as: heard.iter().map(|h| h.to_string()).collect(),
            created_at: 0,
        }
    }

    #[test]
    fn a_sounds_like_spelling_becomes_the_term() {
        let terms = [term("Hashtrust", &["hash trust", "hashtrusts"])];
        assert_eq!(apply("I work at Hash Trust now.", &terms), "I work at Hashtrust now.");
        assert_eq!(apply("hash-trust and HASHTRUSTS", &terms), "Hashtrust and Hashtrust");
    }

    #[test]
    fn only_whole_words_are_replaced() {
        let terms = [term("Saoirse", &["seersha", "sir sha"])];
        assert_eq!(apply("seershas met seersha", &terms), "seershas met Saoirse");
        assert_eq!(apply("sir shah, sir sha.", &terms), "sir shah, Saoirse.");
        assert_eq!(apply("seersha's desk", &terms), "Saoirse's desk");
    }

    #[test]
    fn the_longer_spelling_wins() {
        let terms = [term("Tauri", &["tory"]), term("Tauri app", &["tory app"])];
        assert_eq!(apply("the tory app and tory", &terms), "the Tauri app and Tauri");
    }

    #[test]
    fn mixed_case_terms_are_recased_but_plain_names_are_left_alone() {
        let terms = [term("GitHub", &[]), term("iPhone", &[]), term("Will", &[])];
        assert_eq!(apply("push to github from my iphone, I will", &terms), "push to GitHub from my iPhone, I will");
        assert!(has_own_casing("GPT-4o") && !has_own_casing("Parakeet") && !has_own_casing("ollama"));
    }

    #[test]
    fn text_with_other_alphabets_passes_through() {
        let terms = [term("Zürich", &["zurich"])];
        assert_eq!(apply("नमस्ते from ZURICH", &terms), "नमस्ते from Zürich");
        assert_eq!(apply("", &terms), "");
        assert_eq!(apply("unchanged", &[]), "unchanged");
    }

    #[test]
    fn a_new_term_is_tidied_and_checked() {
        let existing = [term("Hashtrust", &[])];
        assert!(new_term(&existing, "  ", "").is_err());
        assert!(new_term(&existing, "hashtrust", "").is_err());
        assert!(new_term(&existing, &"x".repeat(81), "").is_err());
        let (word, heard) = new_term(&existing, " Ada  Lovelace ", "ada loveless, Ada  Loveless; ada lovelace").unwrap();
        assert_eq!(word, "Ada Lovelace");
        assert_eq!(heard, ["ada loveless"]);
    }

    #[test]
    fn the_speech_hint_keeps_the_newest_terms_within_the_limit() {
        assert_eq!(speech_hint(&[]), "");
        assert_eq!(speech_hint(&[term("Hashtrust", &[]), term("Parakeet", &[])]), "Parakeet, Hashtrust");
        let many: Vec<Term> = (0..200).map(|n| term(&format!("Term{n:03}"), &[])).collect();
        let hint = speech_hint(&many);
        assert!(hint.chars().count() <= HINT_CHARS);
        assert!(hint.starts_with("Term199, Term198") && !hint.contains("Term000"));
    }

    #[test]
    fn the_cleanup_model_is_told_the_terms() {
        assert_eq!(cleanup_block(&[]), "");
        let block = cleanup_block(&[term("Hashtrust", &["hash trust"]), term("Parakeet", &[])]);
        assert!(block.ends_with("- Hashtrust (may be heard as: hash trust)\n- Parakeet"));
    }
}
