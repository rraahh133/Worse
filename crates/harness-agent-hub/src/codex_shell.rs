//! Codex on Windows works in Git Bash: `sed -n 60,90p file` instead of
//! `Get-Content file | Select-Object -Skip 59 -First 31`. Codex starts the first `bash` on `PATH` whatever path it
//! is given, and there that is WSL, so Git's folder goes in front ([`with_git_bash`]) before it is told to
//! ([`rules`]).

use std::path::PathBuf;

use crate::agents::{AgentSpec, ErrorDialect};

const RULES: &str = "<harness-shell>\n\
Run commands in Git Bash: pass `shell: \"bash\"` and `login: false` to exec_command. Use the default shell only for a command that needs PowerShell, or when bash does not start.\n\
Keep commands short: `rg -n x src`, `rg --files src`, `sed -n 60,140p file`, `head`, `tail`, `ls`. Read or search one thing per call and make independent calls in parallel, instead of joining them with `;`. Use forward slashes in paths and set workdir instead of cd.\n\
</harness-shell>";

/// What an agent started from `spec` is told about its shell, when it is Codex and Git Bash is installed.
pub(crate) fn rules(spec: &AgentSpec) -> Option<&'static str> {
    git_bash_for(spec).map(|_| RULES)
}

/// Puts the folder of Git Bash first on the `PATH` of a Codex process.
pub(crate) fn with_git_bash(spec: &AgentSpec, env: Vec<(String, String)>) -> Vec<(String, String)> {
    match git_bash_for(spec) {
        Some(dir) => prepend(env, &dir.to_string_lossy()),
        None => env,
    }
}

fn git_bash_for(spec: &AgentSpec) -> Option<PathBuf> {
    (cfg!(windows) && spec.dialect == ErrorDialect::Codex)
        .then(git_bash_dir)
        .flatten()
}

/// `<Git>\bin`: its `bash.exe` also finds `sed`, `head` and the like, which the one in `usr\bin` does not.
fn git_bash_dir() -> Option<PathBuf> {
    let installed = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|base| PathBuf::from(base).join("Git"));
    let per_user = std::env::var_os("LOCALAPPDATA")
        .map(|base| PathBuf::from(base).join("Programs").join("Git"));
    // Git installed elsewhere is on `PATH` as `<Git>\cmd`.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let on_path = std::env::split_paths(&path)
        .filter(|dir| dir.join("git.exe").is_file())
        .filter_map(|dir| dir.parent().map(PathBuf::from));
    installed
        .chain(per_user)
        .chain(on_path)
        .map(|git| git.join("bin"))
        .find(|bin| bin.join("bash.exe").is_file())
}

fn prepend(mut env: Vec<(String, String)>, dir: &str) -> Vec<(String, String)> {
    let set = env.iter().position(|(k, _)| k.eq_ignore_ascii_case("PATH"));
    let current = match set {
        Some(at) => env.remove(at).1,
        None => std::env::var_os("PATH")
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
    };
    env.push(("PATH".to_owned(), format!("{dir};{current}")));
    env
}

#[cfg(test)]
mod tests {
    use super::prepend;

    #[test]
    fn git_bash_comes_before_the_path_that_was_set() {
        let env = vec![
            ("Path".to_owned(), r"C:\Windows\System32".to_owned()),
            ("CODEX_HOME".to_owned(), "x".to_owned()),
        ];
        assert_eq!(
            prepend(env, r"C:\Git\bin"),
            [
                ("CODEX_HOME".to_owned(), "x".to_owned()),
                (
                    "PATH".to_owned(),
                    r"C:\Git\bin;C:\Windows\System32".to_owned()
                ),
            ]
        );
    }

    #[cfg(windows)]
    #[test]
    fn only_codex_gets_git_bash() {
        for spec in crate::agents::builtin_agents() {
            let codex = spec.id.as_str() == "codex" && super::git_bash_dir().is_some();
            assert_eq!(super::rules(&spec).is_some(), codex, "{:?}", spec.id);
            let env = super::with_git_bash(&spec, Vec::new());
            assert_eq!(!env.is_empty(), codex, "{:?}", spec.id);
        }
    }
}
