import { act, fireEvent, screen, waitFor, within } from "@testing-library/react-native";
import type { ReactElement } from "react";

import type { RootStackScreenProps } from "@/navigation/types";
import { FakeWebSocket } from "@/test/fakeWebSocket";
import { makeChannel, makeMessage, makePod, makePodUser } from "@/test/fixtures/pods";
import { makeProfile } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { ChatScreen } from "../screens/ChatScreen";
import { PodsRealtimeProvider } from "../realtime/PodsRealtimeProvider";
import { PodsSocket } from "../realtime/socket";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const goBack = jest.fn();
const setOptions = jest.fn();
let socket: PodsSocket;

const msg = (n: number, over = {}) =>
  makeMessage({ id: `m${n}`, body: `msg ${n}`, created_at: `2026-12-10T10:00:0${n}Z`, updated_at: `2026-12-10T10:00:0${n}Z`, ...over });
const mine = (n: number, over = {}) => msg(n, { author: makePodUser({ id: "me", username: "me", display_name: "Me" }), ...over });

function renderChat(): ReturnType<typeof renderWithProviders> {
  socket = new PodsSocket({ url: async () => "ws://x", WebSocketImpl: FakeWebSocket as unknown as typeof WebSocket, random: () => 0 });
  const props = {
    route: { key: "k", name: "PodChat", params: { podId: "p1", channelId: "c1", channelName: "general" } },
    navigation: { goBack, setOptions },
  } as unknown as RootStackScreenProps<"PodChat">;
  const ui: ReactElement = (
    <PodsRealtimeProvider socket={socket}>
      <ChatScreen {...props} />
    </PodsRealtimeProvider>
  );
  return renderWithProviders(ui);
}

const send = (text: string) => {
  fireEvent.changeText(screen.getByPlaceholderText("Message"), text);
  fireEvent.press(screen.getByLabelText("Send"));
};
const openActions = async (text: string) => {
  fireEvent(await screen.findByText(text), "longPress");
};

beforeEach(() => {
  http.reset();
  FakeWebSocket.reset();
  goBack.mockReset();
  setOptions.mockReset();
  http.on("GET", "/profiles/me", makeProfile({ id: "me", username: "me", display_name: "Me" }));
  http.on("GET", "/pods/p1", makePod({ my_role: "member" }));
  http.on("GET", "/pods/p1/channels", { items: [makeChannel({ id: "c1" }), makeChannel({ id: "c2", name: "news", kind: "announcement" })], next_cursor: null });
  http.on("GET", "/pods/channels/c1/messages", { items: [mine(3), msg(2), msg(1)], next_cursor: null });
  http.on("POST", "/pods/channels/c1/read", null);
});

