# Linux: Claude Code sign-in and custom path fix (plan)

Reported on Omarchy (Arch + Hyprland), Settings › Agents › Claude Code:

- Accounts: `Default · Not signed in`, and the Sign in button shows `open console: No such file or directory (os error 2)`.
- Advanced: setting the path to `/usr/lib/claude-code/claude` or `~/.local/state/omarchy/agen…` does not work
  (the second one stays on "Checking").

## Root causes (from the code)

1. **The sign-in console is hard-coded to `x-terminal-emulator`.**
   `apps/harness-slint/src/settings/accounts.rs:98` `open_account_login` runs
   `x-terminal-emulator -e sh -c …`. That command only exists on Debian/Ubuntu (alternatives). Arch/Omarchy
   don't have it → ENOENT → "open console: No such file or directory". Since the login never runs, the
   Default profile (`~/.harness/accounts/claude-code`, `crates/harness-agent-hub/src/accounts.rs:105`) never gets
   `.credentials.json` → "Not signed in".
2. **The login script runs bare `claude` from PATH.** Even with a terminal, `claude` may not be on the PATH
   (see 3), and it ignores the path the user chose in Advanced.
3. **Linux never imports the login-shell PATH.** `startup.rs` `fix_macos_path` / `login_shell_path` are
   `#[cfg(target_os = "macos")]`. On Linux, an app started from a launcher (walker/uwsm, .desktop) gets the
   session PATH without `~/.local/bin`, mise/asdf shims, nvm or npm-global dirs. Omarchy installs Node through
   mise, so `claude-agent-acp` and `claude` are often invisible to Harness even though they work in a terminal.
4. **"Custom executable path" replaces the ACP adapter, not the Claude CLI.** For `claude-code` the program is
   `claude-agent-acp` (`crates/harness-config/assets/agents.toml:5`); `runtime.rs:20` swaps `spec.program` for
   the custom path. Pointing it at `/usr/lib/claude-code/claude` (the CLI) starts a program that doesn't speak
   ACP, so the connection test hangs on "Checking" or fails. The UI doesn't say which binary it wants.
5. **The connection test has no timeout visible in the UI.** A program that never answers `initialize` leaves
   `test-state = 1` ("Checking") with no error (`settings/agents.rs:353`, hub `do_test_agent`).

## Fix plan

### Step 1: Login-shell PATH on Linux (biggest effect)
- `apps/harness-slint/src/startup.rs`: make `login_shell_path` + the PATH merge `#[cfg(unix)]` instead of macOS
  only (`fix_unix_path`). Linux extras: `~/.local/bin`, `~/.npm-global/bin`, `~/.local/share/mise/shims`,
  `~/.bun/bin`, `/usr/local/bin`. Keep the 5 s timeout, `$SHELL` falls back to `/bin/bash`.
- Also add the same dirs to `harness-agent-hub` `setup::add_search_dir` so the hub resolves programs without a
  restart.

### Step 2: Terminal launcher that works on any distro
- New `apps/harness-slint/src/settings/terminal.rs` (keeps `accounts.rs` < 300 lines):
  `open_in_terminal(script) -> io::Result<()>`, tried in order:
  1. `$TERMINAL` (Omarchy sets it),
  2. `xdg-terminal-exec` (Omarchy/Hyprland default),
  3. `x-terminal-emulator` (Debian/Ubuntu),
  4. known terminals with their own exec flags: `ghostty -e`, `alacritty -e`, `kitty`, `foot`,
     `wezterm start --`, `gnome-terminal --`, `konsole -e`, `xfce4-terminal -x`, `xterm -e`.
  Pick the first that resolves on PATH (`resolve_program`), so we never spawn a missing binary.
- If none is found: show a clear message plus the exact command to copy:
  `CLAUDE_CONFIG_DIR='<profile>' claude` then `/login`, instead of the raw os error.
- Reuse the same helper for agy/other sign-in buttons that open a console on Linux.

### Step 3: Run the right `claude` in the login console
- Resolve the CLI with `resolve_program("claude")` (after step 1) and run it by absolute path in the script.
- New optional setting `agents.claude-code.cliPath` (the Claude CLI, separate from the adapter path). When set,
  the login console uses it, and the adapter gets `CLAUDE_CODE_EXECUTABLE=<cliPath>` in its env. Verify first
  that `claude-agent-acp` reads that variable; if it doesn't, keep it for the login console only.

### Step 4: Make the path field clear and validated
- Advanced card: split into **"Claude CLI"** (`claude`) and **"ACP adapter"** (`claude-agent-acp`), each with
  Set path / Use PATH and the resolved path shown.
- On pick: check the file is executable. If the user picks the CLI into the adapter slot (file name
  `claude`), move it to the CLI slot and say so, instead of saving a program that can't speak ACP.

### Step 5: Connection test timeout
- Hub `do_test_agent`: 20 s limit on spawn + `initialize`. On timeout return
  `Connection error: no ACP reply from <program> (is this the ACP adapter?)`, so "Checking" always ends.

### Step 6 (declined): existing `~/.claude` login

Decision: not done. The Default account keeps its own Harness profile.

- The Default account uses its own Harness profile on purpose, so an existing `claude` login in `~/.claude` is
  not used. Option: a "Use my existing Claude login (~/.claude)" toggle that runs the Default account without
  `CLAUDE_CONFIG_DIR`. Harness still never opens the credentials file. Skip it if you prefer separate profiles.

## Verify
- `cargo test -p harness-agent-hub`, `cargo check -p harness-slint` (+ Linux target in CI).
- Unit tests: terminal fallback order with a fake PATH dir; PATH merge keeps order and drops duplicates;
  test timeout returns `Connection error`.
- Manual on Omarchy: start Harness from the launcher → Agents shows Claude Code ready (adapter found);
  Sign in opens a terminal running `claude`; after `/login` the row flips to Signed in within ~4 s
  (`watch_login`); setting `/usr/lib/claude-code/claude` goes to the CLI slot and the test ends with Ready.

## Order
1 → 2 → 3 fix what the screenshots show (one release). 4 → 5 are polish in the same PR if time allows; 6 only
if you want it.
