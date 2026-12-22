//! Package managers, compilers and build tools: they may run what the project says, not a program or a download
//! named by an option.

use super::paths::BUILD_VARIABLES;
use super::programs::{any, long, starts, INLINE, INSTALLS, PUBLISHES, RUN, UNKNOWN};
use super::tables::{has, BUILDS, MODULES, SCRIPT_TOOLS};
use super::Verdict;

const SWAPS: Verdict = Verdict::Confirm("an option starts another program or changes what runs");
const FETCHES: Verdict = Verdict::Confirm("downloads and runs a package");

/// Settings of `dotnet` and `MSBuild`, and test filters, that are not commands.
const PROPERTIES: &str =
    "configuration platform version versionprefix versionsuffix treatwarningsaserrors \
     nowarn runtimeidentifier selfcontained publishsinglefile debugtype targetframework name \
     fullyqualifiedname displayname category testcategory priority";

/// The verdict on `program`, `None` when it is not one of these.
pub(super) fn judge(program: &str, args: &[&str], sub: &str) -> Option<Verdict> {
    // `--` 之后的参数交给项目自己的脚本，不是这个工具的选项。
    let own = args.split(|a| *a == "--").next().unwrap_or_default();
    let runs_code = has("cargo npm pnpm yarn bun npx bunx", program) || has(BUILDS, program);
    if runs_code && own.iter().any(|a| a.contains("://")) {
        return Some(Verdict::Confirm("takes code or packages from the internet"));
    }
    Some(match program {
        "cargo" => cargo(own, sub),
        "npm" | "pnpm" | "yarn" | "bun" => packages(program, own, sub),
        "npx" | "bunx" => npx(own, sub),
        "go" if ["install", "get"].contains(&sub) || args.iter().any(|a| a.contains('@')) => {
            INSTALLS
        }
        "go" if go_swaps(own) => SWAPS,
        "dotnet" if !own.iter().all(|a| plain_property(a)) => SWAPS,
        "go" | "dotnet" if has(MODULES, sub) => RUN,
        "rustc" | "gcc" | "g++" | "cl" | "clang" | "java" | "javac" => compiler(args),
        _ if has(BUILDS, program) => build(program, args),
        _ => return None,
    })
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
    let swapping = [
        "--call",
        "--git",
        "--globalconfig",
        "--init-module",
        "--node-gyp",
        "--node-options",
        "--registry",
        "--script-shell",
        "--shell",
        "--userconfig",
    ];
    if long(args, &swapping) || starts(args, &["--config.", "--@"]) {
        return SWAPS;
    }
    if program == "bun" {
        let known = |a: &&str| matches!(*a, "--watch" | "--hot" | "--bun" | "--silent");
        let inline = any(args, &["-e", "-p", "-r", "--print"])
            || starts(args, &["--preload", "--import"])
            || !args.iter().take_while(|a| **a != sub).all(known);
        if inline && !sub.is_empty() {
            return INLINE;
        }
    }
    let names = args.iter().skip_while(|a| **a != sub).skip(1);
    let names = names.filter(|a| !a.starts_with('-')).count();
    match sub {
        "" | "test" | "t" | "start" | "ci" | "ls" | "list" | "outdated" | "why" | "audit"
        | "view" => RUN,
        "install" | "i" if names == 0 && !any(args, &["-g", "--global"]) => RUN,
        "install" | "i" | "add" | "global" | "update" | "upgrade" | "up" => INSTALLS,
        "run" | "run-script" => named(args),
        "build" | "lint" | "check" | "typecheck" | "format" | "dev" if program != "npm" => RUN,
        "exec" | "dlx" | "x" | "create" | "init" => FETCHES,
        _ if program == "bun" && sub.contains('.') => RUN,
        _ => UNKNOWN,
    }
}

/// `npx --package=other eslint` runs the `eslint` of another package, so only harmless options may come first.
fn npx(args: &[&str], sub: &str) -> Verdict {
    let known = |a: &&str| matches!(*a, "-y" | "--yes" | "--no" | "--no-install" | "--bun");
    if has(SCRIPT_TOOLS, sub) && args.iter().take_while(|a| **a != sub).all(known) {
        RUN
    } else {
        FETCHES
    }
}

fn go_swaps(args: &[&str]) -> bool {
    args.iter().any(|a| {
        let name = a.trim_start_matches('-');
        a.contains("extld")
            || a.starts_with('-')
                && ["exec", "toolexec", "vettool"]
                    .iter()
                    .any(|n| name.starts_with(n))
    })
}

/// `-p:Name=value`: some properties are commands (`PreBuildEvent`, `RunCommand`).
fn plain_property(arg: &str) -> bool {
    arg.split([';', ',']).all(|part| {
        let Some((head, _)) = part.split_once('=') else {
            return true;
        };
        let head = head.to_lowercase();
        let name = head.rsplit(':').next().unwrap_or_default();
        head.starts_with("--") && !head.starts_with("--p")
            || has(PROPERTIES, name.trim_start_matches(['-', '/']))
    })
}

fn compiler(args: &[&str]) -> Verdict {
    let swapping = ["linker", "fuse-ld", "ld-path", "-XX:On", "-J-"];
    if args.iter().any(|a| swapping.iter().any(|s| a.contains(s))) {
        SWAPS
    } else {
        RUN
    }
}

fn build(program: &str, args: &[&str]) -> Verdict {
    let swapping = [
        "--command",
        "--run_under",
        "--shell",
        "--shell_executable",
        "--workspace_status_command",
        "--wrapper",
    ];
    let odd = |a: &&str| match program {
        "msbuild" => !plain_property(a),
        // `make SHELL=x`、`make -f -`：命令行可以换掉 shell 或整个 Makefile。
        "make" => {
            matches!(*a, "-" | "-f-" | "--file=-" | "--makefile=-")
                || a.split_once('=').is_some_and(|(name, value)| {
                    !name.starts_with('-')
                        && !BUILD_VARIABLES.contains(&name.to_lowercase().as_str())
                        && !value.bytes().all(|b| b.is_ascii_digit())
                })
        }
        "cmake" | "ctest" => {
            program == "ctest" && a.starts_with("--build-")
                || ["COMPILER", "LAUNCHER", "MAKE_PROGRAM"]
                    .iter()
                    .any(|n| a.contains(n))
        }
        "mvn" | "mvnw" => !a.starts_with('-') && a.contains(':') || a.starts_with("-Dexec."),
        "nx" | "turbo" => *a == "exec",
        _ => false,
    };
    if long(args, &swapping) || args.iter().any(odd) {
        SWAPS
    } else {
        named(args)
    }
}

/// Named scripts and targets run what the project says, except when the name says it publishes.
fn named(args: &[&str]) -> Verdict {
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
