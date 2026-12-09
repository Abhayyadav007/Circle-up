import { runRecorderLoop } from "../recorderLoop";

function setup(results: Array<{ uri: string } | undefined | Error>, stopAfter = results.length) {
  const chunks: Array<[number, string]> = [];
  const errors: string[] = [];
  let calls = 0;
  let stop = false;
  const record = jest.fn(async () => {
    const r = results[calls++];
    if (calls >= stopAfter) stop = true;
    if (r instanceof Error) throw r;
    return r;
  });
  const run = (extra: object = {}) =>
    runRecorderLoop({
      record,
      onChunk: (seq, uri) => chunks.push([seq, uri]),
      onError: (m) => errors.push(m),
      shouldStop: () => stop,
      sleep: async () => {},
      ...extra,
    });
  return { run, chunks, errors, record, stopNow: () => (stop = true) };
}

describe("runRecorderLoop", () => {
  it("emits_consecutive_seq_numbers_starting_at_zero", async () => {
    const t = setup([{ uri: "a" }, { uri: "b" }, { uri: "c" }]);
    await t.run();
    expect(t.chunks).toEqual([[0, "a"], [1, "b"], [2, "c"]]);
  });
  it("does_not_consume_a_seq_when_a_chunk_fails_so_there_are_no_gaps", async () => {
    const t = setup([{ uri: "a" }, new Error("boom"), undefined, { uri: "b" }]);
    await t.run();
    expect(t.chunks).toEqual([[0, "a"], [1, "b"]]);
    expect(t.errors).toHaveLength(2);
  });
  it("gives_up_after_5_consecutive_failures_and_reports_it", async () => {
    const t = setup(Array.from({ length: 10 }, () => new Error("camera busy")), 99);
    const result = await t.run();
    expect(result).toEqual({ ok: false, reason: expect.stringMatching(/camera busy/) });
    expect(t.record).toHaveBeenCalledTimes(5);
  });
  it("a_success_resets_the_failure_counter", async () => {
    const e = new Error("x");
    const t = setup([e, e, e, e, { uri: "a" }, e, e, e, e, { uri: "b" }]);
    expect((await t.run()).ok).toBe(true);
    expect(t.chunks.map((c) => c[1])).toEqual(["a", "b"]);
  });
  it("keeps_the_last_partial_chunk_produced_when_stopping", async () => {
    const t = setup([{ uri: "a" }, { uri: "last-partial" }], 2);
    await t.run();
    expect(t.chunks[1]).toEqual([1, "last-partial"]);
  });
  it("does_not_record_at_all_if_already_stopped", async () => {
    const t = setup([{ uri: "a" }]);
    t.stopNow();
    await t.run();
    expect(t.record).not.toHaveBeenCalled();
  });
  it("can_resume_from_a_given_first_seq", async () => {
    const t = setup([{ uri: "a" }]);
    await t.run({ firstSeq: 7 });
    expect(t.chunks).toEqual([[7, "a"]]);
  });
  it("pauses_recording_while_the_backlog_is_too_large", async () => {
    let backlog = 40;
    const t = setup([{ uri: "a" }], 1);
    const sleeps: number[] = [];
    await t.run({
      backlog: () => backlog,
      sleep: async (ms: number) => {
        sleeps.push(ms);
        backlog = 0;
      },
    });
    // backlog >= 30 is handled by auto-end in the caller; the loop only throttles at >= 15
    expect(sleeps.length).toBe(1);
    expect(t.chunks).toHaveLength(1);
  });
});
