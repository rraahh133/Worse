//! Splits a command line into simple commands, for PowerShell (`windows`) and for `sh`. It does not try to be a
//! shell: text it cannot split with certainty is reported as [`Parsed::unclear`], and the guard asks the user.

/// Stands for a `$` that is plain text (single quotes), so it is not taken for a variable.
pub(super) const LITERAL_DOLLAR: char = '\u{1}';

/// One simple command.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Segment {
    /// The program and its arguments, quotes removed; `\` is `/` on Windows.
    pub words: Vec<String>,
    /// Files of `>`, `>>` and `<`.
    pub files: Vec<String>,
    /// Its input comes from the command before it.
    pub piped: bool,
    /// Followed by `(`: what the group prints is an argument.
    pub group: bool,
    /// Part of the same statement as the command before it (a pipe, a group or a script block).
    pub joined: bool,
}

#[derive(Debug, Default)]
pub(super) struct Parsed {
    pub segments: Vec<Segment>,
    /// Why the line cannot be split with certainty.
    pub unclear: Option<&'static str>,
    /// Has `(…)`, `{…}`, a pipe or `||`: a `cd` in it may not last or never run.
    pub grouped: bool,
}

const SUBSTITUTION: &str = "runs a command inside a string";
const ESCAPES: &str = "uses shell escapes Harness cannot check";

#[derive(Default)]
struct Parser {
    out: Parsed,
    current: Segment,
    word: Option<String>,
    to_file: bool,
    /// Open `(` and `{`.
    depth: usize,
}

impl Parser {
    fn push(&mut self, c: char) {
        self.word.get_or_insert_with(String::new).push(c);
    }

    fn unclear(&mut self, why: &'static str) {
        self.out.unclear.get_or_insert(why);
    }

    fn end_word(&mut self) {
        let Some(word) = self.word.take() else { return };
        if std::mem::take(&mut self.to_file) {
            self.current.files.push(word);
        } else {
            self.current.words.push(word);
        }
    }

    fn end(&mut self, pipe: bool) {
        self.end_word();
        self.to_file = false;
        let done = std::mem::replace(
            &mut self.current,
            Segment {
                piped: pipe,
                joined: pipe || self.depth > 0,
                ..Segment::default()
            },
        );
        if !done.words.is_empty() || !done.files.is_empty() {
            self.out.segments.push(done);
        }
    }
}

/// PowerShell takes typographic quotes and dashes for the plain ones.
fn plain(c: char, windows: bool) -> char {
    match c {
        '\u{201c}' | '\u{201d}' | '\u{201e}' if windows => '"',
        '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}' if windows => '\'',
        '\u{2013}' | '\u{2014}' | '\u{2015}' if windows => '-',
        _ => c,
    }
}

pub(super) fn parse(command: &str, windows: bool) -> Parsed {
    let chars: Vec<char> = command.chars().map(|c| plain(c, windows)).collect();
    let mut p = Parser::default();
    let mut quote = None;
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        let (before, next) = (i.checked_sub(1).map(|b| chars[b]), chars.get(i + 1));
        i += 1;
        if let Some(q) = quote {
            i += quoted(&mut p, q, c, next, windows, &mut quote);
            continue;
        }
        match c {
            '\'' | '"' => {
                // PowerShell 的 here-string（@'…'@）和 sh 的 $'…' 有自己的转义规则。
                if before == Some('@') || (before == Some('$') && !windows) {
                    p.unclear(ESCAPES);
                }
                p.word.get_or_insert_with(String::new);
                quote = Some(c);
            }
            '`' => p.unclear(ESCAPES),
            '\\' if windows => p.push('/'),
            '\\' => {
                if let Some(&escaped) = next {
                    if escaped != '\n' {
                        p.push(escaped);
                    }
                    i += 1;
                }
            }
            '\n' | '\r' | ';' => p.end(false),
            '|' if next == Some(&'|') => {
                p.out.grouped = true;
                p.end(false);
                i += 1;
            }
            '|' => {
                p.out.grouped = true;
                i += usize::from(next == Some(&'&'));
                p.end(true);
            }
            '&' if next == Some(&'>') => {}
            '&' => {
                if next == Some(&'&') {
                    i += 1;
                } else {
                    p.out.grouped = true;
                }
                p.end(false);
            }
            '>' => {
                // `2>` 里的数字是文件描述符，不是参数。
                if p.word.as_ref().is_some_and(|w| {
                    w == "*" || (!w.is_empty() && w.bytes().all(|b| b.is_ascii_digit()))
                }) {
                    p.word = None;
                }
                p.end_word();
                p.to_file = true;
                i += chars[i..].iter().take_while(|c| **c == '>').count();
                if chars.get(i) == Some(&'&') {
                    p.to_file = false;
                    i += 1;
                    i += chars[i..]
                        .iter()
                        .take_while(|c| c.is_ascii_digit() || **c == '-')
                        .count();
                }
            }
            '<' => {
                if matches!(next, Some('<' | '#')) {
                    p.unclear(ESCAPES);
                }
                p.end_word();
                p.to_file = true;
            }
            '(' | ')' | '{' | '}' => {
                p.out.grouped = true;
                p.current.group = c == '(';
                p.depth = if matches!(c, '(' | '{') {
                    p.depth + 1
                } else {
                    p.depth.saturating_sub(1)
                };
                p.end(false);
                p.current.joined = true;
            }
            c if c.is_whitespace() => p.end_word(),
            c if c.is_control() => p.unclear(ESCAPES),
            c => p.push(c),
        }
    }
    if quote.is_some() {
        p.unclear("has a quote that never ends");
    }
    p.end(false);
    p.out
}

