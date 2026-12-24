//! `edit_file`: exact replacements in one file, all of them or none.

use std::fmt::Write as _;
use std::path::Path;

use serde_json::{json, Value};

use super::{files, resolve, str_arg, Outcome};

/// Changed lines shown in the answer, so the model does not read the file again to check its edit.
const SHOWN_CHARS: usize = 3_000;
const SHOWN_LINES: usize = 40;

struct Edit<'a> {
    old: &'a str,
    new: &'a str,
    all: bool,
}

impl<'a> Edit<'a> {
    fn new(args: &'a Value) -> Option<Self> {
        Some(Self {
            old: str_arg(args, "old_string")?,
            new: str_arg(args, "new_string")?,
            all: args.get("replace_all").and_then(Value::as_bool) == Some(true),
        })
    }
}

pub(crate) async fn edit_file(cwd: &Path, args: &Value) -> Outcome {
    let edits: Option<Vec<Edit>> = match args.get("edits").and_then(Value::as_array) {
        Some(list) => list.iter().map(Edit::new).collect(),
        None => Edit::new(args).map(|edit| vec![edit]),
    };
    let (Some(path), Some(edits)) = (str_arg(args, "path"), edits) else {
        return Outcome::err("path, old_string and new_string are required");
    };
    let path = resolve(cwd, path);
    if let Some(blocked) = files::large_book_guard(&path).await {
        return blocked;
    }
    let old = match tokio::fs::read_to_string(&path).await {
        Ok(text) => text,
        Err(e) => return Outcome::err(format!("{}: {e}", path.display())),
    };
    let (new, places) = match apply(&old, &edits) {
        Ok(done) => done,
        Err(e) => return Outcome::err(e),
    };
    if let Err(e) = tokio::fs::write(&path, &new).await {
        return Outcome::err(format!("{}: {e}", path.display()));
    }
    let count: usize = places.iter().map(|p| p.count).sum();
    let mut outcome = Outcome::ok(format!(
        "edited {} ({count} replacement(s)). Changed lines:\n{}",
        path.display(),
        changed_lines(&new, &places)
    ));
    outcome.content = vec![
        json!({"type": "diff", "path": path.to_string_lossy(), "oldText": old, "newText": new}),
    ];
    outcome
}

/// Where an edit ended up in the new text (the first place, for `replace_all`).
struct Place {
    start: usize,
    len: usize,
    count: usize,
}

/// Applies the edits one after another; an error leaves the file as it was.
fn apply(text: &str, edits: &[Edit]) -> Result<(String, Vec<Place>), String> {
    let mut text = text.to_owned();
    let mut places: Vec<Place> = Vec::new();
    for (i, edit) in edits.iter().enumerate() {
        let which = if edits.len() > 1 {
            format!("edit {} of {} (none was applied): ", i + 1, edits.len())
        } else {
            String::new()
        };
        if edit.old.is_empty() {
            return Err(format!(
                "{which}old_string must not be empty; use write_file to create a file"
            ));
        }
        let count = text.matches(edit.old).count();
        let Some(start) = text.find(edit.old) else {
            return Err(format!(
                "{which}old_string was not found in the file{}",
                similar(&text, edit.old)
            ));
        };
        if count > 1 && !edit.all {
            return Err(format!(
                "{which}old_string was found {count} times; add more context or set replace_all"
            ));
        }
        text = if edit.all {
            text.replace(edit.old, edit.new)
        } else {
            text.replacen(edit.old, edit.new, 1)
        };
        for place in places.iter_mut().filter(|p| p.start > start) {
            place.start = (place.start + edit.new.len()).saturating_sub(edit.old.len());
        }
        places.push(Place {
            start,
            len: edit.new.len(),
            count,
        });
    }
    Ok((text, places))
}

/// The lines that equal `wanted` except for the space around them, when there is exactly one such place.
fn similar(text: &str, wanted: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let wanted: Vec<&str> = wanted.trim_matches('\n').lines().map(str::trim).collect();
    if wanted.iter().all(|line| line.is_empty()) || wanted.len() > SHOWN_LINES {
        return String::new();
    }
    let mut found = lines
        .windows(wanted.len())
        .enumerate()
        .filter(|(_, window)| window.iter().zip(&wanted).all(|(a, b)| a.trim() == *b));
    match (found.next(), found.next()) {
        (Some((at, window)), None) => format!(
            "; only the spaces differ from line {}:\n{}",
            at + 1,
            window.join("\n")
        ),
        _ => String::new(),
    }
}

/// The new lines of each place with one line around them, numbered as `read_file` does.
fn changed_lines(text: &str, places: &[Place]) -> String {
    let line_of = |mut at: usize| {
        at = at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text[..at].matches('\n').count()
    };
    let mut ranges: Vec<(usize, usize)> = places
        .iter()
        .map(|p| {
            let last = line_of(p.start + p.len.saturating_sub(1));
            (line_of(p.start).saturating_sub(1), last + 1)
        })
        .collect();
    ranges.sort_unstable();
    let lines: Vec<&str> = text.lines().collect();
    let mut out = String::new();
    let mut next = 0;
    for (first, last) in ranges {
        let last = last.min(lines.len().saturating_sub(1));
        let end = last.min(first + SHOWN_LINES);
        if first > next && !out.is_empty() {
            out.push_str("     …\n");
        }
        for (i, line) in lines.iter().enumerate().take(end + 1).skip(first.max(next)) {
            if out.len() + line.len() > SHOWN_CHARS {
                out.push_str("     … read the file for the rest");
                return out;
            }
            let _ = writeln!(out, "{:>6}\t{line}", i + 1);
        }
        if end < last {
            let _ = writeln!(out, "     … {} more lines", last - end);
        }
        next = next.max(last + 1);
    }
    out.truncate(out.trim_end().len());
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::{apply, changed_lines, Edit};

    fn edit<'a>(old: &'a str, new: &'a str) -> Edit<'a> {
        Edit {
            old,
            new,
            all: false,
        }
    }

    #[test]
    fn several_edits_show_their_final_lines() {
        let text = "a\nb\nc\nd\ne\nf\ng\nh\n";
        let (new, places) = apply(text, &[edit("g", "G"), edit("b", "B1\nB2")]).unwrap();
        assert_eq!(new, "a\nB1\nB2\nc\nd\ne\nf\nG\nh\n");
        assert_eq!(
            changed_lines(&new, &places),
            "     1\ta\n     2\tB1\n     3\tB2\n     4\tc\n     …\n     7\tf\n     8\tG\n     9\th"
        );
    }

    #[test]
    fn a_failed_edit_says_which_and_what_is_there() {
        let error = apply(
            "fn a() {\n    let x = 1;\n}\n",
            &[edit("fn a", "fn b"), edit("\tlet x = 1;", "")],
        );
        let error = error.err().unwrap();
        assert!(
            error.starts_with("edit 2 of 2 (none was applied)"),
            "{error}"
        );
        assert!(error.contains("from line 2:\n    let x = 1;"), "{error}");
        assert!(apply("x x", &[edit("x", "y")]).is_err());
        assert!(apply("x", &[edit("", "y")]).is_err());
    }

    #[test]
    fn deleting_everything_and_long_edits_do_not_break() {
        let (new, places) = apply("only", &[edit("only", "")]).unwrap();
        assert_eq!(changed_lines(&new, &places), "");
        let long = "é line\n".repeat(200);
        let (new, places) = apply("start\nX\nend\n", &[edit("X\n", &long)]).unwrap();
        let shown = changed_lines(&new, &places);
        assert!(
            shown.len() < 3_200 && shown.contains("more lines"),
            "{shown}"
        );
    }
}
