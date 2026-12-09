# Remote phone access — shared contract for the 4 parallel workstreams

Source plan: `docs/plans/android-apk-and-tunnel.md`. User decisions: **named tunnel** (stable URL,
`cftunnel http <port> --name <subdomain>`), real APK (Kotlin WebView), v1 scope = sessions + chat +
permissions + subagents, loopback only (no LAN), tunnel started from Settings (no auto-start).

## File ownership (never edit a file owned by another stream)

| Stream | Owns |
| --- | --- |
| A server | `crates/harness-remote/**` except `src/assets/**` |
| B desktop | `crates/harness-settings/src/model.rs`, `apps/harness-slint/**` (incl. new `src/remote/`, `ui/settings/remote.slint`), `apps/harness-slint/Cargo.toml` |
| C web client | `crates/harness-remote/src/assets/**` only |
| D APK | `apps/harness-mobile/**` only |

Root `Cargo.toml` / `Cargo.lock`: only A (adds the crate deps) and B (adds `harness-remote` + `qrcode`
to harness-slint). `crates/*` is already a workspace glob, so A needs no root edit.

## Rust API of `harness-remote` (A implements, B calls)

```rust
pub struct RemoteConfig {
    pub port: u16,              // default 7878, bind 127.0.0.1 only
    pub state_dir: PathBuf,     // <HARNESS_HOME>; devices in state_dir/remote.json
}
pub struct DeviceInfo { pub id: String, pub name: String, pub created_ms: u64, pub last_seen_ms: u64 }
pub struct PairOffer { pub token: String /*64 hex*/, pub code: String /*8 chars A-Z2-9*/, pub expires_ms: u64 }

#[derive(Clone)] pub struct RemoteHandle { /* Arc inside */ }
impl RemoteHandle {
    pub async fn start(cfg: RemoteConfig, core: Arc<dyn harness_core_api::HarnessCore>) -> std::io::Result<RemoteHandle>;
    pub fn local_addr(&self) -> std::net::SocketAddr;
    pub fn set_public_host(&self, host: Option<String>); // e.g. "harness.example.com"; Host/Origin check allows it + 127.0.0.1:<port>
    pub fn new_pair_offer(&self, device_name: &str) -> PairOffer; // single-use, 10 min
    pub fn devices(&self) -> Vec<DeviceInfo>;
    pub fn revoke(&self, id: &str);   // deletes row, closes that device's sockets
    pub async fn shutdown(&self);
}
```

## HTTP contract (A implements, C consumes)

All JSON. Cookie `harness_remote=<device token>; HttpOnly; Secure; SameSite=Strict; Path=/`.
Non-cookie clients may send `Authorization: Bearer <device token>`.

| Route | Auth | Body → Response |
| --- | --- | --- |
| `GET /`, `GET /p`, `GET /assets/<file>` | none | static files embedded from `src/assets/` (`index.html`, `app.js`, `style.css`, `manifest.webmanifest`, `sw.js`, `icon.svg`) |
| `GET /healthz` | none | `{"ok":true}` |
| `POST /api/v1/pair` | none (rate limited) | `{"token":"…"}` or `{"code":"…","name":"Pixel"}` → `{"ok":true,"device_id":"…"}` + Set-Cookie (device token, long-lived) |
| `GET /api/v1/status` | yes | `{"version","api_version":1,"device_id","hub_ready":bool}` |
| `POST /api/v1/rpc` | yes | `{"method":"list_sessions","params":{…}}` → `{"ok":true,"value":…}` / `{"ok":false,"error":"…"}` |
| `GET /api/v1/events` (WebSocket) | yes (cookie or `?bearer=` not allowed — cookie/header only) | server→client text frames: first `{"type":"hello","seq":N}`, then `{"type":"event","event":<HubEvent JSON>}`; on lag `{"type":"resync"}` (client re-opens its session) |
| `POST /api/v1/devices/revoke` | yes | `{"id":"…"}` → `{"ok":true}` |
| `POST /api/v1/upload` | yes | raw body + `X-File-Name` (name only) + `Content-Type` → `{"ok":true,"path":"<abs>"}`; saved to `state_dir/remote-uploads/<yyyymmdd>/<random>-<sanitized name>` (basename only, no `..`/separators/control chars, ≤100 chars) |

| `GET /api/v1/file?path=<abs>[&download=1][&stat=1]` | yes | workspace file for inline media / the viewer. `stat=1` → `{"ok":true,"name","size","mime","inline","modified"}`. Single `Range: bytes=` → 206 + `Content-Range` (≤ 8 MiB per slice); no `Range` → 200 up to 32 MiB, else 413. Only files under a known project / session worktree or `state_dir/remote-uploads`; path canonicalised (no `..`/link escapes); `<HARNESS_HOME>` outside `remote-uploads`, `.git`/`.ssh`/… folders, `.env*`, keys (`*.pem`, `id_rsa*`, …) and credential files → 403. Non-media types are `application/octet-stream` attachments under `Content-Security-Policy: sandbox`. Over the relay, `Range` is passed through and `Content-Range`/`Content-Disposition` come back. |

