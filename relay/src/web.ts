// Gemini Web through the relay: Gemini's plain HTTPS requests to /<id>/g/... become {"t":"http"} text frames on
// the desktop's socket; the desktop answers with the same `r`. Only OAuth + MCP paths are served by the desktop
// (it refuses everything else), and those carry their own tokens. Nothing is stored.

const MAX_BODY = 512 * 1024;
const MAX_PENDING = 16;
const TIMEOUT_MS = 60_000;
/** Request headers forwarded to the desktop. */
const PASS_IN = ["content-type", "authorization", "accept"];

type Reply = { s: number; h: Record<string, string>; b: string };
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
    const out = new Headers();
    for (const [name, value] of Object.entries(answer.h ?? {})) out.set(name, value);
    out.set("x-content-type-options", "nosniff");
    out.set("referrer-policy", "no-referrer");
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
    const h = control.h && typeof control.h === "object" ? (control.h as Record<string, string>) : {};
    waiter.resolve({ s: typeof control.s === "number" ? control.s : 502, h, b: typeof control.b === "string" ? control.b : "" });
  }

  private drop(r: number): void {
    const waiter = this.pending.get(r);
    if (waiter) clearTimeout(waiter.timer);
    this.pending.delete(r);
  }
}