describe("<ChatScreen /> (HTTP + socket mocked)", () => {
  it("shows_history_and_titles_the_screen_with_the_channel", async () => {
    renderChat();
    expect(await screen.findByText("msg 1")).toBeTruthy();
    expect(screen.getByText("msg 2")).toBeTruthy();
    expect(screen.getByText("msg 3")).toBeTruthy();
    expect(setOptions).toHaveBeenCalledWith(expect.objectContaining({ title: "# general" }));
  });

  it("an_empty_channel_invites_the_first_message", async () => {
    http.on("GET", "/pods/channels/c1/messages", { items: [], next_cursor: null });
    renderChat();
    expect(await screen.findByText("No messages yet. Say hello!")).toBeTruthy();
  });

  it("sends_optimistically_and_clears_the_composer", async () => {
    http.on("POST", "/pods/channels/c1/messages", (req) => {
      const b = req.body as { body: string; client_nonce: string };
      return msg(9, { body: b.body, client_nonce: b.client_nonce, author: makePodUser({ id: "me", username: "me", display_name: "Me" }), created_at: "2026-12-10T10:00:09Z" });
    });
    renderChat();
    await screen.findByText("msg 1");
    send("brand new");
    expect(screen.getByText("brand new")).toBeTruthy();
    expect(screen.getByPlaceholderText("Message").props.value).toBe("");
    await waitFor(() => expect(http.callsTo("POST", "/pods/channels/c1/messages")).toHaveLength(1));
    await waitFor(() => expect(screen.queryByText("Sending…")).toBeNull());
    expect(screen.getAllByText("brand new")).toHaveLength(1);
  });

  it("a_failed_send_shows_retry_that_succeeds", async () => {
    http.fail("POST", "/pods/channels/c1/messages", 500);
    renderChat();
    await screen.findByText("msg 1");
    send("flaky");
    expect(await screen.findByText("Failed to send")).toBeTruthy();
    http.on("POST", "/pods/channels/c1/messages", (req) => {
      const b = req.body as { body: string; client_nonce: string };
      return msg(9, { body: b.body, client_nonce: b.client_nonce });
    });
    fireEvent.press(screen.getByText("Retry"));
    await waitFor(() => expect(screen.queryByText("Failed to send")).toBeNull());
  });

  it("rate_limit_errors_show_the_server_message", async () => {
    http.on("POST", "/pods/channels/c1/messages", () => {
      throw { status: 429, code: "rate_limited", message: "Slow down a little" };
    });
    renderChat();
    await screen.findByText("msg 1");
    send("spam");
    expect(await screen.findByText("Slow down a little")).toBeTruthy();
  });

  it("long_press_reply_sends_with_reply_to_id", async () => {
    http.on("POST", "/pods/channels/c1/messages", (req) => msg(9, { ...(req.body as object), body: "answer", client_nonce: (req.body as { client_nonce: string }).client_nonce }));
    renderChat();
    await openActions("msg 2");
    fireEvent.press(screen.getByLabelText("Reply"));
    expect(screen.getByText("Replying to Bob")).toBeTruthy();
    send("answer");
    await waitFor(() => expect(http.callsTo("POST", "/pods/channels/c1/messages")).toHaveLength(1));
    expect((http.callsTo("POST", "/pods/channels/c1/messages")[0]?.body as { reply_to_id: string }).reply_to_id).toBe("m2");
  });

  it("edits_my_own_message", async () => {
    http.on("PATCH", "/pods/messages/m3", msg(3, { body: "fixed", edited_at: "2026-12-10T10:09:00Z", updated_at: "2026-12-10T10:09:00Z", author: makePodUser({ id: "me", username: "me" }) }));
    renderChat();
    await openActions("msg 3");
    fireEvent.press(screen.getByLabelText("Edit"));
    expect(screen.getByPlaceholderText("Message").props.value).toBe("msg 3");
    send("fixed");
    await waitFor(() => expect(http.callsTo("PATCH", "/pods/messages/m3")[0]?.body).toEqual({ body: "fixed" }));
    expect(await screen.findByText("(edited)")).toBeTruthy();
  });

  it("members_can_delete_only_their_own_messages", async () => {
    renderChat();
    await openActions("msg 2"); // Bob's
    expect(screen.queryByLabelText("Delete")).toBeNull();
    expect(screen.queryByLabelText("Edit")).toBeNull();
    fireEvent.press(screen.getByLabelText("Close actions"));
    await openActions("msg 3"); // mine
    expect(screen.getByLabelText("Delete")).toBeTruthy();
  });

  it("admins_can_delete_anyones_message", async () => {
    http.on("GET", "/pods/p1", makePod({ my_role: "admin" }));
    http.on("DELETE", "/pods/messages/m2", null);
    renderChat();
    await waitFor(() => expect(http.callsTo("GET", "/pods/p1").length).toBeGreaterThan(0));
    await openActions("msg 2");
    await waitFor(() => expect(screen.getByLabelText("Delete")).toBeTruthy());
    expect(screen.queryByLabelText("Edit")).toBeNull(); // only authors edit
    fireEvent.press(screen.getByLabelText("Delete"));
    await waitFor(() => expect(http.callsTo("DELETE", "/pods/messages/m2")).toHaveLength(1));
    expect(await screen.findByText("Message deleted")).toBeTruthy();
  });

  it("reacts_from_the_actions_sheet_and_toggles_from_the_chip", async () => {
    const e = encodeURIComponent("🔥");
    http.on("PUT", `/pods/messages/m2/reactions/${e}`, { message_id: "m2", reactions: [{ emoji: "🔥", count: 1, me: true }] });
    http.on("DELETE", `/pods/messages/m2/reactions/${e}`, { message_id: "m2", reactions: [] });
    renderChat();
    await openActions("msg 2");
    fireEvent.press(screen.getByLabelText("React 🔥"));
    fireEvent.press(await screen.findByText("🔥 1"));
    await waitFor(() => expect(http.callsTo("DELETE", `/pods/messages/m2/reactions/${e}`)).toHaveLength(1));
    await waitFor(() => expect(screen.queryByText("🔥 1")).toBeNull());
  });

  it("announcement_channels_are_read_only_for_members_but_open_for_admins", async () => {
    http.on("GET", "/pods/channels/c2/messages", { items: [], next_cursor: null });
    // The chat opens on c2 (announcement) for this case.
    const props = (role: "member" | "admin") => {
      http.on("GET", "/pods/p1", makePod({ my_role: role }));
      return {
        route: { key: "k", name: "PodChat", params: { podId: "p1", channelId: "c2", channelName: "news" } },
        navigation: { goBack, setOptions },
      } as unknown as RootStackScreenProps<"PodChat">;
    };
    socket = new PodsSocket({ url: async () => "ws://x", WebSocketImpl: FakeWebSocket as unknown as typeof WebSocket });
    const { unmount } = renderWithProviders(
      <PodsRealtimeProvider socket={socket}>
        <ChatScreen {...props("member")} />
      </PodsRealtimeProvider>,
    );
    expect(await screen.findByText("Only admins can post in announcements.")).toBeTruthy();
    expect(screen.queryByPlaceholderText("Message")).toBeNull();
    unmount();

    socket = new PodsSocket({ url: async () => "ws://x", WebSocketImpl: FakeWebSocket as unknown as typeof WebSocket });
    renderWithProviders(
      <PodsRealtimeProvider socket={socket}>
        <ChatScreen {...props("admin")} />
      </PodsRealtimeProvider>,
    );
    expect(await screen.findByPlaceholderText("Message")).toBeTruthy();
  });

  it("shows_live_messages_typing_and_the_reconnecting_banner", async () => {
    renderChat();
    await screen.findByText("msg 1");
    await waitFor(() => expect(FakeWebSocket.instances.length).toBeGreaterThan(0));
    act(() => FakeWebSocket.last().open());
    act(() => FakeWebSocket.last().receive({ type: "message.created", channel_id: "c1", message: msg(5, { body: "live one" }) }));
    expect(await screen.findByText("live one")).toBeTruthy();
    act(() => FakeWebSocket.last().receive({ type: "typing", channel_id: "c1", user_id: "u7", username: "zed" }));
    expect(screen.getByText("zed is typing…")).toBeTruthy();
    expect(screen.queryByText("Reconnecting…")).toBeNull();
    act(() => FakeWebSocket.last().drop());
    expect(screen.getByText("Reconnecting…")).toBeTruthy();
  });

  it("scrolling_to_the_top_loads_older_messages", async () => {
    http.on("GET", "/pods/channels/c1/messages", (req) =>
      req.params?.cursor === "older" ? { items: [msg(1)], next_cursor: null } : { items: [mine(3), msg(2)], next_cursor: "older" },
    );
    renderChat();
    await screen.findByText("msg 2");
    fireEvent(screen.getByTestId("chat-list"), "endReached");
    expect(await screen.findByText("msg 1")).toBeTruthy();
  });

  it("being_removed_from_the_pod_replaces_the_chat_with_a_notice", async () => {
    renderChat();
    await screen.findByText("msg 1");
    await waitFor(() => expect(FakeWebSocket.instances.length).toBeGreaterThan(0));
    act(() => FakeWebSocket.last().open());
    act(() => FakeWebSocket.last().receive({ type: "member.removed", pod_id: "p1", user_id: "me", reason: "kick" }));
    expect(await screen.findByText("You no longer have access to this pod.")).toBeTruthy();
    fireEvent.press(screen.getByText("Back to pods"));
    expect(goBack).toHaveBeenCalled();
  });

  it("a_403_on_history_shows_the_same_notice", async () => {
    http.fail("GET", "/pods/channels/c1/messages", 403);
    renderChat();
    expect(await screen.findByText("You no longer have access to this pod.")).toBeTruthy();
  });

  it("a_deleted_channel_shows_a_notice", async () => {
    renderChat();
    await screen.findByText("msg 1");
    await waitFor(() => expect(FakeWebSocket.instances.length).toBeGreaterThan(0));
    act(() => FakeWebSocket.last().open());
    act(() => FakeWebSocket.last().receive({ type: "channel.deleted", channel_id: "c1" }));
    expect(await screen.findByText("This channel was deleted.")).toBeTruthy();
  });

  it("a_failed_history_load_offers_retry", async () => {
    http.fail("GET", "/pods/channels/c1/messages", 500);
    renderChat();
    expect(await screen.findByText("Couldn't load messages.")).toBeTruthy();
    http.on("GET", "/pods/channels/c1/messages", { items: [msg(1)], next_cursor: null });
    fireEvent.press(screen.getByText("Retry"));
    expect(await screen.findByText("msg 1")).toBeTruthy();
  });

  it("replies_resolve_their_target_from_loaded_messages", async () => {
    http.on("GET", "/pods/channels/c1/messages", { items: [msg(2, { reply_to: { id: "m1", author_username: "bob", body_preview: "the original", deleted: false } }), msg(1, { body: "the original" })], next_cursor: null });
    renderChat();
    const original = await screen.findAllByText("the original");
    expect(original.length).toBe(2); // the message itself + the reply preview
    expect(within(screen.getByTestId("chat-list")).getAllByText("Bob").length).toBeGreaterThan(0);
  });
});
