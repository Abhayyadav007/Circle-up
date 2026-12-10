import { THROTTLE_BACKLOG } from "./health";

export type LoopResult = { ok: true } | { ok: false; reason: string };

const MAX_CONSECUTIVE_FAILURES = 5;

/**
 * Records consecutive chunks until `shouldStop()`. A seq number is only consumed once
 * a chunk file exists, so retries never leave gaps. The chunk returned while stopping
 * (a partial one) is still emitted. Recording pauses while the upload backlog is large.
 */
export async function runRecorderLoop(opts: {
  record: () => Promise<{ uri: string } | undefined>;
  onChunk: (seq: number, uri: string) => void;
  onError: (message: string) => void;
  shouldStop: () => boolean;
  sleep?: (ms: number) => Promise<void>;
  backlog?: () => number;
  firstSeq?: number;
}): Promise<LoopResult> {
  const sleep = opts.sleep ?? ((ms: number) => new Promise<void>((r) => setTimeout(r, ms)));
  let seq = opts.firstSeq ?? 0;
  let failures = 0;

  while (!opts.shouldStop()) {
    while (opts.backlog && opts.backlog() >= THROTTLE_BACKLOG && !opts.shouldStop()) await sleep(1000);
    if (opts.shouldStop()) break;

    let message = "Recorder returned no data";
    let uri: string | undefined;
    try {
      uri = (await opts.record())?.uri;
    } catch (err) {
      message = err instanceof Error ? err.message : String(err);
    }

    if (uri) {
      opts.onChunk(seq++, uri);
      failures = 0;
    } else {
      failures += 1;
      opts.onError(message);
      if (failures >= MAX_CONSECUTIVE_FAILURES) return { ok: false, reason: message };
      await sleep(500);
    }
  }
  return { ok: true };
}
