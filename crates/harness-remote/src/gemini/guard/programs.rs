//! What each program may do on its own. A list of programs known to be harmless in a project, not a list of bad
//! ones: anything else waits for the user.

use super::paths::{BUILD_VARIABLES, CHANGE_DIR};
use super::tables::{has, ACTS, BUILDS, MACHINE_WIDE, MODULES, PLAIN, READERS, SCRIPT_TOOLS};
use super::words::Segment;
use super::Verdict;

const RUN: Verdict = Verdict::Run;
const INLINE: Verdict = Verdict::Confirm("runs code from the command line");
const UNKNOWN: Verdict = Verdict::Confirm("runs a program Harness does not know");
const INSTALLS: Verdict = Verdict::Confirm("installs software");
const PUBLISHES: Verdict = Verdict::Confirm("publishes or deploys");
const WIPES: Verdict = Verdict::Dangerous("deleting the home folder or a whole disk is never run");

/// Shell words in front of a command.
const KEYWORDS: &[&str] = &[
    "!", "command", "do", "done", "elif", "else", "fi", "finally", "if", "nice", "nohup", "then",
    "time", "try", "until", "while",
];

/// Options of harmless programs that start another one.
const RUN_ANOTHER: &[&str] = &["--compress-program", "--eval", "--pager", "-wrapper"];

/// Program name as it is looked up: no folder, no Windows extension, lower case.
pub(super) fn name(segment: &Segment) -> String {
    let word = segment.words.first().map_or("", String::as_str);
    let base = word.rsplit('/').next().unwrap_or_default().to_lowercase();
    for ext in [".exe", ".cmd", ".bat", ".com", ".ps1"] {
        if let Some(stem) = base.strip_suffix(ext) {
            return stem.to_owned();
        }
    }
    base
}

/// Drops keywords, wrappers and harmless `NAME=value` in front of the program.
pub(super) fn strip(segment: &mut Segment) -> Verdict {
    let mut worst = RUN;
    while let Some(first) = segment.words.first() {
        let lower = first.to_lowercase();
        let setting = lower.trim_start_matches("$env:").split_once('=');
        let mut used = 1;
        if let Some((name, _)) = setting.filter(|(name, _)| {
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        }) {
            if !BUILD_VARIABLES.contains(&name) {
                worst = Verdict::Confirm("sets an environment variable");
            }
        } else if lower == "timeout" && segment.words.len() > 2 {
            used = 2;
        } else if !KEYWORDS.contains(&lower.as_str()) {
            break;
        }
        segment.words.drain(..used);
    }
    worst
}

pub(super) fn any(args: &[&str], wanted: &[&str]) -> bool {
    args.iter().any(|a| wanted.contains(a))
}

/// A cluster of short options (`-rf`) with one of `letters`.
pub(super) fn short(args: &[&str], letters: &str) -> bool {
    args.iter().any(|a| {
        a.strip_prefix('-')
            .is_some_and(|f| !f.starts_with('-') && f.contains(|c| letters.contains(c)))
    })
}

pub(super) fn starts(args: &[&str], prefixes: &[&str]) -> bool {
    args.iter()
        .any(|a| prefixes.iter().any(|p| a.starts_with(p)))
}

/// The verdict on one command; `before` is the program that pipes into it.
pub(super) fn judge(program: &str, segment: &Segment, before: Option<&str>) -> Verdict {
    let Some(first) = segment.words.first() else {
        return RUN;
    };
    let args: Vec<&str> = segment.words[1..].iter().map(String::as_str).collect();
    let sub = args.iter().copied().find(|a| !a.starts_with(['-', '+']));
    let sub = sub.unwrap_or_default();
    if first.starts_with('#') || CHANGE_DIR.contains(&program) {
        return RUN;
    }
    if let Some((_, why)) = MACHINE_WIDE.iter().find(|(names, _)| has(names, program)) {
        return Verdict::Dangerous(why);
    }
    if let Some((_, why)) = ACTS.iter().find(|(names, _)| has(names, program)) {
        return Verdict::Confirm(why);
    }
    if starts(&args, RUN_ANOTHER) || program == "cmake" && any(&args, &["-E"]) {
        return Verdict::Confirm("runs another program");
    }
    if has(READERS, program) {
        return reader(program, segment, &args, before);
    }
    match program {
        "git" => super::git::judge(&args),
        "cargo" => cargo(&args, sub),
        "npm" | "pnpm" | "yarn" | "bun" => packages(program, &args, sub),
        "npx" | "bunx" if has(SCRIPT_TOOLS, sub) => RUN,
        "npx" | "bunx" => Verdict::Confirm("downloads and runs a package"),
        "rm" | "del" | "erase" | "rd" | "rmdir" | "remove-item" | "ri" => {
            remove(program, &args, segment.group)
        }
        "find" if starts(&args, &["-exec", "-ok", "-delete", "-fprint", "-fls"]) => {
            Verdict::Confirm("runs a program or deletes for every file found")
        }
        "fd" if any(&args, &["--exec", "--exec-batch"]) || short(&args, "xX") => {
            Verdict::Confirm("runs a program for every file found")
        }
        "sed" if !sed_only_edits(&args) => INLINE,
        "find" | "fd" | "sed" => RUN,
        "awk" | "gawk" if starts(&args, &["-f", "-v", "-i", "--"]) => INLINE,
        "awk" | "gawk" => {
            let script = args.join(" ");
            let runs = ["system", "getline", "|", ">", "@", "ENVIRON"];
            if runs.iter().any(|r| script.contains(r)) {
                INLINE
            } else {
                RUN
            }
        }
        "go" if ["install", "get"].contains(&sub) || args.iter().any(|a| a.contains('@')) => {
            INSTALLS
        }
        "go" | "dotnet" if has(MODULES, sub) => RUN,
        _ if interpreter(program) => script(program, &args, sub),
        _ if has(BUILDS, program) => build(&args),
        _ if has(PLAIN, program) || has(SCRIPT_TOOLS, program) => RUN,
        _ if first.starts_with("$_.") => property(first),
        // 项目里的脚本和 `node x.js` 一样可以运行；项目外的由路径检查拦下。
        _ if first.contains('/') && !first.contains('$') => RUN,
        _ => UNKNOWN,
    }
}

