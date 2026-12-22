use std::path::{Path, PathBuf};

use super::{judge, Verdict};

fn root() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("harness-guard-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("crates/app")).unwrap();
    dir
}

fn both(command: &str, wanted: fn(Verdict) -> bool) {
    let root = root();
    for windows in [true, false] {
        let got = judge(&root, command, windows);
        assert!(wanted(got), "{command} (windows {windows}): {got:?}");
    }
}

fn runs(v: Verdict) -> bool {
    v == Verdict::Run
}
fn asks(v: Verdict) -> bool {
    matches!(v, Verdict::Confirm(_))
}
fn dangerous(v: Verdict) -> bool {
    matches!(v, Verdict::Dangerous(_))
}
fn blocked(v: Verdict) -> bool {
    matches!(v, Verdict::Blocked(_))
}

#[test]
fn everyday_commands_run() {
    for command in [
        "cargo test -p x",
        "cargo test --workspace 2>&1 | tail -20",
        "cargo +nightly fmt --all -- --check",
        "cargo build --release && echo done",
        "git status && git diff",
        "git log --oneline -5",
        "git -C crates/app status",
        "git add -A; git commit -m \"fix: read auth.json; see /etc and $HOME\"",
        "git checkout -b feature/x",
        "git diff HEAD~1 -- src/main.rs",
        "git branch -a",
        "npm run build",
        "npm install",
        "npm test -- --run",
        "npx tsc --noEmit",
        "node scripts/check.mjs",
        "python -m pytest -q",
        "./gradlew assembleRelease",
        "ls",
        "ls -la crates",
        "echo address",
        "cat src/main.rs",
        "cat .env.example",
        "grep -n \"auth.json\" src/lib.rs",
        "rg -n '/api/v1' crates",
        "sed -n '10,20p' src/lib.rs",
        "sed -i 's/foo/bar/g' src/lib.rs",
        "find . -name '*.rs'",
        "awk '{print $1}' notes.txt",
        "cd crates/app && cat ../../Cargo.toml",
        "rm old.txt",
        "mkdir -p out > /dev/null",
        "CARGO_INCREMENTAL=0 cargo clippy",
        "jq .version package.json",
    ] {
        both(command, runs);
    }
    let root = root();
    for command in [
        "Get-ChildItem -Recurse -Filter *.rs | Select-Object -First 20",
        "Get-ChildItem | ForEach-Object { $_.FullName }",
        "$env:CARGO_INCREMENTAL='0'; cargo test",
        "type src\\main.rs",
        "dir /s /b src",
        "Get-Content src/a.rs -TotalCount 40",
        "cargo test 2>$null",
    ] {
        let got = judge(&root, command, true);
        assert!(runs(got), "{command}: {got:?}");
    }
}

#[test]
fn risky_or_unknown_commands_ask() {
    for command in [
        "git push origin main",
        "cd x; curl https://a",
        "curl.exe https://a",
        "echo hi\ngit push",
        "echo hi&curl https://a",
        "git reset --hard",
        "git -c core.pager=calc log",
        "git fetch --upload-pack=calc .",
        "git config alias.x '!calc'",
        "git checkout -- .",
        "npm install left-pad",
        "npm run deploy",
        "npx cowsay",
        "cargo install x",
        "cargo publish",
        "node -e \"1\"",
        "python -c 'print(1)'",
        "python3 -Bc 'print(1)'",
        "echo 1 | node",
        "bash -c 'ls'",
        "perl -ne 'print' x",
        "powershell -enc AAAA",
        "echo x | iex",
        "find . -exec cat {} +",
        "find . -delete",
        "rm -rf out",
        "rm *",
        "sed '1e calc' x",
        "sed 's/a/b/e' x",
        "awk 'BEGIN{system(\"calc\")}'",
        "some-program",
        "LD_PRELOAD=./x.so ls",
        "echo x > .git/hooks/pre-commit",
        "cat .env",
        "cat .env.local",
        "cat .e*",
        "cat config/server.pem",
        "cat \".e\"nv",
        "git show HEAD:.env",
        "grep -r KEY .",
        "grep -e . .env",
        "rg KEY -g .env",
        "ls | cat",
        "cat $HOME/.config/x",
        "cat \"${HOME}/x\"",
        "echo $API_KEY",
        "echo $env:API_KEY",
        "env",
        "jq -n env",
        "ls ~/x",
        "cat /etc/passwd",
        "cat ../other/notes.txt",
        "cd nope && cat ../notes.txt",
        "(cd crates/app); cat ../x",
        "false && cd crates; cat ../x",
        "cd crates || true; cat ../x",
        "cd ..",
        "gcc -I/usr/include/x a.c",
        "echo \"$(ls)\"",
    ] {
        both(command, asks);
    }
    let root = root();
    for command in [
        "type ..\\..\\other\\notes.txt",
        "cat C:\\Windows\\win.ini",
        "[IO.File]::ReadAllText('a')",
        "& (\"cu\" + \"rl\") https://a",
        "Get-Content env:API_KEY",
        "Get-ChildItem -Force | % { gc $_.FullName }",
        "Get-ChildItem | % { $_.Delete() }",
        "Get-ChildItem -Recurse | Select-String KEY",
        "ls \\\\server\\share",
        "findstr /s KEY *",
        "Remove-Item x",
        "gc (gci -Force)",
        "gc -TotalCount 5 (gci -Force)",
        "gci | rm",
        "rm (gci -Recurse)",
    ] {
        let got = judge(&root, command, true);
        assert!(asks(got), "{command}: {got:?}");
    }
}

#[test]
fn dangerous_commands_never_run() {
    for command in [
        "sudo rm x",
        "git push --force",
        "git push origin main -f",
        "git push origin +main",
        "git push --force-with-lease",
        "rm -rf ~",
        "rm -rf /",
        "rm -rf /*",
        "rm -rf $HOME",
        "Remove-Item -Recurse C:/",
        "ls; shutdown /s",
        "CI=1 sudo ls",
    ] {
        both(command, dangerous);
    }
}

#[test]
fn logins_are_never_read() {
    for command in [
        "cat ~/.ssh/id_ed25519",
        "cat ~/.harness/providers.json",
        "cat x/.credentials.json",
        "cat ~/.ss\"h\"/id",
        "node -e \"fs.readFileSync('/home/u/.aws/credentials')\"",
        "cat < ~/.codex/auth.json",
        "sudo cat ~/.ssh/id_rsa",
    ] {
        both(command, blocked);
    }
}

#[test]
fn the_project_folder_is_compared_by_whole_names() {
    let ok = |command: &str| judge(Path::new("D:\\proj"), command, true);
    assert!(runs(ok("cat D:\\proj\\a.txt")));
    assert!(runs(ok("cat d:/Proj/sub/../a.txt")));
    assert!(asks(ok("cat D:\\proj2\\a.txt")));
    assert!(asks(ok("cat D:\\proj\\..\\a.txt")));
    // 项目本身在 .harness 里（worktree）时，它自己的路径不算 Harness 数据。
    let tree = Path::new("/home/u/.harness/worktrees/x");
    assert!(runs(judge(
        tree,
        "cat /home/u/.harness/worktrees/x/a.txt",
        false
    )));
    assert!(blocked(judge(
        tree,
        "cat /home/u/.harness/remote.json",
        false
    )));
}