/// One character inside quotes; returns how many characters after it were used too.
fn quoted(
    p: &mut Parser,
    q: char,
    c: char,
    next: Option<&char>,
    windows: bool,
    quote: &mut Option<char>,
) -> usize {
    match c {
        c if c == q => *quote = None,
        '\\' if windows => p.push('/'),
        '$' if q == '\'' => p.push(LITERAL_DOLLAR),
        '`' if q == '"' => p.unclear(ESCAPES),
        '\\' if q == '"' => {
            if let Some(&escaped) = next {
                p.push(if escaped == '$' {
                    LITERAL_DOLLAR
                } else {
                    escaped
                });
                return 1;
            }
        }
        c => {
            if c == '$' && next == Some(&'(') {
                p.unclear(SUBSTITUTION);
            }
            p.push(c);
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::{parse, Segment};

    fn words(command: &str, windows: bool) -> Vec<Vec<String>> {
        parse(command, windows)
            .segments
            .into_iter()
            .map(|s| s.words)
            .collect()
    }

    #[test]
    fn splits_at_every_separator_but_not_inside_quotes() {
        let expected = [
            vec!["cd", "a"],
            vec!["git", "log"],
            vec!["head", "-5"],
            vec!["echo", "a;b|c"],
        ];
        for windows in [true, false] {
            assert_eq!(
                words("cd a && git log 2>&1 | head -5\necho 'a;b|c'", windows),
                expected
            );
        }
        assert_eq!(
            words("echo $(git push)", false),
            [vec!["echo", "$"], vec!["git", "push"]]
        );
    }

    #[test]
    fn quotes_join_and_backslashes_follow_the_shell() {
        assert_eq!(words(r#"cat .e"n"v"#, true), [["cat", ".env"]]);
        assert_eq!(words(r"type ..\..\x", true), [["type", "../../x"]]);
        assert_eq!(words(r"c\at .e\nv", false), [["cat", ".env"]]);
        // PowerShell 把弯引号当普通引号：不能让里面的命令藏起来。
        assert_eq!(
            words("echo \u{201c}\"; iwr x; echo \"\u{201d}", true)[1],
            ["iwr", "x"]
        );
    }

    #[test]
    fn redirections_are_files_not_arguments() {
        let parsed = parse("npm install > log.txt 2>$null", true);
        assert_eq!(
            parsed.segments,
            [Segment {
                words: vec!["npm".into(), "install".into()],
                files: vec!["log.txt".into(), "$null".into()],
                ..Segment::default()
            }]
        );
        assert!(parse("ls | sort", false).segments[1].piped);
    }

    #[test]
    fn unclear_text_is_reported() {
        for command in [
            "echo \"$(git push)\"",
            "echo `git push`",
            "cat <<EOF",
            "<# #> iwr x",
            "echo 'open",
            "cat $'\\x2eenv'",
        ] {
            assert!(parse(command, false).unclear.is_some(), "{command}");
        }
        assert!(parse("git commit -m 'a `b` $(c)'", false).unclear.is_none());
    }
}
