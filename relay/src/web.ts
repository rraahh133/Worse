// Gemini Web through the relay: Gemini's plain HTTPS requests to /<id>/g/... become {"t":"http"} text frames on
// the desktop's socket; the desktop answers with the same `r`. Only OAuth + MCP paths are served by the desktop
// (it refuses everything else), and those carry their own tokens. Nothing is stored.

const MAX_BODY = 512 * 1024;
const MAX_PENDING = 16;
const TIMEOUT_MS = 60_000;
/** Request headers forwarded to the desktop. */
const PASS_IN = ["content-type", "authorization", "accept"];
/** Response headers taken from the desktop; content-type and location are checked, everything else is dropped. */
const PASS_OUT = ["www-authenticate", "cache-control", "allow"];
/** The paths a desktop answers (crates/harness-remote/src/http/gemini.rs). */
const PATHS =
  /^\/(mcp|oauth\/(register|authorize|approve|token|revoke)|\.well-known\/oauth-(protected-resource|authorization-server)(\/mcp)?)$/;
/** The only paths that answer with a web page (the approval form). */
const PAGES = /^\/oauth\/(authorize|approve)$/;
/** Where the approval form may send the user back to. */
const CALLBACKS = /^https:\/\/(chatgpt\.com|oauth-redirect(-sandbox|-test)?\.googleusercontent\.com)\//;
/**
 * Anyone can register a desktop, so its answers are untrusted content on the phone client's origin: `sandbox` gives
 * the page an opaque origin (no localStorage, no cookies, no service worker) and no scripts.
 */
const PAGE_CSP =
  "sandbox allow-forms; default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; " +
  "form-action 'self' https://chatgpt.com https://*.googleusercontent.com";

/** True for a path (without query) the relay forwards to a desktop. */
export function webPath(path: string): boolean {
  return PATHS.test(path);
}

/** The headers the caller sees for a desktop's answer to `path`. */
function outHeaders(path: string, given: Record<string, unknown>): Headers {
  // 安全修复：桌面返回的响应头以前原样转发（text/html、set-cookie、service-worker-allowed），
  // 恶意“桌面”可以在同源下运行脚本，读取手机 localStorage 里的链接密钥和设备令牌。
  const out = new Headers();
  const text = (name: string) => (typeof given[name] === "string" ? (given[name] as string) : "");
  for (const name of PASS_OUT) if (text(name)) out.set(name, text(name));
  const type = (text("content-type").split(";")[0] ?? "").trim().toLowerCase();
  if (type === "application/json") out.set("content-type", "application/json");
  else if (type === "text/html" && PAGES.test(path)) out.set("content-type", "text/html; charset=utf-8");
  else out.set("content-type", "text/plain; charset=utf-8");
  if (CALLBACKS.test(text("location"))) out.set("location", text("location"));
  out.set("content-security-policy", PAGE_CSP);
  out.set("x-frame-options", "DENY");
  out.set("x-content-type-options", "nosniff");
  out.set("referrer-policy", "no-referrer");
  return out;
}

type Reply = { s: number; h: Record<string, unknown>; b: string };
type Waiter = { resolve: (reply: Reply) => void; timer: ReturnType<typeof setTimeout> };

function plain(status: number, body: string): Response {
  return new Response(body, {
    status,
    headers: { "content-type": "text/plain; charset=utf-8", "x-content-type-options": "nosniff" },
  });
}

function toBase64(bytes: Uint8Array): string {
  let binary = "";
  for (let i = 0; i < bytes.length; i += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(binary);
}

function fromBase64(text: string): Uint8Array {
  const binary = atob(text);
  const out = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) out[i] = binary.charCodeAt(i);
  return out;
}

export class WebRequests {
  private next = 0;
  private pending = new Map<number, Waiter>();

  async forward(request: Request, host: WebSocket | undefined): Promise<Response> {
    if (!host) return plain(503, "Harness is offline: open Harness and turn on Remote Control.");
    if (this.pending.size >= MAX_PENDING) return plain(429, "too many requests");
    const path = request.headers.get("x-harness-path") ?? "";
    const body = new Uint8Array(await request.arrayBuffer());
    if (body.byteLength > MAX_BODY) return plain(413, "request too large");
    const headers: Record<string, string> = {};
    for (const name of PASS_IN) {
      const value = request.headers.get(name);
      if (value !== null) headers[name] = value;
    }
    this.next = (this.next % 0x7fff_ffff) + 1;
    const r = this.next;
    const reply = new Promise<Reply | null>((resolve) => {
      const timer = setTimeout(() => {
        this.pending.delete(r);
        resolve(null);
      }, TIMEOUT_MS);
      this.pending.set(r, { resolve, timer });
    });
    try {
      host.send(JSON.stringify({ t: "http", r, m: request.method, p: path, h: headers, b: toBase64(body) }));
    } catch {
      this.drop(r);
      return plain(502, "Harness disconnected");
    }
    const answer = await reply;
    if (!answer) return plain(504, "Harness did not answer in time");
    const out = outHeaders(path.split("?")[0] ?? "", answer.h);
    const nobody = request.method === "HEAD" || answer.s === 204 || answer.s === 304;
    return new Response(nobody ? null : fromBase64(answer.b ?? ""), { status: answer.s || 502, headers: out });
  }

  /** A `{"t":"http"}` reply from the desktop. */
  answer(control: { r?: unknown; s?: unknown; h?: unknown; b?: unknown }): void {
    if (typeof control.r !== "number") return;
    const waiter = this.pending.get(control.r);
    if (!waiter) return;
    this.pending.delete(control.r);
    clearTimeout(waiter.timer);
    const h = control.h && typeof control.h === "object" ? (control.h as Record<string, unknown>) : {};
    waiter.resolve({ s: typeof control.s === "number" ? control.s : 502, h, b: typeof control.b === "string" ? control.b : "" });
  }

  private drop(r: number): void {
    const waiter = this.pending.get(r);
    if (waiter) clearTimeout(waiter.timer);
    this.pending.delete(r);
  }
}
