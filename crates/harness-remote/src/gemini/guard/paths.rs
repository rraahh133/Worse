//! Paths a command names: secrets, places outside the project, variables that hide a path.

use std::path::Path;

use super::names::{parts, secret, short_name};
use super::programs::EVERY;
use super::tables::{has, READERS};
use super::words::{Segment, LITERAL_DOLLAR};
use super::Verdict;

/// Programs whose first plain argument is a pattern or a script, not a path.
const PATTERN_FIRST: &[&str] = &[
    "grep",
    "egrep",
    "fgrep",
    "rg",
    "findstr",
    "select-string",
    "sls",
    "sed",
    "awk",
    "jq",
];
/// Variables without secrets or paths outside the project.
const PLAIN_VARIABLES: &[&str] = &["null", "true", "false", "_", "lastexitcode", "pwd"];
/// Environment variables a command may set for the program it starts.
pub(super) const BUILD_VARIABLES: &[&str] = &[
    "ci",
    "cargo_incremental",
    "debug",
    "force_color",
    "lang",
    "lc_all",
    "no_color",
    "node_env",
    "port",
    "pythonunbuffered",
    "rust_backtrace",
    "rust_log",
    "tz",
];
/// Programs that change the working folder.
pub(super) const CHANGE_DIR: &[&str] = &[
    "cd",
    "chdir",
    "pushd",
    "push-location",
    "set-location",
    "sl",
];
/// PowerShell drives and providers that are not the file system, or reach it past the check of the path:
/// `Set-Content function:Get-Date …` replaces a command, `FileSystem::C:/x` is a file outside the project.
const DRIVES: &[&str] = &[
    "alias:",
    "cert:",
    "env:",
    "function:",
    "hkcu:",
    "hklm:",
    "registry:",
    "temp:",
    "variable:",
    "wsman:",
    "certificate::",
    "environment::",
    "filesystem::",
];
/// Compilers, whose `-Isrc/x` holds a path right after one letter.
const COMPILERS: &str = "gcc g++ cl clang rustc javac";
const DEVICES: &[&str] = &["/dev/null", "/dev/stdin", "/dev/stdout", "/dev/stderr"];

/// A `$variable` in `word` that can hide a path or a key.
fn variable(word: &str) -> Verdict {
    for (at, _) in word.match_indices('$') {
        let rest = word[at + 1..].trim_start_matches('{');
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect::<String>()
            .to_lowercase();
        if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        if name == "env" {
            let inner = rest[3..].trim_start_matches(':').to_lowercase();
            let name = inner.split('=').next().unwrap_or_default();
            if at == 0 && BUILD_VARIABLES.contains(&name) {
                continue;
            }
            return Verdict::Confirm("uses environment variables, which can hold keys");
        }
        if !PLAIN_VARIABLES.contains(&name.as_str()) {
            return Verdict::Confirm("uses a variable Harness cannot check");
        }
    }
    let lower = word.to_lowercase();
    let drive = parts(&lower).into_iter().any(|part| {
        DRIVES.iter().any(|d| {
            part.strip_prefix(d).is_some_and(|rest| {
                let text = rest.starts_with(char::is_whitespace);
                !text && (part == lower || !rest.is_empty())
            })
        })
    });
    // `filesystem::c:/x`：驱动器后面还有路径，所以也要看整个词。
    if drive
        || lower.contains("filesystem::")
        || lower.contains("::") && lower.contains("environment")
    {
        return Verdict::Confirm(
            "uses a PowerShell drive: variables, functions, registry or files elsewhere",
        );
    }
    Verdict::Run
}

/// Index of the pattern or script argument, which is not a path. Only when nothing before it is an option that
/// takes a value or a file.
fn pattern_index(program: &str, words: &[String]) -> Option<usize> {
    if !PATTERN_FIRST.contains(&program) {
        return None;
    }
    let simple = |w: &str| {
        w.strip_prefix('-').is_some_and(|f| {
            !f.is_empty() && f.bytes().all(|b| b"cEFhHiIlLnoPqrRsvwx".contains(&b))
        })
    };
    let mut at = 1;
    while words.get(at).is_some_and(|w| simple(w)) {
        at += 1;
    }
    words.get(at).filter(|w| !w.starts_with('-')).map(|_| at)
}

/// Where the command works, followed through its `cd`s.
pub(super) struct Place<'a> {
    root: &'a Path,
    /// `root` as compared below: `/` separators, lower case on Windows.
    top: String,
    windows: bool,
    /// Folders below the root.
    cwd: Vec<String>,
    /// A `cd` may not last or may not have run, so `..` is judged from the root.
    unsure: bool,
    /// Only `cd`s so far.
    leading: bool,
}

impl<'a> Place<'a> {
    pub(super) fn new(root: &'a Path, windows: bool, unsure: bool) -> Self {
        let mut place = Self {
            root,
            top: String::new(),
            windows,
            cwd: Vec::new(),
            unsure,
            leading: true,
        };
        let top = place.compare(&root.to_string_lossy());
        let top = top.strip_prefix("//?/").unwrap_or(&top);
        top.trim_end_matches('/').clone_into(&mut place.top);
        place
    }

    fn compare(&self, path: &str) -> String {
        if self.windows {
            path.replace('\\', "/").to_lowercase()
        } else {
            path.to_owned()
        }
    }

