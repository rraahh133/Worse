//! Program lists of the guard: names separated by spaces.

/// True when `name` is on `list`.
pub(super) fn has(list: &str, name: &str) -> bool {
    !name.is_empty() && list.split_whitespace().any(|n| n == name)
}

/// Dangerous to the computer: never run, except in Machine mode.
pub(super) const MACHINE_WIDE: &[(&str, &str)] = &[
    (
        "sudo doas su runas gsudo",
        "running as administrator is never done",
    ),
    (
        "mkfs mkfs.ext4 mkfs.xfs mkfs.fat mkfs.ntfs format format-volume",
        "formatting disks is never run",
    ),
    (
        "diskpart clear-disk initialize-disk remove-partition fdisk parted dd vssadmin \
         bcdedit",
        "disk tools are never run",
    ),
    (
        "shutdown reboot halt poweroff init restart-computer stop-computer",
        "shutting the computer down is never run",
    ),
];

/// Programs whose reason to ask is known.
pub(super) const ACTS: &[(&str, &str)] = &[
    (
        "curl wget invoke-webrequest invoke-restmethod iwr irm ftp sftp nc ncat telnet \
         start-bitstransfer certutil bitsadmin",
        "talks to the internet",
    ),
    (
        "ssh scp rsync enter-pssession invoke-command icm",
        "connects to another machine",
    ),
    (
        "pip pip3 pipx uv winget choco scoop apt apt-get dnf yum pacman brew gem msiexec \
         rustup install-module corepack",
        "installs software",
    ),
    (
        "kill pkill killall stop-process spps taskkill",
        "stops processes",
    ),
    (
        "reg regedit setx set-executionpolicy sc schtasks netsh new-service crontab \
         systemctl service launchctl new-itemproperty set-itemproperty \
         register-scheduledtask",
        "changes the system",
    ),
    (
        "chmod chown icacls takeown set-acl attrib",
        "changes permissions",
    ),
    (
        "docker podman docker-compose kubectl wsl",
        "runs containers",
    ),
    ("gh glab", "acts on GitHub"),
    (
        "env printenv set export get-variable gv",
        "shows or changes environment variables",
    ),
    (
        "cmd iex invoke-expression eval exec xargs start start-process saps start-job \
         invoke-item ii wmic mshta rundll32 regsvr32 wscript cscript add-type new-object",
        "starts another program",
    ),
];

/// Programs that print file contents.
pub(super) const READERS: &str =
    "bat cat egrep fgrep findstr gc get-content grep head hexdump jq less more od rg \
    select-string sls strings tac tail type xxd yq";

/// Harmless programs, whatever their arguments: paths and secrets are checked apart from this list.
pub(super) const PLAIN: &str =
    "[ ac add-content basename break cl clang clang-format clear clear-host cls cmp column \
    comm compare compare-object continue convertfrom-json convertto-json copy copy-item cp \
    cpi cut date df diff dir dirname du echo exit false file fl foreach-object format-list \
    format-table ft g++ gcc gci gcm get-childitem get-command get-date get-filehash get-item \
    get-location get-process gi gl gps group group-object hostname java javac join-path ls \
    md md5sum measure measure-command measure-object mi mkdir move move-item mv new-item ni \
    nl out-file out-host out-null out-string printf ps pwd readlink realpath ren rename-item \
    resolve-path return rni rustc select select-object seq set-content sha1sum sha256sum \
    sleep sort sort-object split-path start-sleep stat tasklist tee tee-object test \
    test-path touch tr tree true uname uniq wc where where-object which whoami write \
    write-host write-output % ?";

/// Build tools that run the project's own tasks.
pub(super) const BUILDS: &str =
    "bazel cmake ctest gradle gradlew just make meson msbuild mvn mvnw ninja nx task turbo";

/// Checkers and test runners, also through `npx` and `python -m`.
pub(super) const SCRIPT_TOOLS: &str =
    "ava biome black esbuild eslint flake8 isort jest mocha mypy oxlint playwright prettier \
    pylint pyright pytest ruff rustfmt stylelint svelte-check tsc vite vitest vue-tsc";

/// Subcommands of `cargo`, `go`, `dotnet` and modules of `python -m` that build, test or inspect.
pub(super) const MODULES: &str =
    "bench build check clean clippy compileall doc expand fix fmt format generate help \
    json.tool list locate-project metadata mod nextest pkgid py_compile remove restore run \
    search test tree unittest update version vet";
