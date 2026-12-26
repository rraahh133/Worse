//! What the model reads of a command's output: no progress-bar frames, no colour codes, and of a long one the
//! start and the end.

/// What is shown of an output that is too long. Every later request of the run carries it again.
pub const SHOWN_CHARS: usize = 12_000;
// 修复：只超出几十个字符的输出也被截断，提示比省掉的内容还长，模型还要再调用一次去读缺的部分。
/// Longest output shown whole. Leaving out little saves nothing: of 37 recorded outputs that lost up to 4,000
/// characters 22 were followed by another call for the same file, and a call costs more than that text.
pub const WHOLE_CHARS: usize = 16_000;

/// The text a terminal would show at the end: each line after its last carriage return, without colour and
/// cursor codes.
pub fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (line, end) = match line.strip_suffix('\n') {
            Some(line) => (line.strip_suffix('\r').unwrap_or(line), "\n"),
            None => (line, ""),
        };
        let shown = line
            .rsplit('\r')
            .find(|part| !part.trim().is_empty())
            .unwrap_or_default();
        push_plain(&mut out, shown);
        out.push_str(end);
    }
    out
}

/// Appends `line` without its escape sequences (`ESC [ ... letter`).
fn push_plain(out: &mut String, line: &str) {
    let mut rest = line;
    while let Some(at) = rest.find("\u{1b}[") {
        out.push_str(&rest[..at]);
        let code = &rest[at + 2..];
        rest = code
            .find(|c: char| ('@'..='~').contains(&c))
            .map_or("", |end| &code[end + 1..]);
    }
    out.push_str(rest);
}

/// `text`, or its first third and last two thirds of `max` bytes when it is longer, cut at line ends. The end
/// gets more room because that is where most errors are. `whole` names the file with everything,
/// `numbered` tells whether the lines of `text` are those of that file.
pub fn shorten(text: &str, max: usize, whole: &str, numbered: bool) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let head_end = line_end_before(text, max / 3);
    let tail_start = line_start_after(text, text.len() - (max - max / 3));
    let left_out = &text[head_end..tail_start];
    let first = text[..head_end].matches('\n').count() + 1;
    let last = first + left_out.matches('\n').count();
    let lines = if numbered {
        format!(", or sed -n '{first},{last}p' {whole}")
    } else {
        String::new()
    };
    format!(
        "{}\n[... {} characters left out. All of it is in {whole}: grep -n PATTERN {whole}{lines} ...]\n{}",
        text[..head_end].trim_end_matches('\n'),
        left_out.len(),
        &text[tail_start..]
    )
}

/// The last line end before `at`, or `at` itself inside one very long line.
fn line_end_before(text: &str, at: usize) -> usize {
    let at = boundary(text, at);
    match text[..at].rfind('\n') {
        Some(end) if end >= at / 2 => end + 1,
        _ => at,
    }
}

pub fn line_start_after(text: &str, at: usize) -> usize {
    let at = boundary(text, at);
    match text[at..].find('\n') {
        Some(end) if end <= (text.len() - at) / 2 => at + end + 1,
        _ => at,
    }
}

/// The nearest character boundary at or before `at`.
fn boundary(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::{shorten, tidy};
    use std::fmt::Write as _;

    #[test]
    fn progress_bars_and_colours_are_reduced_to_what_is_shown() {
        assert_eq!(tidy(" 1%\r 50%\r100% done\nnext\r\n"), "100% done\nnext\n");
        assert_eq!(tidy("\u{1b}[31merror\u{1b}[0m: x\u{1b}[K\n"), "error: x\n");
        assert_eq!(tidy("plain é\n\nend"), "plain é\n\nend");
    }

    #[test]
    fn long_output_keeps_start_and_end_on_line_ends() {
        let text = (1..=1000).fold(String::new(), |mut text, i| {
            let _ = writeln!(text, "line {i} é");
            text
        });
        let short = shorten(&text, 3_000, "/tmp/run.log", true);
        assert!(short.len() < 3_400, "{}", short.len());
        assert!(short.starts_with("line 1 é\n") && short.ends_with("line 1000 é\n"));
        assert!(short.contains("left out") && short.contains("sed -n '"));
        for line in short.lines().filter(|l| !l.starts_with("[...")) {
            assert!(line.starts_with("line ") && line.ends_with('é'), "{line}");
        }
        assert_eq!(shorten("short", 3_000, "f", true), "short");
    }

    #[test]
    fn one_very_long_line_is_cut_inside() {
        let short = shorten(&"é".repeat(20_000), 3_000, "f", false);
        assert!(short.len() < 3_400 && short.contains("left out"));
    }
}
