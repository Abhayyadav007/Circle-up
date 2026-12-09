import { useCallback, useEffect, useRef, useState } from "react";

import { liveApi } from "../api/liveApi";
import { createSegmentTransport } from "../api/segmentTransport";
import type { LiveStreamDto } from "../api/types";
import { shouldAutoEnd, streamHealth, type Health } from "../lib/health";
import { runRecorderLoop } from "../lib/recorderLoop";
import { createSegmentQueue, type QueueStats, type SegmentQueue, type Transport } from "../lib/segmentQueue";

export type GoLivePhase = "idle" | "starting" | "live" | "ending" | "end_failed" | "ended";

export const TITLE_MAX = 100;

export type CameraLike = {
  /** Resolves with the finished chunk (or undefined on failure). */
  record: () => Promise<{ uri: string } | undefined>;
  /** Finish the chunk being recorded; `record()` then resolves with the partial chunk. */
  stop: () => void;
};

type Deps = {
  api: Pick<typeof liveApi, "create" | "end">;
  makeTransport: (streamId: string) => Transport;
  /** Recorder-loop sleep (tests inject a no-op). */
  sleep?: (ms: number) => Promise<void>;
  /** How long `end()` waits for the upload backlog before ending anyway. */
  flushMs: number;
};

const EMPTY: QueueStats = { pending: 0, uploaded: 0, failures: 0, lastSuccessAt: null, networkDown: false, fatal: null };

const messageOf = (err: unknown) =>
  err && typeof err === "object" && "message" in err ? String((err as { message: unknown }).message) : "Try again.";

/**
 * Broadcaster state machine: idle -> starting -> live -> ending -> ended (or end_failed, retryable).
 * Owns the recorder loop and the upload queue; the screen only renders `phase`, `health`, `stats`.
 */
export function useGoLive(camera: CameraLike, overrides: Partial<Deps> = {}) {
  const deps: Deps = {
    api: liveApi,
    makeTransport: (id) => createSegmentTransport(id),
    flushMs: 30_000,
    ...overrides,
  };
  const depsRef = useRef(deps);
  depsRef.current = deps;
  const cameraRef = useRef(camera);
  cameraRef.current = camera;

  const [phase, setPhase] = useState<GoLivePhase>("idle");
  const [stream, setStream] = useState<LiveStreamDto | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [stats, setStats] = useState<QueueStats>(EMPTY);
  const [now, setNow] = useState(Date.now());

  const phaseRef = useRef<GoLivePhase>("idle");
  const queue = useRef<SegmentQueue | null>(null);
  const streamRef = useRef<LiveStreamDto | null>(null);
  const loop = useRef<Promise<unknown>>(Promise.resolve());
  const stopRequested = useRef(false);
  const stopped = useRef(false);
  const ending = useRef(false);
  const startedAt = useRef(Date.now());
  const endRef = useRef<() => Promise<void>>(async () => {});

  const go = (next: GoLivePhase) => {
    phaseRef.current = next;
    setPhase(next);
  };

  const stopCamera = () => {
    if (stopped.current) return;
    stopped.current = true;
    stopRequested.current = true;
    cameraRef.current.stop();
  };

  const end = useCallback(async () => {
    const s = streamRef.current;
    if (!s || ending.current || phaseRef.current === "ended") return;
    ending.current = true;
    go("ending");
    stopCamera();
    await loop.current; // the partial chunk produced by stop() is enqueued before the loop returns
    await queue.current?.flush(depsRef.current.flushMs);
    try {
      const done = await depsRef.current.api.end(s.id);
      queue.current?.stop();
      setStream(done);
      go("ended");
    } catch (err) {
      setError(`Couldn't end the stream: ${messageOf(err)}`);
      go("end_failed");
    } finally {
      ending.current = false;
    }
  }, []);
  endRef.current = end;

  const start = useCallback(async (rawTitle: string) => {
    if (phaseRef.current !== "idle") return;
    const title = rawTitle.trim();
    if (!title || title.length > TITLE_MAX) {
      setError(`Add a title (1–${TITLE_MAX} characters).`);
      return;
    }
    setError(null);
    go("starting");
    let created: LiveStreamDto;
    try {
      created = await depsRef.current.api.create({ title });
    } catch (err) {
      setError(`Couldn't start the stream: ${messageOf(err)}`);
      go("idle");
      return;
    }
    streamRef.current = created;
    setStream(created);
    stopRequested.current = false;
    stopped.current = false;

    const q = createSegmentQueue({ transport: depsRef.current.makeTransport(created.id) });
    queue.current = q;
    q.subscribe((s) => {
      setStats(s);
      if (s.fatal) {
        setError(s.fatal);
        stopCamera();
      } else if (shouldAutoEnd(s.pending) && phaseRef.current === "live") {
        setError("Connection too slow — the stream was ended.");
        void endRef.current();
      }
    });

    startedAt.current = Date.now();
    go("live");
    loop.current = runRecorderLoop({
      record: () => cameraRef.current.record(),
      onChunk: (seq, uri) => q.enqueue({ seq, uri }),
      onError: () => undefined,
      shouldStop: () => stopRequested.current,
      sleep: depsRef.current.sleep,
      backlog: () => q.stats().pending,
    }).then((result) => {
      if (!result.ok && phaseRef.current === "live") {
        setError(`Recording stopped: couldn't record (${result.reason}).`);
        void endRef.current();
      }
    });
  }, []);

  useEffect(() => {
    if (phase !== "live") return;
    const id = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(id);
  }, [phase]);

  // Leaving the screen while live ends the stream (best effort).
  useEffect(
    () => () => {
      if (phaseRef.current === "live") void endRef.current();
    },
    [],
  );

  const health: Health = streamHealth(stats, { online: true, now, startedAt: startedAt.current });

  return { phase, stream, error, stats, health, start, end };
}
