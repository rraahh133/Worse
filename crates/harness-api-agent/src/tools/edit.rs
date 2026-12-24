//! `edit_file`: exact replacements in one file. Those that fit are written; the answer names the others.

use std::borrow::Cow;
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
    let Applied {
        text: new,
        places,
        missed,
    } = apply(&old, &edits);
    if places.is_empty() {
        return Outcome::err(missed.join("\n"));
    }
    if let Err(e) = tokio::fs::write(&path, &new).await {
        return Outcome::err(format!("{}: {e}", path.display()));
    }
    let count: usize = places.iter().map(|p| p.count).sum();
    let mut text = format!(
        "edited {} ({count} replacement(s)). Changed lines:\n{}",
        path.display(),
        changed_lines(&new, &places)
    );
    if !missed.is_empty() {
        let _ = write!(
            text,
            "\n\n{} of {} edits NOT applied, send only these again:\n{}",
            missed.len(),
            edits.len(),
            missed.join("\n")
        );
    }
    let mut outcome = Outcome::ok(text);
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

#[derive(Default)]
struct Applied {
    text: String,
    places: Vec<Place>,
    /// Why an edit was left out, one entry each.
    missed: Vec<String>,
}

// 修复：几处修改里只要有一处对不上就全部作废，模型得把其余几千字符原样重发一遍。
/// Applies the edits one after another and leaves out those that do not fit.
fn apply(text: &str, edits: &[Edit]) -> Applied {
    let mut done = Applied {
        text: text.to_owned(),
        ..Applied::default()
    };
    for (i, edit) in edits.iter().enumerate() {
        if let Err(why) = done.add(text, edit) {
            done.missed.push(if edits.len() > 1 {
                format!("edit {}: {why}", i + 1)
            } else {
                why
            });
        }
    }
    done
}

impl Applied {
    fn add(&mut self, original: &str, edit: &Edit) -> Result<(), String> {
        if edit.old.is_empty() {
            return Err("old_string must not be empty; use write_file to create a file".to_owned());
        }
        let (mut old, mut new) = (Cow::Borrowed(edit.old), Cow::Borrowed(edit.new));
        if !self.text.contains(edit.old) {
            (old, new) = (unescape(edit.old), unescape(edit.new));
        }
        let Some(start) = self.text.find(old.as_ref()) else {
            return Err(if original.contains(edit.old) {
                "an edit before it in this call already changed that text".to_owned()
            } else {
                format!(
                    "old_string was not found in the file{}",
                    similar(&self.text, edit.old)
                )
            });
        };
        let count = self.text.matches(old.as_ref()).count();
        if count > 1 && !edit.all {
            return Err(format!(
                "old_string was found {count} times; add more context or set replace_all"
            ));
        }
        self.text = if edit.all {
            self.text.replace(old.as_ref(), &new)
        } else {
            self.text.replacen(old.as_ref(), &new, 1)
        };
        for place in self.places.iter_mut().filter(|p| p.start > start) {
            place.start = (place.start + new.len()).saturating_sub(old.len());
        }
        self.places.push(Place {
            start,
            len: new.len(),
            count,
        });
        Ok(())
    }
}

/// `\u00b0` written out as six characters becomes the character it stands for.
fn unescape(text: &str) -> Cow<'_, str> {
    if !text.contains("\\u") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("\\u") {
        out.push_str(&rest[..at]);
        let decoded = rest
            .get(at + 2..at + 6)
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .and_then(char::from_u32);
        let end = if let Some(c) = decoded {
            out.push(c);
            at + 6
        } else {
            out.push_str("\\u");
            at + 2
        };
        rest = &rest[end..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// The place in the file that is most like `wanted`, when more than half of its lines (without the space around
/// them) are the same and no other place is as close.
fn similar(text: &str, wanted: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let wanted: Vec<&str> = wanted.trim_matches('\n').lines().map(str::trim).collect();
    if wanted.iter().all(|line| line.is_empty()) || wanted.len() > SHOWN_LINES {
        return String::new();
    }
    let (mut best, mut at, mut unique) = (0, 0, false);
    for (i, window) in lines.windows(wanted.len()).enumerate() {
        let same = |(a, b): &(&&str, &&str)| a.trim() == **b;
        let score = window.iter().zip(&wanted).filter(same).count();
        if score > best {
            (best, at, unique) = (score, i, true);
        } else if score == best {
            unique = false;
        }
    }
    if !unique || best * 2 <= wanted.len() {
        return String::new();
    }
    let what = if best == wanted.len() {
        "only the spaces differ from"
    } else {
        "the closest place is"
    };
    format!(
        "; {what} line {}:\n{}",
        at + 1,
        lines[at..at + wanted.len()].join("\n")
    )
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

    use super::{apply, changed_lines, Applied, Edit};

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
        let Applied {
            text: new, places, ..
        } = apply(text, &[edit("g", "G"), edit("b", "B1\nB2")]);
        assert_eq!(new, "a\nB1\nB2\nc\nd\ne\nf\nG\nh\n");
        assert_eq!(
            changed_lines(&new, &places),
            "     1\ta\n     2\tB1\n     3\tB2\n     4\tc\n     …\n     7\tf\n     8\tG\n     9\th"
        );
    }

    #[test]
    fn edits_that_fit_are_kept_and_the_others_named() {
        let done = apply(
            "fn a() {\n    let x = 1;\n    if y {\n    }\n}\n",
            &[
                edit("fn a", "fn b"),
                edit("\tlet x = 1;", ""),
                edit("fn a()", "fn c()"),
                edit("    let x = 1;\n    elif y {\n    }", ""),
            ],
        );
        assert!(done.text.starts_with("fn b() {\n    let x = 1;"));
        assert_eq!(done.places.len(), 1);
        let [spaces, changed, close] = done.missed.as_slice() else {
            panic!("{:?}", done.missed)
        };
        assert!(
            spaces.starts_with("edit 2: ") && spaces.contains("from line 2:\n    let x = 1;"),
            "{spaces}"
        );
        assert!(
            changed.starts_with("edit 3: an edit before it"),
            "{changed}"
        );
        assert!(
            close.contains("the closest place is line 2:\n    let x = 1;\n    if y {"),
            "{close}"
        );
        assert_eq!(apply("x x", &[edit("x", "y")]).missed.len(), 1);
        assert_eq!(apply("x", &[edit("", "y")]).missed.len(), 1);
        assert_eq!(
            apply("a\nb\n", &[edit("c\nd", "")]).missed,
            ["old_string was not found in the file"]
        );
    }

    #[test]
    fn characters_written_as_escapes_are_found() {
        let done = apply("20 °C", &[edit("20 \\u00b0C", "21 \\u00b0C")]);
        assert_eq!(done.text, "21 °C");
        // Text that holds the escape itself is matched as it is.
        let done = apply(r"'\u00b0'", &[edit(r"\u00b0", r"\u00b1")]);
        assert_eq!(done.text, r"'\u00b1'");
        assert_eq!(super::unescape(r"\u00é \uzzzz \u"), r"\u00é \uzzzz \u");
    }

    #[test]
    fn deleting_everything_and_long_edits_do_not_break() {
        let done = apply("only", &[edit("only", "")]);
        assert_eq!(changed_lines(&done.text, &done.places), "");
        let long = "é line\n".repeat(200);
        let done = apply("start\nX\nend\n", &[edit("X\n", &long)]);
        let shown = changed_lines(&done.text, &done.places);
        assert!(
            shown.len() < 3_200 && shown.contains("more lines"),
            "{shown}"
        );
    }
}
