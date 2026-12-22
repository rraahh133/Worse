//! What each program may do on its own. A list of programs known to be harmless in a project, not a list of bad
//! ones: anything else waits for the user.

use super::paths::{BUILD_VARIABLES, CHANGE_DIR};
use super::tables::{has, ACTS, MACHINE_WIDE, MODULES, PLAIN, READERS, SCRIPT_TOOLS};
use super::words::Segment;
use super::Verdict;

pub(super) const RUN: Verdict = Verdict::Run;
pub(super) const INLINE: Verdict = Verdict::Confirm("runs code from the command line");
pub(super) const UNKNOWN: Verdict = Verdict::Confirm("runs a program Harness does not know");
pub(super) const INSTALLS: Verdict = Verdict::Confirm("installs software");
pub(super) const PUBLISHES: Verdict = Verdict::Confirm("publishes or deploys");
/// Also said of a wildcard that names every file.
pub(super) const EVERY: Verdict =
    Verdict::Confirm("reads every file, secret ones too (the search tool skips those)");
const WIPES: Verdict = Verdict::Dangerous("deleting the home folder or a whole disk is never run");

/// Shell words in front of a command.
const KEYWORDS: &[&str] = &[
    "!", "command", "do", "done", "elif", "else", "fi", "finally", "if", "nice", "nohup", "then",
    "time", "try", "until", "while",
];

/// Options of harmless programs that start another one.
const RUN_ANOTHER: &[&str] = &["--compress-program", "--eval", "--pager"];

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

/// One of the long options `names`, also shortened: git, GNU programs and npm take `--upload-pa` for
/// `--upload-pack`.
pub(super) fn long(args: &[&str], names: &[&str]) -> bool {
    args.iter().any(|a| {
        let given = a.split('=').next().unwrap_or_default();
        given.len() > 3
            && names
                .iter()
                .any(|n| given.starts_with(n) || n.starts_with(given))
    })
}

/// Programs whose output is a list of files; PowerShell opens each one when it is piped into a reader.
pub(super) fn lists_files(program: &str) -> bool {
    has(
        "get-childitem gci ls dir find fd get-item gi resolve-path rvpa",
        program,
    )
}

/// The verdict on one command. `listed`: a command before it in the same statement lists files.
pub(super) fn judge(program: &str, segment: &Segment, listed: bool, windows: bool) -> Verdict {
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
    let another = long(&args, RUN_ANOTHER) || starts(&args, &["-wrapper"]);
    if another || program == "cmake" && any(&args, &["-E"]) {
        return Verdict::Confirm("runs another program");
    }
    if has(READERS, program) {
        return reader(program, segment, &args, listed, windows);
    }
    if let Some(verdict) = super::builders::judge(program, &args, sub) {
        return verdict;
    }
    match program {
        "git" => super::git::judge(&args),
        // `gps | % Kill` 会对每个对象调用方法。
        "foreach-object" | "%" => {
            let names = args.iter().filter(|a| !a.starts_with('-'));
            let plain = |a: &&&str| a.bytes().all(|b| b.is_ascii_digit()) || is_property(a);
            if names.clone().count() == names.filter(plain).count() {
                RUN
            } else {
                Verdict::Confirm("calls a method on every object")
            }
        }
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
        _ if interpreter(program) => script(program, &args, sub),
        _ if has(PLAIN, program) || has(SCRIPT_TOOLS, program) => RUN,
        _ if first.strip_prefix("$_.").is_some_and(is_property) => RUN,
        // 项目里的脚本和 `node x.js` 一样可以运行；项目外的由路径检查拦下。
        _ if first.contains('/') && !first.contains('$') => RUN,
        _ => UNKNOWN,
    }
}

/// `Name` of `$_.Name` in a script block; methods such as `Delete` are not on the list.
fn is_property(name: &str) -> bool {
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
    known.contains(&name.to_lowercase().as_str())
}

fn reader(program: &str, segment: &Segment, args: &[&str], listed: bool, windows: bool) -> Verdict {
    let search = matches!(
        program,
        "grep" | "egrep" | "fgrep" | "rg" | "findstr" | "select-string" | "sls"
    );
    // Get-Content 把管道里的每一行当成文件路径。
    let paths_in = matches!(program, "gc" | "get-content" | "type") || windows && program == "cat";
    let names_file = args.iter().any(|a| !a.starts_with('-')) || !segment.files.is_empty();
    if segment.group
        || !names_file && (!segment.piped || paths_in)
        || segment.piped && listed && (search || !names_file)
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
    let recursive = match program {
        "findstr" => args.iter().any(|a| {
            // `/sin` 是 `/s /i /n`；`/f:` 从文件里读文件名。
            let flags = a.split(':').next().unwrap_or_default().to_lowercase();
            flags.starts_with(['/', '-']) && flags.contains(['s', 'f'])
        }),
        _ => {
            short(args, "rRd")
                || long(
                    args,
                    &["--recursive", "--dereference-recursive", "--directories"],
                )
        }
    };
    if recursive && (program == "findstr" || program.ends_with("grep")) {
        return EVERY;
    }
    let env = |a: &&str| a.to_lowercase().contains("env");
    if matches!(program, "jq" | "yq") && args.iter().any(env) {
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
        Some(file) if file.contains("://") || file.starts_with("data:") => INLINE,
        Some(file) if !file.starts_with('-') && (file.contains('.') || file.contains('/')) => RUN,
        None if any(args, &["--test"]) => RUN,
        _ => INLINE,
    }
}