/// `$_.Name` in a script block; methods such as `Delete` are not on the list.
fn property(word: &str) -> Verdict {
    let name = word.trim_start_matches("$_.").to_lowercase();
    let known = [
        "basename",
        "count",
        "directoryname",
        "extension",
        "filename",
        "fullname",
        "lastwritetime",
        "length",
        "line",
        "linenumber",
        "name",
        "path",
        "psiscontainer",
    ];
    if known.contains(&name.as_str()) {
        RUN
    } else {
        UNKNOWN
    }
}

fn reader(program: &str, segment: &Segment, args: &[&str], before: Option<&str>) -> Verdict {
    const EVERY: Verdict =
        Verdict::Confirm("reads every file, secret ones too (the search tool skips those)");
    let search = matches!(
        program,
        "grep" | "egrep" | "fgrep" | "rg" | "findstr" | "select-string" | "sls"
    );
    let listed = before.is_some_and(|b| {
        matches!(
            b,
            "get-childitem" | "gci" | "ls" | "dir" | "find" | "fd" | "get-item" | "gi"
        )
    });
    let names_file = args.iter().any(|a| !a.starts_with('-')) || !segment.files.is_empty();
    if segment.group
        || !names_file && !segment.piped
        || listed && (search || !names_file)
        || args.iter().any(|a| a.contains("$_"))
    {
        return EVERY;
    }
    if program == "rg" {
        let wide = starts(
            args,
            &[
                "--hidden",
                "--no-ignore",
                "--unrestricted",
                "--pre",
                "--glob",
                "--iglob",
            ],
        );
        return if wide || short(args, "ug.") {
            EVERY
        } else {
            RUN
        };
    }
    let recursive = args.iter().any(|a| {
        let a = a.to_lowercase();
        a.starts_with("--recurs") || a.starts_with("--dereference-rec") || a == "/s"
    });
    if search && (recursive || program.ends_with("grep") && short(args, "rR")) {
        return EVERY;
    }
    if program == "jq" && args.iter().any(|a| a.contains("env")) {
        return Verdict::Confirm("reads environment variables");
    }
    RUN
}

fn remove(program: &str, args: &[&str], group: bool) -> Verdict {
    let everything = |a: &str| {
        let a = a.to_lowercase();
        let a = a.trim_end_matches(['*', '/']);
        a.is_empty()
            || ["~", "$home", "$env:userprofile"].contains(&a)
            || (a.len() == 2 && a.ends_with(':'))
    };
    if any(args, &["--no-preserve-root"])
        || args
            .iter()
            .any(|a| !a.starts_with('-') && *a != "*" && everything(a))
    {
        return WIPES;
    }
    let one_by_one = args.iter().all(|a| {
        matches!(*a, "-f" | "--force" | "--")
            || (!a.starts_with(['-', '/']) && !a.contains(['*', '?']))
    });
    // 没有参数时，要删的文件来自管道或括号里的命令。
    if one_by_one && !args.is_empty() && !group && matches!(program, "rm" | "del" | "erase") {
        RUN
    } else {
        Verdict::Confirm("deletes files or folders")
    }
}

