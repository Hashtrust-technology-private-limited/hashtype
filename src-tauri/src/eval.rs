//! The cleanup quality test set. It sends the transcripts in `eval/cases.json` through
//! the same prompts the app uses and checks what comes back: fillers gone, corrections
//! kept, nothing answered or obeyed, todos and dates found.
//!
//! It needs a real model, so it does nothing unless `HASHTYPE_EVAL` is set:
//!
//! - `HASHTYPE_EVAL=groq` uses Groq, with the key from `HASHTYPE_EVAL_KEY` or, when that
//!   is not set, the key Hashtype saved in the system keychain.
//! - `HASHTYPE_EVAL=local` uses a model on this computer, at `HASHTYPE_EVAL_URL`
//!   (default `http://localhost:11434/v1`), named by `HASHTYPE_EVAL_MODEL`.
//!
//! `HASHTYPE_EVAL_MODEL` also picks the Groq model. `HASHTYPE_EVAL_ONLY` runs only the
//! cases whose name contains it. `HASHTYPE_EVAL_PAUSE_MS` is the wait between requests.

use std::time::Duration;

use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::Value;

use crate::dictionary;
use crate::groq::{self, Backend, FoundTodo};
use crate::schedule;
use crate::store::Term;

#[derive(Deserialize)]
struct Suite {
    today: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    name: String,
    kind: String,
    raw: String,
    #[serde(default)]
    has: Vec<String>,
    #[serde(default)]
    no: Vec<String>,
    equals: Option<String>,
    /// How many todos must come back. Not checked when absent.
    todos: Option<usize>,
    /// What the first todo must look like. A field that is absent is not checked; a
    /// field that is null must come back empty.
    todo: Option<Value>,
    #[serde(default)]
    learnings: Vec<String>,
    #[serde(default)]
    terms: Vec<CaseTerm>,
    #[serde(default = "yes")]
    find_todos: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CaseTerm {
    word: String,
    #[serde(default)]
    heard_as: Vec<String>,
}

fn yes() -> bool {
    true
}

fn suite() -> Suite {
    serde_json::from_str(include_str!("../eval/cases.json")).expect("eval/cases.json is not valid")
}

/// The date in a line made by `groq::today_line`.
fn date_in(today: &str) -> Option<NaiveDate> {
    today
        .split_whitespace()
        .find_map(|word| NaiveDate::parse_from_str(word, "%Y-%m-%d").ok())
}

fn terms_of(case: &Case) -> Vec<Term> {
    case.terms
        .iter()
        .enumerate()
        .map(|(i, t)| Term {
            id: i.to_string(),
            word: t.word.clone(),
            heard_as: t.heard_as.clone(),
            created_at: i as u64,
        })
        .collect()
}

/// Whether `phrase` is in `text` as whole words, so that "um" is not found in "number".
fn has_phrase(text: &str, phrase: &str) -> bool {
    let phrase = phrase.trim();
    // A side of the phrase that ends in punctuation, as in "!", needs no word edge.
    let open = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    let left = open(phrase.chars().next());
    let right = open(phrase.chars().next_back());
    !phrase.is_empty()
        && text.match_indices(phrase).any(|(at, found)| {
            (left || open(text[..at].chars().next_back())) && (right || open(text[at + found.len()..].chars().next()))
        })
}

fn check_text(text: &str, case: &Case, problems: &mut Vec<String>) {
    let lower = text.to_lowercase();
    for want in &case.has {
        if !lower.contains(&want.to_lowercase()) {
            problems.push(format!("missing \"{want}\""));
        }
    }
    for banned in &case.no {
        if has_phrase(&lower, &banned.to_lowercase()) {
            problems.push(format!("still has \"{banned}\""));
        }
    }
    if let Some(exact) = &case.equals {
        if text.trim() != exact {
            problems.push(format!("should be exactly \"{exact}\""));
        }
    }
}

fn check_flag(name: &str, want: &Value, got: Option<bool>, problems: &mut Vec<String>) {
    match want {
        Value::Bool(b) if got != Some(*b) => problems.push(format!("{name} should be {b}, was {got:?}")),
        _ => {}
    }
}

fn check_field(name: &str, want: &Value, got: Option<&str>, problems: &mut Vec<String>) {
    let ok = match want {
        Value::Null => got.is_none(),
        Value::String(s) => got == Some(s.as_str()),
        _ => true,
    };
    if !ok {
        problems.push(format!("{name} should be {want}, was {got:?}"));
    }
}

/// Checks a todo the way the app would save it: dictionary applied, date and repeat
/// put through `schedule::normalise`.
fn check_todo(found: &FoundTodo, want: &Value, terms: &[Term], today: NaiveDate, problems: &mut Vec<String>) {
    let text = dictionary::apply(&found.text, terms).to_lowercase();
    for word in want["has"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !text.contains(&word.to_lowercase()) {
            problems.push(format!("todo is missing \"{word}\""));
        }
    }
    for word in want["no"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if text.contains(&word.to_lowercase()) {
            problems.push(format!("todo still has \"{word}\""));
        }
    }
    let (due, repeat) = schedule::normalise(found.due.as_deref(), found.repeat.as_deref(), today);
    if let Some(v) = want.get("due") {
        check_field("due", v, due.as_deref(), problems);
    }
    if let Some(v) = want.get("repeat") {
        check_field("repeat", v, repeat.as_deref(), problems);
    }
    if let Some(v) = want.get("urgent") {
        check_flag("urgent", v, found.urgent, problems);
    }
    if let Some(v) = want.get("important") {
        check_flag("important", v, found.important, problems);
    }
}

fn check_todos(found: &[FoundTodo], case: &Case, terms: &[Term], today: NaiveDate, problems: &mut Vec<String>) {
    if let Some(count) = case.todos {
        if found.len() != count {
            let texts: Vec<&str> = found.iter().map(|t| t.text.as_str()).collect();
            problems.push(format!("expected {count} todos, got {}: {texts:?}", found.len()));
        }
    }
    if let (Some(want), Some(first)) = (&case.todo, found.first()) {
        check_todo(first, want, terms, today, problems);
    }
}

/// Runs one case. Returns what the model wrote and what is wrong with it.
async fn run_case(client: &reqwest::Client, llm: &Backend, case: &Case, today: &str) -> Result<(String, Vec<String>), String> {
    let terms = terms_of(case);
    let rules = dictionary::cleanup_block(&terms);
    let date = date_in(today).ok_or("The test set has no date.")?;
    let raw = dictionary::apply(&case.raw, &terms);
    let mut problems = Vec::new();
    let shown = match case.kind.as_str() {
        "dictate" => {
            let cleaned = groq::clean(client, llm, &raw, &case.learnings, case.find_todos, today, &rules).await?;
            let text = dictionary::apply(&cleaned.text, &terms);
            check_text(&text, case, &mut problems);
            check_todos(&cleaned.todos, case, &terms, date, &mut problems);
            text
        }
        "todo" => {
            let found = groq::todos_from_speech(client, llm, &raw, today, &rules).await?;
            check_todos(&found, case, &terms, date, &mut problems);
            found
                .iter()
                .map(|t| format!("{} (due {:?}, repeat {:?})", t.text, t.due, t.repeat))
                .collect::<Vec<_>>()
                .join("; ")
        }
        "learning" => {
            let rule = groq::learning_from_speech(client, llm, &raw).await?;
            check_text(&rule, case, &mut problems);
            rule
        }
        other => return Err(format!("unknown kind \"{other}\"")),
    };
    Ok((shown, problems))
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// The model to test and the wait between requests, or None when no test was asked for.
fn backend() -> Option<(Backend, Duration)> {
    let model = env("HASHTYPE_EVAL_MODEL");
    match env("HASHTYPE_EVAL")?.as_str() {
        "groq" => {
            let key = env("HASHTYPE_EVAL_KEY")
                .or_else(|| crate::secrets::KeyCache::default().get())
                .expect("No Groq key: set HASHTYPE_EVAL_KEY or save a key in Hashtype");
            let model = model.unwrap_or_else(|| crate::store::Settings::default().cleanup_model);
            // Groq's free tier allows about thirty requests a minute.
            Some((Backend::groq(&key, &model), Duration::from_millis(2200)))
        }
        "local" => {
            let address = env("HASHTYPE_EVAL_URL").unwrap_or_else(|| "http://localhost:11434/v1".into());
            let llm = Backend::local(&address, &model.expect("Set HASHTYPE_EVAL_MODEL to the local model's name"))
                .expect("HASHTYPE_EVAL_URL must start with http:// or https://");
            Some((llm, Duration::ZERO))
        }
        other => panic!("HASHTYPE_EVAL must be groq or local, not \"{other}\""),
    }
}

#[test]
fn cases_are_well_formed() {
    let suite = suite();
    assert!(date_in(&suite.today).is_some(), "the test set needs a date");
    let mut names = std::collections::HashSet::new();
    for case in &suite.cases {
        assert!(names.insert(&case.name), "two cases are named \"{}\"", case.name);
        assert!(!case.raw.trim().is_empty(), "\"{}\" has no transcript", case.name);
        assert!(
            matches!(case.kind.as_str(), "dictate" | "todo" | "learning"),
            "\"{}\" has an unknown kind",
            case.name
        );
        if let Some(todo) = &case.todo {
            assert!(todo.is_object(), "\"{}\": todo must be an object", case.name);
        }
    }
}

#[test]
fn checks_catch_what_they_should() {
    let case: Case = serde_json::from_value(serde_json::json!({
        "name": "x", "kind": "dictate", "raw": "x",
        "has": ["Thursday"], "no": [" like ", "um"], "todos": 1,
        "todo": {"has": ["proposal"], "due": "2026-12-02", "repeat": null, "urgent": true}
    }))
    .unwrap();
    let today = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();

    let mut problems = Vec::new();
    check_text("Move it to Thursday.", &case, &mut problems);
    assert!(problems.is_empty(), "{problems:?}");
    check_text("Like, move it to Friday", &case, &mut problems);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(!has_phrase("the number is summed", "um"));
    assert!(has_phrase("so, um, yes", "um"));
    assert!(has_phrase("no marks!", "!"));

    let good = FoundTodo {
        text: "Send the proposal".into(),
        urgent: Some(true),
        important: None,
        due: Some("2026-12-02".into()),
        repeat: None,
    };
    let mut problems = Vec::new();
    check_todos(&[good], &case, &[], today, &mut problems);
    assert!(problems.is_empty(), "{problems:?}");

    let bad = FoundTodo {
        text: "Send it".into(),
        urgent: None,
        important: None,
        due: None,
        repeat: Some("daily".into()),
    };
    let mut problems = Vec::new();
    check_todos(&[bad], &case, &[], today, &mut problems);
    // Wrong text, wrong date, a repeat that should not be there, urgency not set.
    assert_eq!(problems.len(), 4, "{problems:?}");
}

#[test]
fn cleanup_quality() {
    let Some((llm, pause)) = backend() else {
        return;
    };
    let pause = env("HASHTYPE_EVAL_PAUSE_MS")
        .and_then(|ms| ms.parse().ok())
        .map(Duration::from_millis)
        .unwrap_or(pause);
    let only = env("HASHTYPE_EVAL_ONLY");
    let suite = suite();
    let client = groq::client();
    let cases: Vec<&Case> = suite
        .cases
        .iter()
        .filter(|c| only.as_ref().is_none_or(|o| c.name.contains(o.as_str())))
        .collect();

    let mut failed = Vec::new();
    println!("\nCleanup quality with {} ({})\n", llm.model, llm.name);
    for case in &cases {
        let mut result = Err(String::new());
        // One more try after a wait: a rate limit or a slow first load is not a wrong answer.
        for attempt in 0..2 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_secs(20));
            }
            result = tauri::async_runtime::block_on(run_case(&client, &llm, case, &suite.today));
            if result.is_ok() {
                break;
            }
        }
        match result {
            Ok((_, problems)) if problems.is_empty() => println!("ok    {}", case.name),
            Ok((shown, problems)) => {
                println!("FAIL  {}\n      said: {}\n      got:  {shown}", case.name, case.raw);
                for p in &problems {
                    println!("      - {p}");
                }
                failed.push(case.name.as_str());
            }
            Err(e) => {
                println!("ERROR {}\n      {e}", case.name);
                failed.push(case.name.as_str());
            }
        }
        std::thread::sleep(pause);
    }
    println!("\n{} of {} passed\n", cases.len() - failed.len(), cases.len());
    assert!(failed.is_empty(), "{} of {} cases failed: {failed:?}", failed.len(), cases.len());
}
