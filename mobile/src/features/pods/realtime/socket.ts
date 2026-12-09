import { nextDelayMs } from "./backoff";

export type SocketStatus = "connecting" | "open" | "reconnecting" | "closed";
export type StatusInfo = { reconnected: boolean } | undefined;
export type Frame = Record<string, unknown>;

type Options = {
  /** Called before every attempt so a refreshed token is always used. */
  url: () => Promise<string>;
  WebSocketImpl?: typeof WebSocket;
  random?: () => number;
};

/**
 * Transport for the Pods hub: one WebSocket with automatic reconnect (exponential
 * backoff + jitter, reset after a successful open). Knows nothing about message
 * semantics; callers resubscribe and catch up on `open` with `reconnected: true`.
 */
export class PodsSocket {
  private ws: WebSocket | null = null;
  private manualClose = true;
  private attempt = 0;
  private everOpened = false;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private generation = 0;
  private starting = false;
  private frameListeners = new Set<(f: Frame) => void>();
  private statusListeners = new Set<(s: SocketStatus, info: StatusInfo) => void>();
  status: SocketStatus = "closed";

  constructor(private readonly opts: Options) {}

  onFrame(fn: (f: Frame) => void) {
    this.frameListeners.add(fn);
    return () => void this.frameListeners.delete(fn);
  }

  onStatus(fn: (s: SocketStatus, info: StatusInfo) => void) {
    this.statusListeners.add(fn);
    return () => void this.statusListeners.delete(fn);
  }

  connect() {
    if (this.ws || this.starting || this.timer) {
      this.manualClose = false;
      return;
    }
    this.manualClose = false;
    this.start();
  }

  close() {
    this.manualClose = true;
    this.generation++;
    this.starting = false;
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    const ws = this.ws;
    this.ws = null;
    ws?.close();
    this.setStatus("closed");
  }

  /** Returns false when the frame could not be sent (socket not open). */
  send(frame: Frame): boolean {
    if (!this.ws || this.ws.readyState !== 1) return false;
    try {
      this.ws.send(JSON.stringify(frame));
      return true;
    } catch {
      return false;
    }
  }

  private setStatus(s: SocketStatus, info?: StatusInfo) {
    this.status = s;
    this.statusListeners.forEach((fn) => fn(s, info));
  }

  private start() {
    const gen = ++this.generation;
    this.starting = true;
    this.setStatus(this.everOpened || this.attempt > 0 ? "reconnecting" : "connecting");
    this.opts
      .url()
      .then((url) => {
        if (gen !== this.generation || this.manualClose) return;
        this.starting = false;
        this.open(url);
      })
      .catch(() => {
        if (gen !== this.generation || this.manualClose) return;
        this.starting = false;
        this.scheduleReconnect();
      });
  }

  private open(url: string) {
    const Impl = this.opts.WebSocketImpl ?? WebSocket;
    const sock = new Impl(url);
    this.ws = sock;
    sock.onopen = () => {
      if (this.ws !== sock) return;
      this.attempt = 0;
      const reconnected = this.everOpened;
      this.everOpened = true;
      this.setStatus("open", { reconnected });
    };
    sock.onmessage = (e: { data: unknown }) => {
      if (this.ws !== sock || typeof e.data !== "string") return;
      let parsed: unknown;
      try {
        parsed = JSON.parse(e.data);
      } catch {
        return;
      }
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
        this.frameListeners.forEach((fn) => fn(parsed as Frame));
      }
    };
    sock.onclose = () => {
      if (this.ws !== sock) return; // stale or intentionally closed socket
      this.ws = null;
      if (!this.manualClose) this.scheduleReconnect();
    };
    sock.onerror = () => undefined; // a close always follows
  }

  private scheduleReconnect() {
    this.setStatus("reconnecting");
    const delay = nextDelayMs(this.attempt++, this.opts.random);
    this.timer = setTimeout(() => {
      this.timer = null;
      if (!this.manualClose) this.start();
    }, delay);
  }
}
