//! What `git` may do on its own: look, stage, commit, switch branches and fetch from `origin`.

use super::programs::{any, long, short, starts};
use super::Verdict;

const RUN: Verdict = Verdict::Run;
const FORCE_PUSH: Verdict = Verdict::Dangerous("force pushes are never run");

/// `args` from the subcommand on.
pub(super) fn command<'a, 'b>(args: &'a [&'b str]) -> &'a [&'b str] {
    let mut rest = args;
    // `-c` 可以设置会运行程序的配置（pager、alias、hooks），只跳过无害的全局选项。
    while let ["-C", _, tail @ ..] | ["--no-pager" | "--no-optional-locks" | "-P", tail @ ..] = rest
    {
        rest = tail;
    }
    rest
}

pub(super) fn judge(args: &[&str]) -> Verdict {
    let [sub, args @ ..] = command(args) else {
        return RUN;
    };
    let lists = args
        .iter()
        .all(|a| matches!(*a, "-v" | "-vv" | "-a" | "-r" | "-l" | "--list" | "--all"));
    let programs = [
        "--upload-pack",
        "--receive-pack",
        "--exec",
        "--open-files-in-pager",
        "--ext-diff",
        "--no-index",
    ];
    if long(args, &programs) || starts(args, &["-O"]) {
        return Verdict::Confirm("runs another program");
    }
    let throws = Verdict::Confirm("can throw away uncommitted work");
    match *sub {
        "push" => {
            let forced =
                long(args, &["--force", "--mirror"]) || short(args, "f") || starts(args, &["+"]);
            if forced {
                FORCE_PUSH
            } else {
                Verdict::Confirm("pushes to a remote")
            }
        }
        "checkout"
            if any(args, &["--", "."])
                || long(args, &["--force", "--ours", "--theirs"])
                || short(args, "f") =>
        {
            throws
        }
        "switch" if long(args, &["--force", "--discard-changes"]) || short(args, "f") => throws,
        "stash" if any(args, &["drop", "clear"]) => throws,
        "reset" if long(args, &["--hard", "--merge", "--keep"]) => throws,
        "fetch" | "pull"
            if args
                .iter()
                .any(|a| a.contains([':', '@', '/', '\\']) && !a.starts_with("origin/")) =>
        {
            Verdict::Confirm("talks to another remote")
        }
        "branch" if long(args, &["--delete", "--force", "--move"]) || short(args, "dDfmM") => {
            Verdict::Confirm("deletes or overwrites a branch")
        }
        "status" | "diff" | "log" | "show" | "blame" | "grep" | "ls-files" | "ls-tree"
        | "rev-parse" | "rev-list" | "describe" | "shortlog" | "cat-file" | "merge-base"
        | "name-rev" | "add" | "commit" | "merge" | "cherry-pick" | "revert" | "mv"
        | "checkout" | "switch" | "stash" | "reset" | "fetch" | "pull" | "branch" | "--version"
        | "version" => RUN,
        "tag" | "remote" | "worktree"
            if lists || matches!(args.first(), Some(&("list" | "show" | "get-url"))) =>
        {
            RUN
        }
        "restore" | "clean" | "rm" => throws,
        _ => Verdict::Confirm("changes the repository or its settings"),
    }
}
