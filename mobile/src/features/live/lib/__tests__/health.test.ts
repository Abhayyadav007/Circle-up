import { shouldAutoEnd, streamHealth } from "../health";

const base = { networkDown: false, pending: 0, lastSuccessAt: 1_000, fatal: null, failures: 0, uploaded: 1 };
const at = (now: number, over: object = {}, online = true) =>
  streamHealth({ ...base, ...over }, { online, now, startedAt: 0 });

describe("streamHealth", () => {
  it("is_good_when_the_backlog_is_small_and_uploads_are_recent", () => {
    expect(at(5_000, { pending: 1 }).level).toBe("good");
  });
  it("is_offline_without_a_connection_regardless_of_backlog", () => {
    expect(at(5_000, { pending: 0 }, false).level).toBe("offline");
  });
  it("is_offline_when_the_last_upload_attempt_hit_a_network_error", () => {
    expect(at(5_000, { pending: 2, networkDown: true }).level).toBe("offline");
  });
  it("is_degraded_above_8_pending_segments", () => {
    expect(at(5_000, { pending: 9 }).level).toBe("degraded");
    expect(at(5_000, { pending: 8 }).level).toBe("good");
  });
  it("is_stalled_when_segments_wait_and_nothing_uploaded_for_20_seconds", () => {
    expect(at(25_000, { pending: 2 }).level).toBe("stalled");
  });
  it("is_not_stalled_when_idle_with_nothing_pending", () => {
    expect(at(60_000, { pending: 0 }).level).toBe("good");
  });
  it("measures_stall_from_start_when_nothing_has_uploaded_yet", () => {
    expect(at(30_000, { pending: 1, lastSuccessAt: null }).level).toBe("stalled");
    expect(at(10_000, { pending: 1, lastSuccessAt: null }).level).toBe("good");
  });
  it("is_failed_on_a_fatal_queue_error", () => {
    const h = at(1_000, { fatal: "Upload rejected (403)" });
    expect(h.level).toBe("failed");
    expect(h.label).toMatch(/403/);
  });
  it("labels_every_level_for_the_ui", () => {
    for (const over of [{}, { pending: 9 }, { pending: 3 }]) expect(at(25_000, over).label.length).toBeGreaterThan(0);
  });
});

describe("shouldAutoEnd", () => {
  it("ends_the_stream_only_at_30_or_more_pending_segments", () => {
    expect(shouldAutoEnd(29)).toBe(false);
    expect(shouldAutoEnd(30)).toBe(true);
  });
});
