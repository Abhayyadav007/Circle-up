import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react-native";

import type { RootStackScreenProps } from "@/navigation/types";
import { makeChatMessage, makeEndedStream, makeLiveStream } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { LiveWatchScreen } from "../screens/LiveWatchScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("expo-av", () => require("@/test/expoAvMock"));
jest.mock("@react-navigation/native", () => ({
  ...jest.requireActual("@react-navigation/native"),
  useIsFocused: () => true,
}));

const navigate = jest.fn();

function renderScreen() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const props = {
    route: { key: "lw", name: "LiveWatch", params: { streamId: "l1" } },
    navigation: { navigate },
  } as unknown as RootStackScreenProps<"LiveWatch">;
  return render(
    <QueryClientProvider client={client}>
      <LiveWatchScreen {...props} />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  http.reset();
  navigate.mockReset();
  http.on("GET", "/live/streams/l1", makeLiveStream());
  http.on("GET", "/live/streams/l1/chat", { items: [makeChatMessage({ body: "hello 👋" })], next_cursor: "m1" });
  http.on("POST", "/live/streams/l1/heartbeat", { viewer_count: 42 });
});

describe("<LiveWatchScreen /> live stream", () => {
  it("plays_the_live_playlist_and_shows_title_badge_and_the_heartbeat_viewer_count", async () => {
    renderScreen();
    expect(await screen.findByText("Building in public")).toBeTruthy();
    expect(screen.getByText("LIVE")).toBeTruthy();
    expect(screen.getByTestId("expo-av-video").props.source).toEqual({ uri: "https://cdn.test/live/l1/index.m3u8" });
    expect(screen.getByTestId("expo-av-video").props.shouldPlay).toBe(true);
    expect(await screen.findByText("42 watching")).toBeTruthy();
  });

  it("shows_chat_messages_and_an_empty_state", async () => {
    renderScreen();
    expect(await screen.findByText(/hello 👋/)).toBeTruthy();
    expect(screen.getByText(/bob/)).toBeTruthy();
  });

  it("shows_a_friendly_empty_chat_state", async () => {
    http.on("GET", "/live/streams/l1/chat", { items: [], next_cursor: null });
    renderScreen();
    expect(await screen.findByText("No messages yet — say hi!")).toBeTruthy();
  });

  it("sends_a_message_and_clears_the_draft", async () => {
    http.on("POST", "/live/streams/l1/chat", (req) => makeChatMessage({ id: "mine", body: (req.body as { body: string }).body }));
    renderScreen();
    await screen.findByText(/hello 👋/);
    fireEvent.changeText(screen.getByPlaceholderText("Say something…"), "  nice stream  ");
    fireEvent.press(screen.getByText("Send"));
    expect(await screen.findByText(/nice stream/)).toBeTruthy();
    expect(http.callsTo("POST", "/live/streams/l1/chat")[0]?.body).toEqual({ body: "nice stream" });
    expect(screen.getByPlaceholderText("Say something…").props.value).toBe("");
  });

  it("keeps_the_draft_and_says_so_when_sending_fails", async () => {
    http.fail("POST", "/live/streams/l1/chat", 429, "slow down");
    renderScreen();
    await screen.findByText(/hello 👋/);
    fireEvent.changeText(screen.getByPlaceholderText("Say something…"), "retry me");
    fireEvent.press(screen.getByText("Send"));
    expect(await screen.findByText("Couldn't send — try again.")).toBeTruthy();
    expect(screen.getByPlaceholderText("Say something…").props.value).toBe("retry me");
  });

  it("disables_send_for_a_blank_draft", async () => {
    renderScreen();
    await screen.findByText(/hello 👋/);
    fireEvent.changeText(screen.getByPlaceholderText("Say something…"), "   ");
    fireEvent.press(screen.getByText("Send"));
    expect(http.callsTo("POST", "/live/streams/l1/chat")).toHaveLength(0);
  });

  it("lets_the_owner_delete_a_chat_message", async () => {
    http.on("GET", "/live/streams/l1/chat", { items: [makeChatMessage({ body: "spam", can_delete: true })], next_cursor: "m1" });
    http.on("DELETE", "/live/streams/l1/chat/m1", null);
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Delete message"));
    await waitFor(() => expect(screen.queryByText(/spam/)).toBeNull());
    expect(http.callsTo("DELETE", "/live/streams/l1/chat/m1")).toHaveLength(1);
  });

  it("hides_the_delete_control_on_messages_you_cannot_delete", async () => {
    renderScreen();
    await screen.findByText(/hello 👋/);
    expect(screen.queryByLabelText("Delete message")).toBeNull();
  });
});

describe("<LiveWatchScreen /> other states", () => {
  it("an_ended_stream_offers_the_recording_and_does_not_poll_chat_or_heartbeat", async () => {
    http.on("GET", "/live/streams/l1", makeEndedStream());
    renderScreen();
    expect(await screen.findByText("This stream has ended")).toBeTruthy();
    fireEvent.press(screen.getByText("Watch the recording"));
    expect(navigate).toHaveBeenCalledWith("Watch", { videoId: "v77" });
    expect(http.callsTo("POST", "/live/streams/l1/heartbeat")).toHaveLength(0);
    expect(http.callsTo("GET", "/live/streams/l1/chat")).toHaveLength(0);
  });

  it("an_ended_stream_without_a_recording_just_says_it_ended", async () => {
    http.on("GET", "/live/streams/l1", makeEndedStream({ video_id: null }));
    renderScreen();
    expect(await screen.findByText("This stream has ended")).toBeTruthy();
    expect(screen.queryByText("Watch the recording")).toBeNull();
  });

  it("shows_not_found_for_a_404", async () => {
    http.fail("GET", "/live/streams/l1", 404, "nope");
    renderScreen();
    expect(await screen.findByText("Stream not found")).toBeTruthy();
  });

  it("offers_retry_on_other_errors", async () => {
    http.fail("GET", "/live/streams/l1", 500, "boom");
    renderScreen();
    expect(await screen.findByText("Couldn't load this stream.")).toBeTruthy();
    http.on("GET", "/live/streams/l1", makeLiveStream());
    fireEvent.press(screen.getByText("Retry"));
    expect(await screen.findByText("Building in public")).toBeTruthy();
  });
});
