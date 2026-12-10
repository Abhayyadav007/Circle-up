import { FakeWebSocket } from "@/test/fakeWebSocket";

import { PodsSocket } from "../realtime/socket";

beforeEach(() => {
  jest.useFakeTimers();
  FakeWebSocket.reset();
});
afterEach(() => jest.useRealTimers());

const make = (over: Partial<ConstructorParameters<typeof PodsSocket>[0]> = {}) =>
  new PodsSocket({
    url: async () => "ws://x/ws?token=t1",
    WebSocketImpl: FakeWebSocket as unknown as typeof WebSocket,
    random: () => 0.5,
    ...over,
  });

const flush = async () => {
  await Promise.resolve();
  await Promise.resolve();
};

describe("PodsSocket", () => {
  it("connects_to_the_url_and_reports_open", async () => {
    const s = make();
    const status = jest.fn();
    s.onStatus(status);
    s.connect();
    await flush();
    expect(FakeWebSocket.last().url).toBe("ws://x/ws?token=t1");
    FakeWebSocket.last().open();
    expect(status).toHaveBeenLastCalledWith("open", { reconnected: false });
  });

  it("delivers_parsed_frames_and_ignores_garbage", async () => {
    const s = make();
    const got = jest.fn();
    s.onFrame(got);
    s.connect();
    await flush();
    FakeWebSocket.last().open();
    FakeWebSocket.last().receive({ type: "ping" });
    FakeWebSocket.last().receive("{not json");
    FakeWebSocket.last().receive("42");
    expect(got).toHaveBeenCalledTimes(1);
    expect(got).toHaveBeenCalledWith({ type: "ping" });
  });

  it("send_returns_false_when_not_open_and_true_when_open", async () => {
    const s = make();
    s.connect();
    await flush();
    expect(s.send({ a: 1 })).toBe(false);
    FakeWebSocket.last().open();
    expect(s.send({ a: 1 })).toBe(true);
    expect(FakeWebSocket.last().sentFrames()).toEqual([{ a: 1 }]);
  });

  it("reconnects_with_backoff_after_an_unexpected_drop", async () => {
    const s = make();
    const status = jest.fn();
    s.onStatus(status);
    s.connect();
    await flush();
    FakeWebSocket.last().open();
    FakeWebSocket.last().drop();
    expect(status).toHaveBeenLastCalledWith("reconnecting", undefined);
    expect(FakeWebSocket.instances).toHaveLength(1);
    jest.advanceTimersByTime(999);
    await flush();
    expect(FakeWebSocket.instances).toHaveLength(1);
    jest.advanceTimersByTime(1);
    await flush();
    expect(FakeWebSocket.instances).toHaveLength(2);
    FakeWebSocket.last().open();
    expect(status).toHaveBeenLastCalledWith("open", { reconnected: true });
  });

  it("backoff_grows_while_failing_and_resets_after_a_successful_open", async () => {
    const s = make();
    s.connect();
    await flush();
    FakeWebSocket.last().drop(); // never opened: attempt 0 -> 1s
    jest.advanceTimersByTime(1000);
    await flush();
    FakeWebSocket.last().drop(); // attempt 1 -> 2s
    jest.advanceTimersByTime(1999);
    await flush();
    expect(FakeWebSocket.instances).toHaveLength(2);
    jest.advanceTimersByTime(1);
    await flush();
    expect(FakeWebSocket.instances).toHaveLength(3);
    FakeWebSocket.last().open();
    FakeWebSocket.last().drop(); // reset -> 1s again
    jest.advanceTimersByTime(1000);
    await flush();
    expect(FakeWebSocket.instances).toHaveLength(4);
  });

  it("close_stops_reconnecting", async () => {
    const s = make();
    const status = jest.fn();
    s.onStatus(status);
    s.connect();
    await flush();
    FakeWebSocket.last().open();
    s.close();
    jest.advanceTimersByTime(60_000);
    await flush();
    expect(FakeWebSocket.instances).toHaveLength(1);
    expect(status).toHaveBeenLastCalledWith("closed", undefined);
  });

  it("fetches_a_fresh_url_on_every_attempt", async () => {
    let n = 0;
    const s = make({ url: async () => `ws://x/ws?token=t${++n}` });
    s.connect();
    await flush();
    FakeWebSocket.last().drop();
    jest.advanceTimersByTime(1000);
    await flush();
    expect(FakeWebSocket.instances.map((i) => i.url)).toEqual(["ws://x/ws?token=t1", "ws://x/ws?token=t2"]);
  });

  it("retries_when_the_url_provider_fails", async () => {
    let n = 0;
    const s = make({
      url: async () => {
        if (++n === 1) throw new Error("no token");
        return "ws://x/ws?token=ok";
      },
    });
    s.connect();
    await flush();
    expect(FakeWebSocket.instances).toHaveLength(0);
    jest.advanceTimersByTime(1000);
    await flush();
    expect(FakeWebSocket.instances).toHaveLength(1);
  });

  it("connect_is_idempotent", async () => {
    const s = make();
    s.connect();
    s.connect();
    await flush();
    expect(FakeWebSocket.instances).toHaveLength(1);
  });

  it("unsubscribed_listeners_get_nothing", async () => {
    const s = make();
    const got = jest.fn();
    const off = s.onFrame(got);
    s.connect();
    await flush();
    FakeWebSocket.last().open();
    off();
    FakeWebSocket.last().receive({ type: "x" });
    expect(got).not.toHaveBeenCalled();
  });

  it("a_stale_socket_closing_after_a_new_one_started_does_not_trigger_another_reconnect", async () => {
    const s = make();
    s.connect();
    await flush();
    const first = FakeWebSocket.last();
    first.drop();
    jest.advanceTimersByTime(1000);
    await flush();
    first.onclose?.({ code: 1006 }); // late duplicate close
    jest.advanceTimersByTime(60_000);
    await flush();
    expect(FakeWebSocket.instances).toHaveLength(2);
  });
});
