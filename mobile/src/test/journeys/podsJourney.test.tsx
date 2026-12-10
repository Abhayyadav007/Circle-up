import { act, fireEvent, screen, waitFor } from "@testing-library/react-native";

import { FakeWebSocket } from "@/test/fakeWebSocket";
import { installMockBackend } from "@/test/fixtures";
import { installPodsMock, makeMessage } from "@/test/fixtures/pods";
import { http } from "@/test/mockHttp";

import { press, renderApp, signedIn, tapTab } from "./harness";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("expo-av", () => require("@/test/expoAvMock"));

const realWebSocket = global.WebSocket;
beforeEach(() => {
  FakeWebSocket.reset();
  (global as unknown as { WebSocket: unknown }).WebSocket = FakeWebSocket;
  installMockBackend();
  installPodsMock();
  signedIn();
});
afterEach(() => {
  (global as unknown as { WebSocket: unknown }).WebSocket = realWebSocket;
});

describe("journey: Pods tab -> pod -> channel -> live chat", () => {
  it("opens_a_pod_chats_live_and_sends_a_message", async () => {
    renderApp();
    await tapTab("Pods");
    expect(await screen.findByText("Rustaceans")).toBeTruthy();
    expect(screen.getByLabelText("3 unread")).toBeTruthy();

    await press("Rustaceans");
    expect(await screen.findByText("general")).toBeTruthy();
    expect(screen.getByText("AB12CD34")).toBeTruthy();

    await press("general");
    expect(await screen.findByText("welcome to the pod")).toBeTruthy();
    expect(screen.getByText("who is joining?")).toBeTruthy();

    // The chat leased the socket: it connects and subscribes.
    await waitFor(() => expect(FakeWebSocket.instances.length).toBeGreaterThan(0));
    act(() => FakeWebSocket.last().open());
    expect(FakeWebSocket.last().url).toContain("/pods/ws?token=access-1");
    expect(FakeWebSocket.last().sentFrames()).toContainEqual({ type: "subscribe", channel_id: "c1" });

    // A live message from someone else.
    act(() =>
      FakeWebSocket.last().receive({
        type: "message.created",
        channel_id: "c1",
        message: makeMessage({ id: "m7", body: "live from bob", created_at: "2026-12-10T10:00:07Z", updated_at: "2026-12-10T10:00:07Z" }),
      }),
    );
    expect(await screen.findByText("live from bob")).toBeTruthy();

    // Optimistic send.
    http.on("POST", "/pods/channels/c1/messages", (req) => {
      const b = req.body as { body: string; client_nonce: string };
      return makeMessage({ id: "m8", body: b.body, client_nonce: b.client_nonce, created_at: "2026-12-10T10:00:08Z", updated_at: "2026-12-10T10:00:08Z" });
    });
    fireEvent.changeText(screen.getByPlaceholderText("Message"), "count me in");
    await act(async () => {
      fireEvent.press(screen.getByLabelText("Send"));
    });
    await waitFor(() => expect(http.callsTo("POST", "/pods/channels/c1/messages")).toHaveLength(1));
    expect(await screen.findByText("count me in")).toBeTruthy();
    expect(screen.queryByText("Sending…")).toBeNull();
  });

  it("discovers_and_joins_a_public_pod", async () => {
    http.on("POST", "/pods/p2/join", { id: "p2", name: "Chess Club", is_member: true });
    renderApp();
    await tapTab("Pods");
    await press("Discover");
    expect(await screen.findByText("Chess Club")).toBeTruthy();
    await press("Join Chess Club");
    await waitFor(() => expect(http.callsTo("POST", "/pods/p2/join")).toHaveLength(1));
  });
});
