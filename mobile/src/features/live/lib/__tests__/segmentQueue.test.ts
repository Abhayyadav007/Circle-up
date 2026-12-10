import { backoffMs, createSegmentQueue, type Segment, type Transport } from "../segmentQueue";

const seg = (seq: number): Segment => ({ seq, uri: `file:///c${seq}.mp4` });

function harness(responses: (number | "net")[] = [], opts: { online?: boolean } = {}) {
  const sent: number[] = [];
  const delays: number[] = [];
  let i = 0;
  const transport: Transport = jest.fn(async (s) => {
    const r = responses[i++] ?? 200;
    if (r === "net") throw new Error("Network Error");
    if (r < 300) sent.push(s.seq);
    return { status: r };
  });
  const q = createSegmentQueue({
    transport,
    sleep: async (ms) => {
      delays.push(ms);
    },
    random: () => 0,
    online: opts.online ?? true,
  });
  return { q, sent, delays, transport };
}

describe("backoffMs", () => {
  it("grows_exponentially_and_caps_at_10_seconds", () => {
    expect([1, 2, 3, 4, 5, 6, 7].map((n) => backoffMs(n, () => 0))).toEqual([500, 1000, 2000, 4000, 8000, 10000, 10000]);
  });
  it("adds_up_to_25_percent_jitter", () => {
    expect(backoffMs(1, () => 1)).toBe(625);
  });
});

describe("segment queue", () => {
  it("uploads_segments_in_enqueue_order_one_at_a_time", async () => {
    const { q, sent } = harness();
    q.enqueue(seg(0));
    q.enqueue(seg(1));
    q.enqueue(seg(2));
    expect(await q.flush(1000)).toBe(true);
    expect(sent).toEqual([0, 1, 2]);
    expect(q.stats()).toMatchObject({ pending: 0, uploaded: 3, failures: 0, fatal: null });
  });

  it("retries_network_errors_and_5xx_with_backoff_without_reordering", async () => {
    const { q, sent, delays } = harness(["net", 503, 200, 200]);
    q.enqueue(seg(0));
    q.enqueue(seg(1));
    await q.flush(1000);
    expect(sent).toEqual([0, 1]);
    expect(delays).toEqual([500, 1000]);
    expect(q.stats().failures).toBe(2);
  });

  it("a_409_ended_stream_is_fatal_and_shows_the_server_message", async () => {
    const transport = jest.fn(async () => ({ status: 409, message: "this stream has ended" }));
    const q = createSegmentQueue({ transport, sleep: async () => {} });
    q.enqueue(seg(0));
    expect(await q.flush(1000)).toBe(false);
    expect(q.stats()).toMatchObject({ uploaded: 0, fatal: "Upload rejected: this stream has ended" });
    expect(transport).toHaveBeenCalledTimes(1);
  });

  it("a_409_expected_segment_is_retried", async () => {
    const transport = jest
      .fn()
      .mockResolvedValueOnce({ status: 409, message: "expected segment 0, got 1" })
      .mockResolvedValue({ status: 200 });
    const q = createSegmentQueue({ transport, sleep: async () => {} });
    q.enqueue(seg(1));
    expect(await q.flush(1000)).toBe(true);
    expect(transport).toHaveBeenCalledTimes(2);
  });

  it("a_409_expected_segment_gives_up_after_5_attempts", async () => {
    const transport = jest.fn(async () => ({ status: 409, message: "expected segment 0, got 3" }));
    const q = createSegmentQueue({ transport, sleep: async () => {} });
    q.enqueue(seg(3));
    expect(await q.flush(1000)).toBe(false);
    expect(transport).toHaveBeenCalledTimes(5);
  });

  it.each([401, 403, 404, 410, 413])("status_%i_is_fatal_and_stops_the_queue", async (status) => {
    const { q, transport } = harness([status]);
    q.enqueue(seg(0));
    q.enqueue(seg(1));
    expect(await q.flush(1000)).toBe(false);
    expect(q.stats().fatal).toMatch(String(status));
    expect(transport).toHaveBeenCalledTimes(1);
  });

  it("pauses_while_offline_and_resumes_in_order_when_back_online", async () => {
    const { q, sent, transport } = harness([], { online: false });
    q.enqueue(seg(0));
    q.enqueue(seg(1));
    await new Promise((r) => setTimeout(r, 5));
    expect(transport).not.toHaveBeenCalled();
    expect(q.stats().pending).toBe(2);
    q.setOnline(true);
    expect(await q.flush(1000)).toBe(true);
    expect(sent).toEqual([0, 1]);
  });

  it("going_offline_mid_stream_holds_the_backlog_and_keeps_every_seq", async () => {
    const { q, sent } = harness();
    q.enqueue(seg(0));
    await q.flush(1000);
    q.setOnline(false);
    q.enqueue(seg(1));
    q.enqueue(seg(2));
    expect(q.stats().pending).toBe(2);
    q.setOnline(true);
    await q.flush(1000);
    expect(sent).toEqual([0, 1, 2]);
  });

  it("ignores_a_duplicate_enqueue_of_the_same_seq", async () => {
    const { q, sent } = harness();
    q.enqueue(seg(0));
    q.enqueue(seg(0));
    await q.flush(1000);
    expect(sent).toEqual([0]);
  });

  it("flush_times_out_with_false_when_the_network_never_recovers", async () => {
    const { q } = harness([], { online: false });
    q.enqueue(seg(0));
    expect(await q.flush(20)).toBe(false);
    expect(q.stats().pending).toBe(1);
  });

  it("flush_resolves_true_immediately_when_empty", async () => {
    expect(await harness().q.flush(10)).toBe(true);
  });

  it("stop_prevents_further_uploads", async () => {
    const { q, transport } = harness();
    q.stop();
    q.enqueue(seg(0));
    await new Promise((r) => setTimeout(r, 5));
    expect(transport).not.toHaveBeenCalled();
  });

  it("notifies_listeners_on_every_change", async () => {
    const { q } = harness();
    const seen: number[] = [];
    q.subscribe((s) => seen.push(s.uploaded));
    q.enqueue(seg(0));
    await q.flush(1000);
    expect(seen[seen.length - 1]).toBe(1);
  });

  it("records_the_time_of_the_last_successful_upload", async () => {
    const { q } = harness();
    expect(q.stats().lastSuccessAt).toBeNull();
    q.enqueue(seg(0));
    await q.flush(1000);
    expect(q.stats().lastSuccessAt).not.toBeNull();
  });

  it("flags_networkDown_after_a_thrown_network_error_and_clears_it_on_success", async () => {
    const { q } = harness(["net", 200]);
    const seen: boolean[] = [];
    q.subscribe((s) => seen.push(s.networkDown));
    q.enqueue(seg(0));
    await q.flush(1000);
    expect(seen).toContain(true);
    expect(q.stats().networkDown).toBe(false);
  });

  it("a_5xx_is_not_a_network_outage", async () => {
    const { q } = harness([503, 200]);
    const seen: boolean[] = [];
    q.subscribe((s) => seen.push(s.networkDown));
    q.enqueue(seg(0));
    await q.flush(1000);
    expect(seen).not.toContain(true);
  });
});
