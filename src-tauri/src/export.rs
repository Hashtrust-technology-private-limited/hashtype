//! Writes todos, learnings and the dictionary out as Markdown or CSV, so nothing is locked in the app.
//! Plain functions over the data; the command in `commands.rs` picks the file.

use crate::store::{Learning, Term, Todo};

const QUADRANTS: [&str; 4] = ["1 · Do", "2 · Schedule", "3 · Delegate", "4 · Limit"];

fn quadrant(n: u8) -> &'static str {
    QUADRANTS[(n.clamp(1, 4) - 1) as usize]
}

/// "2026-12-04T16:00" reads better as "2026-12-04 16:00".
fn due_text(due: &str) -> String {
    due.replace('T', " ")
}

/// One line of text: a todo spoken with a line break must not break the list.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `date` turns a saved timestamp (seconds) into a local "YYYY-MM-DD".
pub fn markdown(
    todos: &[Todo],
    learnings: &[Learning],
    terms: &[Term],
    today: &str,
    date: &dyn Fn(u64) -> String,
) -> String {
    let mut out = format!("# Hashtype export\n\nExported {today}\n\n## Todos\n");
    let details = |t: &Todo| {
        let mut parts = Vec::new();
        if let Some(due) = &t.due {
            parts.push(format!("due {}", due_text(due)));
        }
        if let Some(repeat) = &t.repeat {
            parts.push(format!("repeats {repeat}"));
        }
        if let Some(done_at) = t.done_at.filter(|_| t.done) {
            parts.push(format!("done {}", date(done_at)));
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!(" ({})", parts.join(", "))
        }
    };
    for n in 1..=4u8 {
        let open: Vec<&Todo> = todos.iter().filter(|t| !t.done && t.quadrant.clamp(1, 4) == n).collect();
        if open.is_empty() {
            continue;
        }
        out.push_str(&format!("\n### {}\n\n", quadrant(n)));
        for t in open {
            out.push_str(&format!("- [ ] {}{}\n", one_line(&t.text), details(t)));
        }
    }
    let done: Vec<&Todo> = todos.iter().filter(|t| t.done).collect();
    if !done.is_empty() {
        out.push_str("\n### Done\n\n");
        for t in done {
            out.push_str(&format!("- [x] {}{}\n", one_line(&t.text), details(t)));
        }
    }
    if todos.is_empty() {
        out.push_str("\nNo todos.\n");
    }
    out.push_str("\n## Learnings\n\n");
    for l in learnings {
        let off = if l.enabled { "" } else { " (switched off)" };
        out.push_str(&format!("- {}{off}\n", one_line(&l.text)));
    }
    if learnings.is_empty() {
        out.push_str("No learnings.\n");
    }
    // Left out when empty, so exports from before the dictionary look the same.
    if !terms.is_empty() {
        out.push_str("\n## Dictionary\n\n");
        for t in terms {
            if t.heard_as.is_empty() {
                out.push_str(&format!("- {}\n", one_line(&t.word)));
            } else {
                out.push_str(&format!("- {} (sounds like: {})\n", one_line(&t.word), t.heard_as.join(", ")));
            }
        }
    }
    out
}

