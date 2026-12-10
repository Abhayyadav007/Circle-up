import { act, renderHook, waitFor } from "@testing-library/react-native";

import { makeEndedStream, makeLiveStream } from "@/test/fixtures";

import { useGoLive } from "../hooks/useGoLive";
import type { Transport } from "../lib/segmentQueue";

/** A camera whose chunks the test completes by hand; stop() finishes the current chunk. */
function fakeCamera() {
  const pending: ((r: { uri: string } | undefined) => void)[] = [];
  let n = 0;
  return {
    record: jest.fn(() => new Promise<{ uri: string } | undefined>((res) => pending.push(res))),
    stop: jest.fn(() => {
      pending.shift()?.({ uri: `file:///partial.mp4` });
    }),
    finishChunk: () => pending.shift()?.({ uri: `file:///c${n++}.mp4` }),
    failChunk: () => pending.shift()?.(undefined),
    waiting: () => pending.length,
  };
}

function setup(transport: Transport = async () => ({ status: 200 }), over: Record<string, unknown> = {}) {
  const camera = fakeCamera();
  const api = {
    create: jest.fn(async () => makeLiveStream()),
    end: jest.fn(async () => makeEndedStream()),
  };
  const makeTransport = jest.fn(() => transport);
  const hook = renderHook(() =>
    useGoLive(camera, { api: api as never, makeTransport, sleep: async () => {}, flushMs: 200, ...over }),
  );
  return { camera, api, makeTransport, hook };
}

const started = async (t: ReturnType<typeof setup>, title = "My show") => {
  await act(async () => {
    await t.hook.result.current.start(title);
  });
};

describe("useGoLive", () => {
  it("rejects_an_empty_or_too_long_title_without_calling_the_api", async () => {
    const t = setup();
    await started(t, "   ");
    expect(t.hook.result.current.error).toMatch(/title/i);
    await started(t, "x".repeat(101));
    expect(t.api.create).not.toHaveBeenCalled();
    expect(t.hook.result.current.phase).toBe("idle");
  });

  it("start_creates_the_stream_with_a_trimmed_title_and_begins_recording", async () => {
    const t = setup();
    await started(t, "  Hello 🎉  ");
    expect(t.api.create).toHaveBeenCalledWith({ title: "Hello 🎉" });
    expect(t.hook.result.current.phase).toBe("live");
    expect(t.hook.result.current.stream?.id).toBe("l1");
    await waitFor(() => expect(t.camera.record).toHaveBeenCalled());
  });

  it("uploads_each_finished_chunk_with_consecutive_seq", async () => {
    const sent: number[] = [];
    const t = setup(async (s) => (sent.push(s.seq), { status: 200 }));
    await started(t);
    await waitFor(() => expect(t.camera.waiting()).toBe(1));
    await act(async () => t.camera.finishChunk());
    await waitFor(() => expect(t.camera.waiting()).toBe(1));
    await act(async () => t.camera.finishChunk());
    await waitFor(() => expect(sent).toEqual([0, 1]));
    expect(t.makeTransport).toHaveBeenCalledWith("l1");
  });

  it("a_create_failure_returns_to_idle_with_a_message", async () => {
    const t = setup();
    t.api.create.mockRejectedValue({ status: 500, message: "boom" });
    await started(t);
    expect(t.hook.result.current.phase).toBe("idle");
    expect(t.hook.result.current.error).toMatch(/boom|start/i);
  });

  it("end_stops_the_camera_uploads_the_last_chunk_then_ends_the_stream", async () => {
    const sent: number[] = [];
    const t = setup(async (s) => (sent.push(s.seq), { status: 200 }));
    await started(t);
    await waitFor(() => expect(t.camera.waiting()).toBe(1));
    await act(async () => {
      await t.hook.result.current.end();
    });
    expect(t.camera.stop).toHaveBeenCalled();
    expect(sent).toEqual([0]); // the partial chunk produced on stop
    expect(t.api.end).toHaveBeenCalledWith("l1");
    expect(t.hook.result.current.phase).toBe("ended");
    expect(t.hook.result.current.stream?.vod_video_id).toBe("v77");
  });

  it("pressing_end_twice_only_ends_once", async () => {
    const t = setup();
    await started(t);
    await waitFor(() => expect(t.camera.waiting()).toBe(1));
    await act(async () => {
      await Promise.all([t.hook.result.current.end(), t.hook.result.current.end()]);
    });
    expect(t.api.end).toHaveBeenCalledTimes(1);
  });

  it("a_failed_end_can_be_retried_without_recording_again", async () => {
    const t = setup();
    t.api.end.mockRejectedValueOnce({ status: 500, message: "down" });
    await started(t);
    await waitFor(() => expect(t.camera.waiting()).toBe(1));
    await act(async () => {
      await t.hook.result.current.end();
    });
    expect(t.hook.result.current.phase).toBe("end_failed");
    await act(async () => {
      await t.hook.result.current.end();
    });
    expect(t.hook.result.current.phase).toBe("ended");
    expect(t.api.end).toHaveBeenCalledTimes(2);
    expect(t.camera.stop).toHaveBeenCalledTimes(1);
  });

  it("still_ends_the_stream_when_the_upload_backlog_cannot_flush_in_time", async () => {
    const t = setup(async () => {
      throw new Error("Network Error");
    });
    await started(t);
    await waitFor(() => expect(t.camera.waiting()).toBe(1));
    await act(async () => t.camera.finishChunk());
    await act(async () => {
      await t.hook.result.current.end();
    });
    expect(t.api.end).toHaveBeenCalled();
    expect(t.hook.result.current.phase).toBe("ended");
  });

  it("a_fatal_upload_rejection_stops_recording_and_surfaces_the_reason", async () => {
    const t = setup(async () => ({ status: 403 }));
    await started(t);
    await waitFor(() => expect(t.camera.waiting()).toBe(1));
    await act(async () => t.camera.finishChunk());
    await waitFor(() => expect(t.hook.result.current.health.level).toBe("failed"));
    expect(t.hook.result.current.health.label).toMatch(/403/);
    expect(t.camera.stop).toHaveBeenCalled();
  });

  it("network_errors_show_an_offline_health_without_losing_chunks", async () => {
    let online = false;
    const sent: number[] = [];
    const t = setup(async (s) => {
      if (!online) throw new Error("Network Error");
      sent.push(s.seq);
      return { status: 200 };
    });
    await started(t);
    await waitFor(() => expect(t.camera.waiting()).toBe(1));
    await act(async () => t.camera.finishChunk());
    await waitFor(() => expect(t.hook.result.current.health.level).toBe("offline"));
    expect(t.hook.result.current.stats.pending).toBe(1);
    online = true;
    await waitFor(() => expect(sent).toEqual([0]), { timeout: 3000 });
  });

  it("gives_up_with_a_message_when_the_camera_keeps_failing", async () => {
    const t = setup();
    await started(t);
    for (let i = 0; i < 5; i++) {
      await waitFor(() => expect(t.camera.waiting()).toBe(1));
      await act(async () => t.camera.failChunk());
    }
    await waitFor(() => expect(t.hook.result.current.error).toMatch(/record/i));
    expect(t.api.end).toHaveBeenCalled();
  });
});
