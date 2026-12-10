import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react-native";

import type { RootStackScreenProps } from "@/navigation/types";
import { makeChatMessage, makeEndedStream, makeLiveStream, makeProfile } from "@/test/fixtures";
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
  http.on("GET", "/live/streams/l1/chat", { items: [makeChatMessage({ body: "hello 👋" })], next_cursor: "1" });
  http.on("GET", "/profiles/me", makeProfile({ id: "u1", is_me: true }));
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
    http.on("POST", "/live/streams/l1/chat", (req) => makeChatMessage({ id: 2, body: (req.body as { body: string }).body }));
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
    expect(await screen.findByText("slow down")).toBeTruthy();
    expect(screen.getByPlaceholderText("Say something…").props.value).toBe("retry me");
  });

  it("disables_send_for_a_blank_draft", async () => {
    renderScreen();
    await screen.findByText(/hello 👋/);
    fireEvent.changeText(screen.getByPlaceholderText("Say something…"), "   ");
    fireEvent.press(screen.getByText("Send"));
    expect(http.callsTo("POST", "/live/streams/l1/chat")).toHaveLength(0);
  });

  const iOwnTheStream = () =>
    http.on("GET", "/live/streams/l1", makeLiveStream({ owner: { id: "u1", username: "ada", display_name: "Ada L" } }));

  it("lets_the_stream_owner_delete_a_chat_message", async () => {
    iOwnTheStream();
    http.on("DELETE", "/live/streams/l1/chat/1", null);
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Delete message"));
    await waitFor(() => expect(screen.queryByText(/hello 👋/)).toBeNull());
    expect(http.callsTo("DELETE", "/live/streams/l1/chat/1")).toHaveLength(1);
  });

  it("lets_the_author_delete_their_own_message_without_report_or_mute", async () => {
    http.on("GET", "/live/streams/l1/chat", {
      items: [makeChatMessage({ author: { id: "u1", username: "ada", display_name: null } })],
      next_cursor: "1",
    });
    renderScreen();
    expect(await screen.findByLabelText("Delete message")).toBeTruthy();
    expect(screen.queryByLabelText("Report message")).toBeNull();
    expect(screen.queryByLabelText("Mute bob")).toBeNull();
  });

  it("a_viewer_can_report_but_not_delete_or_mute", async () => {
    http.on("POST", "/live/chat/1/report", null);
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Report message"));
    expect(await screen.findByText("Reported. Thanks.")).toBeTruthy();
    expect(screen.queryByLabelText("Delete message")).toBeNull();
    expect(screen.queryByLabelText("Mute bob")).toBeNull();
  });

  it("the_owner_can_mute_a_chatter", async () => {
    iOwnTheStream();
    http.on("POST", "/live/streams/l1/mutes", null);
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Mute bob"));
    expect(await screen.findByText("bob is muted.")).toBeTruthy();
    expect(http.callsTo("POST", "/live/streams/l1/mutes")[0]?.body).toEqual({ user_id: "u2" });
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
    http.on("GET", "/live/streams/l1", makeEndedStream({ vod_video_id: null }));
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