/// Quotes a CSV cell. A cell that a spreadsheet would run as a formula gets a leading
/// apostrophe, so text someone dictated can never act as one when the file is opened.
fn cell(value: &str) -> String {
    let risky = value.starts_with(['=', '+', '-', '@', '\t', '\r']);
    let value = if risky { format!("'{value}") } else { value.to_string() };
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

/// A dictionary term goes in a row of type "term": the word under text, and its
/// "sounds like" spellings, separated by semicolons, under status.
pub fn csv(todos: &[Todo], learnings: &[Learning], terms: &[Term], date: &dyn Fn(u64) -> String) -> String {
    let mut out = String::from("type,text,quadrant,status,due,repeat,created,done\r\n");
    let mut row = |cells: [&str; 8]| {
        let line: Vec<String> = cells.iter().map(|c| cell(c)).collect();
        out.push_str(&line.join(","));
        out.push_str("\r\n");
    };
    for t in todos {
        row([
            "todo",
            &t.text,
            quadrant(t.quadrant),
            if t.done { "done" } else { "open" },
            &t.due.as_deref().map(due_text).unwrap_or_default(),
            t.repeat.as_deref().unwrap_or_default(),
            &date(t.created_at),
            &t.done_at.filter(|_| t.done).map(date).unwrap_or_default(),
        ]);
    }
    for l in learnings {
        row([
            "learning",
            &l.text,
            "",
            if l.enabled { "on" } else { "off" },
            "",
            "",
            &date(l.created_at),
            "",
        ]);
    }
    for t in terms {
        row(["term", &t.word, "", &t.heard_as.join("; "), "", "", &date(t.created_at), ""]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn todo(text: &str, quadrant: u8, done: bool) -> Todo {
        Todo {
            id: text.into(),
            text: text.into(),
            quadrant,
            done,
            due: None,
            repeat: None,
            reminded_for: None,
            next_id: None,
            created_at: 1,
            done_at: done.then_some(2),
        }
    }
    fn learning(text: &str, enabled: bool) -> Learning {
        Learning { id: text.into(), text: text.into(), enabled, created_at: 1 }
    }
    fn date(at: u64) -> String {
        format!("2026-12-0{at}")
    }

    #[test]
    fn markdown_groups_open_todos_by_quadrant_then_done_then_learnings() {
        let mut report = todo("Send the weekly report", 2, false);
        report.due = Some("2026-12-07T09:00".into());
        report.repeat = Some("weekly:mon".into());
        let todos = [todo("Call the bank", 1, false), report, todo("Pay the invoice", 1, true)];
        let learnings = [learning("Use British spelling.", true), learning("Never use exclamation marks.", false)];
        let md = markdown(&todos, &learnings, &[], "2026-12-01", &date);
        assert_eq!(
            md,
            "# Hashtype export\n\nExported 2026-12-01\n\n## Todos\n\
             \n### 1 · Do\n\n- [ ] Call the bank\n\
             \n### 2 · Schedule\n\n- [ ] Send the weekly report (due 2026-12-07 09:00, repeats weekly:mon)\n\
             \n### Done\n\n- [x] Pay the invoice (done 2026-12-02)\n\
             \n## Learnings\n\n- Use British spelling.\n- Never use exclamation marks. (switched off)\n"
        );
    }

    #[test]
    fn a_todo_with_a_quadrant_out_of_range_is_still_exported() {
        let md = markdown(&[todo("Odd one", 9, false), todo("Zero", 0, false)], &[], &[], "2026-12-01", &date);
        assert!(md.contains("### 4 · Limit\n\n- [ ] Odd one\n"));
        assert!(md.contains("### 1 · Do\n\n- [ ] Zero\n"));
    }

    #[test]
    fn markdown_says_so_when_there_is_nothing() {
        let md = markdown(&[], &[], &[], "2026-12-01", &date);
        assert!(md.contains("No todos.") && md.contains("No learnings."));
    }

    #[test]
    fn a_todo_with_a_line_break_stays_one_list_item() {
        let md = markdown(&[todo("Call\nthe  bank", 1, false)], &[], &[], "2026-12-01", &date);
        assert!(md.contains("- [ ] Call the bank\n"));
    }

    #[test]
    fn csv_has_one_row_each_and_quotes_what_needs_it() {
        let todos = [todo("Say \"hi\", then leave", 3, false), todo("Pay the invoice", 1, true)];
        let out = csv(&todos, &[learning("Keep emails short.", false)], &[], &date);
        let lines: Vec<&str> = out.split("\r\n").collect();
        assert_eq!(lines[0], "type,text,quadrant,status,due,repeat,created,done");
        assert_eq!(lines[1], "todo,\"Say \"\"hi\"\", then leave\",3 · Delegate,open,,,2026-12-01,");
        assert_eq!(lines[2], "todo,Pay the invoice,1 · Do,done,,,2026-12-01,2026-12-02");
        assert_eq!(lines[3], "learning,Keep emails short.,,off,,,2026-12-01,");
        assert_eq!(lines[4], "");
    }

    #[test]
    fn csv_text_cannot_act_as_a_spreadsheet_formula() {
        let out = csv(&[todo("=HYPERLINK(\"http://x\")", 1, false), todo("-5 degrees", 1, false)], &[], &[], &date);
        assert!(out.contains("todo,\"'=HYPERLINK(\"\"http://x\"\")\","));
        assert!(out.contains("todo,'-5 degrees,"));
    }

    #[test]
    fn the_dictionary_is_exported_when_it_has_terms() {
        let terms = [
            Term { id: "a".into(), word: "Hashtrust".into(), heard_as: vec!["hash trust".into(), "hashtrusts".into()], created_at: 1 },
            Term { id: "b".into(), word: "Parakeet".into(), heard_as: vec![], created_at: 1 },
        ];
        let md = markdown(&[], &[], &terms, "2026-12-01", &date);
        assert!(md.ends_with("\n## Dictionary\n\n- Hashtrust (sounds like: hash trust, hashtrusts)\n- Parakeet\n"));
        let out = csv(&[], &[], &terms, &date);
        let lines: Vec<&str> = out.split("\r\n").collect();
        assert_eq!(lines[1], "term,Hashtrust,,hash trust; hashtrusts,,,2026-12-01,");
        assert_eq!(lines[2], "term,Parakeet,,,,,2026-12-01,");
    }
}