    /// `path` below the root as folder names, `None` when it leaves the project.
    fn resolve(&self, path: &str) -> Option<Vec<String>> {
        let path = self.compare(path);
        let bytes = path.as_bytes();
        let drive = bytes.len() > 1 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
        let (mut out, rest) = if path.starts_with('~') {
            return None;
        } else if path.starts_with('/') || (self.windows && drive) {
            // 根目录按路径段比较："D:/proj2" 不在 "D:/proj" 里。
            let rest = path.strip_prefix(&self.top)?;
            if !rest.is_empty() && !rest.starts_with('/') {
                return None;
            }
            (Vec::new(), rest)
        } else if self.unsure {
            (Vec::new(), path.as_str())
        } else {
            (self.cwd.clone(), path.as_str())
        };
        for part in rest.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    out.pop()?;
                }
                name => out.push(name.to_owned()),
            }
        }
        Some(out)
    }

    fn outside(&self, word: &str) -> bool {
        let lower = word.to_lowercase();
        if lower.starts_with("file:") {
            return true;
        }
        if DEVICES.contains(&lower.as_str()) {
            return false;
        }
        // `/s`、`/ad`、`/c:x` 是 Windows 程序的开关，不是路径。
        if self.windows
            && word.starts_with('/')
            && !word[1..].contains('/')
            && word[1..].split(':').next().is_some_and(|f| f.len() <= 3)
        {
            return word == "/";
        }
        // `-I/usr/include`：选项后面直接跟着绝对路径。
        let path = match word.strip_prefix('-') {
            Some(flag) => flag.get(1..).unwrap_or_default(),
            None => word,
        };
        self.resolve(path).is_none()
    }

    /// `cp -rt/etc`: a path right after several short options.
    fn clustered(&self, program: &str, word: &str) -> bool {
        let Some(flags) = word.strip_prefix('-').filter(|_| !self.windows) else {
            return false;
        };
        let letters = flags.bytes().take_while(u8::is_ascii_alphabetic).count();
        !has(COMPILERS, program) && (1..=letters).any(|at| self.resolve(&flags[at..]).is_none())
    }

    /// `path` without the project folder in front, so the folder's own name does not count.
    fn below<'w>(&self, word: &'w str) -> &'w str {
        let same = word
            .get(..self.top.len())
            .is_some_and(|head| !head.is_empty() && self.compare(head) == self.top);
        if same {
            &word[self.top.len()..]
        } else {
            word
        }
    }

    /// Follows `cd dir`. A folder that does not exist leaves the place unchanged, as the shell does.
    fn enter(&mut self, dir: &str) -> Verdict {
        let next = self.resolve(dir);
        // `false && cd x` 不会真的进入 x：只有开头的 cd 才算数。
        self.unsure |= !self.leading;
        match next {
            Some(next) if self.root.join(next.join("/")).is_dir() => {
                self.cwd = next;
                Verdict::Run
            }
            Some(_) => Verdict::Run,
            None => Verdict::Confirm("works outside the project folder"),
        }
    }

    /// The verdict on every path `segment` names.
    pub(super) fn check(&mut self, program: &str, segment: &Segment) -> Verdict {
        let skip = pattern_index(program, &segment.words);
        let all: Vec<&str> = segment.words.iter().map(String::as_str).collect();
        // 提交说明里可以提到任何文件名；别的子命令的 `-m` 后面不是说明（`git show -m HEAD:.env`）。
        let messages = program == "git"
            && super::git::command(all.get(1..).unwrap_or_default())
                .first()
                .is_some_and(|sub| has("commit merge tag stash notes", sub));
        let message = |at: usize| {
            messages
                && (segment.words[at].starts_with("--message=")
                    || at > 0
                        && matches!(segment.words[at - 1].as_str(), "-m" | "-am" | "--message"))
        };
        let mut worst = Verdict::Run;
        let words = segment.words.iter().enumerate();
        let plain = words
            .filter(|(at, _)| Some(*at) != skip && !message(*at))
            .map(|(_, word)| word);
        for word in plain.chain(&segment.files) {
            worst = worst.max(variable(word));
            let word = word.replace(LITERAL_DOLLAR, "$");
            for part in parts(self.below(&word)) {
                worst = worst.max(secret(part));
                let last = part.rsplit('/').next().unwrap_or_default();
                if has(READERS, program) && !last.is_empty() && last.bytes().all(|b| b == b'*') {
                    worst = worst.max(EVERY);
                }
                if self.windows && program != "git" && short_name(part) {
                    worst = worst.max(Verdict::Confirm("uses the short name of a file"));
                }
                if part.split('/').any(|dir| dir.eq_ignore_ascii_case(".git")) {
                    worst = worst.max(Verdict::Confirm("touches Git's own files"));
                }
            }
            let whole = word.as_str();
            if parts(whole)
                .into_iter()
                .any(|part| (part != "/" || whole == "/") && self.outside(part))
                || self.clustered(program, whole)
            {
                worst = worst.max(Verdict::Confirm("works outside the project folder"));
            }
        }
        if !CHANGE_DIR.contains(&program) {
            self.leading = false;
            return worst;
        }
        let dir = segment.words.iter().skip(1).find(|w| !w.starts_with('-'));
        worst.max(dir.map_or(
            Verdict::Confirm("changes to a folder Harness cannot check"),
            |dir| self.enter(dir),
        ))
    }
}
