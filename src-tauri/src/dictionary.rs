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

/// One character with case differences removed. Lowercasing alone leaves the Greek
/// final sigma apart from the ordinary one, so that is folded too.
fn fold(c: char) -> impl Iterator<Item = char> {
    c.to_lowercase().map(|l| if l == 'ς' { 'σ' } else { l })
}

fn same(a: &str, b: &str) -> bool {
    a.chars().flat_map(fold).eq(b.chars().flat_map(fold))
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
    // Each spelling can lead to one term only, or the second would never be used.
    for other in existing {
        if other.heard_as.iter().any(|h| same(h, &word)) {
            return Err(format!("{word} is already a \"sounds like\" spelling of {}.", other.word));
        }
        if let Some(taken) = heard.iter().find(|h| same(h, &other.word) || other.heard_as.iter().any(|o| same(o, h))) {
            return Err(format!("\"{taken}\" already leads to {}.", other.word));
        }
    }
    Ok((word, heard))
}

/// A word whose capitals carry meaning beyond a leading one, such as "GitHub" or "iPhone".
/// Only these are re-cased wherever they appear: a plain name like "Will" is also an
/// ordinary word, and capitalising every "will" would be wrong.
fn has_own_casing(word: &str) -> bool {
    word.chars().skip(1).any(|c| c.is_uppercase())
}

/// Part of a word: anything that is not a space or punctuation. Asking only for
/// letters and digits would leave out the vowel signs and accents that many scripts
/// write as separate characters, and a match could then end in the middle of a word.
fn is_word_char(c: char) -> bool {
    let punctuation = c.is_ascii_punctuation()
        || matches!(c,
            '\u{00A1}'..='\u{00BF}'   // ¡ « » ¿ and similar
            | '\u{2010}'..='\u{205E}' // dashes, curly quotes, ellipsis
            | '\u{3000}'..='\u{303F}' // CJK punctuation
            | '\u{FF01}'..='\u{FF0F}' // full-width ! to /
            | '\u{FF1A}'..='\u{FF20}' // full-width : to @
            | '\u{FF3B}'..='\u{FF40}' // full-width [ to `
            | '\u{FF5B}'..='\u{FF65}' // full-width { to the half-width middle dot
            | '\u{0964}' | '\u{0965}' // danda
            | '\u{060C}' | '\u{061B}' | '\u{061F}' // Arabic comma, semicolon, question mark
        );
    !c.is_whitespace() && !c.is_control() && !punctuation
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
            if !fold(c).eq(fold(p)) {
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

/// How much of the cleanup prompt the terms may take, so a large dictionary cannot
/// push a request past what the model accepts.
const CLEANUP_CHARS: usize = 4000;

/// What the cleanup model is told about the terms. Empty when there are none. When
/// they do not all fit, the newest are kept, each one whole. The direct fix in `apply`
/// still covers every term.
pub fn cleanup_block(terms: &[Term]) -> String {
    let mut list: Vec<String> = Vec::new();
    let mut used = 0;
    for t in terms.iter().rev() {
        let line = if t.heard_as.is_empty() {
            format!("- {}", t.word)
        } else {
            format!("- {} (may be heard as: {})", t.word, t.heard_as.join(", "))
        };
        used += line.chars().count() + 1;
        if used > CLEANUP_CHARS {
            break;
        }
        list.push(line);
    }
    if list.is_empty() {
        return String::new();
    }
    list.reverse();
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
    fn a_spelling_can_lead_to_one_term_only() {
        let existing = [term("Hashtrust", &["hash trust"])];
        assert!(new_term(&existing, "Hashtag", "Hash Trust").unwrap_err().contains("already leads to Hashtrust"));
        assert!(new_term(&existing, "Trust", "hashtrust").unwrap_err().contains("already leads to Hashtrust"));
        assert!(new_term(&existing, "hash trust", "").unwrap_err().contains("spelling of Hashtrust"));
        assert!(new_term(&existing, "Hashtag", "hash tag").is_ok());
    }

    #[test]
    fn a_match_never_ends_inside_a_word_with_combining_marks() {
        // "कि" is क followed by a vowel sign, which is not a letter on its own.
        let terms = [term("K", &["क"]), term("Cafe", &["cafe"])];
        assert_eq!(apply("कि", &terms), "कि");
        assert_eq!(apply("क।", &terms), "K।");
        // "café" written as e plus a combining accent.
        assert_eq!(apply("cafe\u{301} cafe", &terms), "cafe\u{301} Cafe");
        assert_eq!(apply("“cafe”…", &terms), "“Cafe”…");
        assert_eq!(apply("cafe：cafe｝", &terms), "Cafe：Cafe｝");
    }

    #[test]
    fn greek_final_sigma_matches_whatever_the_case() {
        let terms = [term("Odysseus", &["ΟΔΥΣΣΕΥΣ"])];
        assert_eq!(apply("ο οδυσσευς ήρθε", &terms), "ο Odysseus ήρθε");
    }

    #[test]
    fn a_large_dictionary_is_capped_for_the_cleanup_model() {
        let many: Vec<Term> = (0..2000).map(|n| term(&format!("Term{n:04}"), &["some other spelling"])).collect();
        let block = cleanup_block(&many);
        assert!(block.chars().count() < CLEANUP_CHARS + 400);
        assert!(block.ends_with("- Term1999 (may be heard as: some other spelling)") && !block.contains("Term0000"));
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
