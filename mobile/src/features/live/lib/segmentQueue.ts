/**
 * Ordered, resumable upload queue for live chunks. Pure TypeScript: the transport,
 * sleep, randomness and connectivity are injected so it is fully unit-testable.
 *
 * Guarantees: segments upload strictly in enqueue order, one at a time; a seq is
 * never skipped (transient failures retry the same segment with exponential
 * backoff); offline pauses the pump and resumes it on reconnect; 2xx counts as
 * success (an identical replay is a 200). A 409 "expected segment N" is retried a few
 * times; other 409s (stream ended, limit, changed content) and other 4xx are fatal and
 * stop the queue so the UI can tell the broadcaster.
 */
export type Segment = { seq: number; uri: string };
export type Transport = (segment: Segment) => Promise<{ status: number; message?: string }>;

export type QueueStats = {
  pending: number;
  uploaded: number;
  /** Total failed attempts (network errors + retryable statuses). */
  failures: number;
  lastSuccessAt: number | null;
  /** True while the most recent attempt failed without any HTTP response (no connectivity). */
  networkDown: boolean;
  /** Set when the queue stopped for good (e.g. 403/404/413). */
  fatal: string | null;
};

const FATAL = new Set([400, 401, 403, 404, 410, 413, 422]);
const MAX_OUT_OF_ORDER_ATTEMPTS = 5;
const BASE_MS = 500;
const CAP_MS = 10_000;

export function backoffMs(attempt: number, random: () => number = Math.random): number {
  const base = Math.min(BASE_MS * 2 ** (attempt - 1), CAP_MS);
  return Math.round(base * (1 + 0.25 * random()));
}

export type QueueOptions = {
  transport: Transport;
  sleep?: (ms: number) => Promise<void>;
  random?: () => number;
  now?: () => number;
  online?: boolean;
};

export function createSegmentQueue(opts: QueueOptions) {
  const sleep = opts.sleep ?? ((ms: number) => new Promise<void>((r) => setTimeout(r, ms)));
  const random = opts.random ?? Math.random;
  const now = opts.now ?? Date.now;

  const queue: Segment[] = [];
  const seen = new Set<number>();
  const listeners = new Set<(s: QueueStats) => void>();
  let online = opts.online ?? true;
  let stopped = false;
  let running = false;
  const stats: QueueStats = { pending: 0, uploaded: 0, failures: 0, lastSuccessAt: null, networkDown: false, fatal: null };

  const snapshot = (): QueueStats => ({ ...stats, pending: queue.length });
  const emit = () => listeners.forEach((l) => l(snapshot()));

  async function pump() {
    if (running) return;
    running = true;
    try {
      let attempt = 0;
      while (!stopped && !stats.fatal && online && queue.length > 0) {
        const head = queue[0];
        if (!head) break;
        let status: number;
        let message: string | undefined;
        try {
          ({ status, message } = await opts.transport(head));
        } catch {
          status = 0;
        }
        stats.networkDown = status === 0;
        if (status >= 200 && status < 300) {
          queue.shift();
          attempt = 0;
          stats.uploaded += 1;
          stats.lastSuccessAt = now();
          emit();
        } else if (
          FATAL.has(status) ||
          (status === 409 && (!message?.startsWith("expected segment") || attempt + 1 >= MAX_OUT_OF_ORDER_ATTEMPTS))
        ) {
          stats.fatal = message ? `Upload rejected: ${message}` : `Upload rejected (${status})`;
          emit();
        } else {
          attempt += 1;
          stats.failures += 1;
          emit();
          await sleep(backoffMs(attempt, random));
        }
      }
    } finally {
      running = false;
    }
  }

  function subscribe(listener: (s: QueueStats) => void) {
    listeners.add(listener);
    return () => listeners.delete(listener);
  }

  return {
    enqueue(segment: Segment) {
      if (stopped || seen.has(segment.seq)) return;
      seen.add(segment.seq);
      queue.push(segment);
      emit();
      void pump();
    },
    setOnline(next: boolean) {
      online = next;
      if (online) void pump();
    },
    stop() {
      stopped = true;
    },
    stats: snapshot,
    subscribe,
    /** Resolves true once everything is uploaded; false on fatal error or timeout. */
    flush(timeoutMs: number): Promise<boolean> {
      if (stats.fatal) return Promise.resolve(false);
      if (queue.length === 0) return Promise.resolve(true);
      return new Promise((resolve) => {
        const done = (ok: boolean) => {
          clearTimeout(timer);
          unsubscribe();
          resolve(ok);
        };
        const timer = setTimeout(() => done(false), timeoutMs);
        const unsubscribe = subscribe((s) => {
          if (s.fatal) done(false);
          else if (s.pending === 0) done(true);
        });
      });
    },
  };
}

export type SegmentQueue = ReturnType<typeof createSegmentQueue>;