RPC allowlist (params = serde JSON of the matching `harness_core_api` request type), see `rpc.rs` `ALLOWED`:
`list_agents, get_fallback_order, list_sessions, open_session, create_session, send_message, stop, cancel_queued,
respond_permission, set_active_agent, set_mode, set_model, rename_session, set_pinned, list_projects, turn_diff,
list_modes, list_models, list_config_options, set_config_option, settings_overview, settings_page, set_setting,
usage_stats, list_pulls, get_machine, set_machine`.

Added in API 0.33.0 (phone redesign):

| Method | Params → value |
| --- | --- |
| `session_activity` | `{}` → `SessionActivity[] {sessionId, running, needsApproval, queued}` (live sessions with something going on; list badges) |
| `agent_options` | `{agent}` → `AgentOptions` (models / modes / config options before a session exists; New chat model chip) |
| `steer` | `SendMessage` → `SteerAccepted {turnId, seq, mode}` |
| `retry_turn` | `{sessionId, turnId, agent?}` → `SendAccepted` (never restores files from the phone) |
| `set_unread` | `{sessionId, unread}` |
| `get_orchestra` / `set_orchestra` | `Orchestra {nodes, edges}`; `set_orchestra` validates the §9.11 rules and refuses unknown agent ids |
| `stop_subagent` | `{sessionId, parentId}`; the child must be a subagent of `parentId` |
| `message_subagent` | `{sessionId, parentId, text}` → steers a running child, else queues the text as its next turn |
| `orchestra_config` | `{}` → `{maxConcurrent, nestedSubagents, maxNestedPerSubagent, noLimit: 65535, defaultAgent, defaultMode, autoClaim, instructions, decision: {provider, model, delegation, providers: [{id,label,model}]}}` (no keys) |
| `set_decision` | `{provider?, model?, delegation?}` → `<home>/decision.json`; provider must be a listed one or `""` |
| `refresh_limits` / `redeem_codex_reset` | `{}` → `{started:true}`; results arrive in the next `usage_stats.limits` (`codex` row: `resetCount`, `resetEligible`, `resetMessage`, `resetError`) |

`set_setting` also accepts `orchestra.nestedSubagents`, `orchestra.maxNestedPerSubagent` (1..=65535, 65535 = no
limit, same as `orchestra.maxConcurrent`), `orchestra.defaultAgent` (agent id charset, ≤ 64) and
`orchestra.instructions` (≤ 8000 chars). `usage_stats.limits[]` rows carry `email` too.
Anything else → `{"ok":false,"error":"method not allowed"}`.

Security: 401 empty body without valid auth; constant-time compare; 10 failed pair/auth per IP per
minute → 429; Host must be public host or `127.0.0.1:<port>`/`localhost:<port>`; POST Origin (if
present) must match; body caps: 1 MB for JSON routes, 16 MB for `/api/v1/rpc` (base64 images),
25 MB for `/api/v1/upload`; never log tokens/codes.

## Attachments (C sends, A stores)

`send_message` carries `context` items — `harness_core_api::chat::ContextItem`
(`#[serde(tag = "type", rename_all = "camelCase")]`: `file` / `folder` / `image` / `text` / `session`):

- image picked or pasted on the phone → `{"type":"image","path":null,"dataBase64":"…","mime":"image/jpeg"}`
  (downscaled client-side to ≤2048 px long edge, JPEG q0.85; PNG kept when < 1 MB).
- any other file → `POST /api/v1/upload` first, then `{"type":"file","path":"<absolute path returned>"}`.

Limits come from `chat::limits` (`MAX_ITEMS` 10, `MAX_IMAGE_BYTES` 5 MB, `MAX_TOTAL_BYTES` 20 MB);
`send_message` text must not be empty, so an attachment-only message sends a generated caption.

## Pair link (B shows it, D/C consume it)

`https://<public_host>/p#t=<token>` — token in the fragment. The page JS posts it to `/api/v1/pair`,
then `history.replaceState` drops the fragment. QR encodes exactly this URL. Short code is typed on
`/p` when there is no fragment.

## Settings (B)

`RemoteSettings { enabled: bool=false, port: u16=7878, tunnel_bin: String="cftunnel",
subdomain: String="", tunnel_domain: String="" }` (serde default, field `remote` on `Settings`).
Tunnel: `<tunnel_bin> http <port> --name <subdomain>`; public URL = first `https://…` line in its
stdout/stderr (log raw output), else `https://<subdomain>.<tunnel_domain>` when configured.