/// Only prints lines or substitutes text; GNU `sed` can also run programs (`e`) and write files (`w`).
fn sed_only_edits(args: &[&str]) -> bool {
    let options = |a: &&str| {
        matches!(
            *a,
            "-n" | "-i" | "-E" | "-r" | "-s" | "-ni" | "-nE" | "-i.bak"
        )
    };
    if args.iter().any(|a| a.starts_with('-') && !options(a)) {
        return false;
    }
    let Some(script) = args.iter().find(|a| !options(a)) else {
        return false;
    };
    let prints = script.ends_with('p')
        && script[..script.len() - 1]
            .bytes()
            .all(|b| b.is_ascii_digit() || b",$".contains(&b));
    let mut chars = script.chars();
    let substitutes = chars.next() == Some('s')
        && chars.next().is_some_and(|mark| {
            !mark.is_alphanumeric()
                && script.matches(mark).count() == 3
                && !script.contains(['\n', ';'])
                && script
                    .rsplit(mark)
                    .next()
                    .is_some_and(|flags| flags.chars().all(|c| "gip0123456789I".contains(c)))
        });
    prints || substitutes
}

fn cargo(args: &[&str], sub: &str) -> Verdict {
    if starts(args, &["--config", "-Z"]) {
        return Verdict::Confirm("changes how cargo runs programs");
    }
    match sub {
        "publish" | "yank" | "owner" | "login" => PUBLISHES,
        "install" | "add" => INSTALLS,
        "" => RUN,
        _ if has(MODULES, sub) => RUN,
        _ => UNKNOWN,
    }
}

fn packages(program: &str, args: &[&str], sub: &str) -> Verdict {
    let names = args.iter().skip_while(|a| **a != sub).skip(1);
    let names = names.filter(|a| !a.starts_with('-')).count();
    match sub {
        "" | "test" | "t" | "start" | "ci" | "ls" | "list" | "outdated" | "why" | "audit"
        | "view" => RUN,
        "install" | "i" if names == 0 && !any(args, &["-g", "--global"]) => RUN,
        "install" | "i" | "add" | "global" | "update" | "upgrade" | "up" => INSTALLS,
        "run" | "run-script" => build(args),
        "build" | "lint" | "check" | "typecheck" | "format" | "dev" if program != "npm" => RUN,
        "exec" | "dlx" | "x" | "create" | "init" => {
            Verdict::Confirm("downloads and runs a package")
        }
        _ if program == "bun" && sub.contains('.') => RUN,
        _ => UNKNOWN,
    }
}

/// Build tools and named scripts run what the project says, except when the target publishes.
fn build(args: &[&str]) -> Verdict {
    let publishes = args.iter().filter(|a| !a.starts_with('-')).any(|a| {
        let a = a.to_lowercase();
        let first = a.split([':', '-', '_']).next().unwrap_or_default();
        ["publish", "deploy", "upload", "install", "uninstall"].contains(&first)
            || a.rsplit(':')
                .next()
                .is_some_and(|l| l.starts_with("publish") || l.starts_with("deploy"))
    });
    if publishes {
        PUBLISHES
    } else {
        RUN
    }
}

fn interpreter(program: &str) -> bool {
    let stem = program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    matches!(
        stem,
        "node"
            | "python"
            | "py"
            | "ruby"
            | "perl"
            | "php"
            | "deno"
            | "tsx"
            | "ts-node"
            | "lua"
            | "bash"
            | "sh"
            | "zsh"
            | "dash"
            | "powershell"
            | "pwsh"
    )
}

/// An interpreter may run a script file of the project (or a known module), not code from an argument or a pipe.
fn script(program: &str, args: &[&str], sub: &str) -> Verdict {
    if args.len() == 1 && matches!(args[0], "--version" | "-v" | "-V") {
        return RUN;
    }
    if program.starts_with("deno") {
        return if ["test", "check", "lint", "fmt"].contains(&sub) {
            RUN
        } else {
            INLINE
        };
    }
    let mut rest = args;
    loop {
        let lower = rest.first().map(|a| a.to_lowercase()).unwrap_or_default();
        match (lower.as_str(), rest) {
            (
                "-u" | "-b" | "--test" | "--watch" | "-noprofile" | "-noninteractive" | "-nologo"
                | "-file",
                [_, tail @ ..],
            )
            | ("-executionpolicy" | "-ep", [_, _, tail @ ..]) => rest = tail,
            ("-m", [_, module, ..]) => {
                return if has(MODULES, module) || has(SCRIPT_TOOLS, module) {
                    RUN
                } else {
                    INLINE
                };
            }
            _ => break,
        }
    }
    match rest.first() {
        Some(file) if !file.starts_with('-') && (file.contains('.') || file.contains('/')) => RUN,
        None if any(args, &["--test"]) => RUN,
        _ => INLINE,
    }
}
