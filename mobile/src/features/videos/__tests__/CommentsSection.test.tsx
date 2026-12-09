import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react-native";

import { makeComment } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { CommentsSection } from "../components/CommentsSection";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

function renderSection() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <CommentsSection videoId="v1" />
    </QueryClientProvider>,
  );
}

const top = makeComment({ id: "c1", body: "Top comment", reply_count: 2 });
const reply = makeComment({ id: "r1", body: "A reply", parent_id: "c1", author: { id: "u3", username: "cy", avatar_url: null } });

beforeEach(() => {
  http.reset();
  http.on("GET", "/videos/v1/comments", { items: [top], next_cursor: null });
});

describe("<CommentsSection />", () => {
  it("lists_top_level_comments_with_a_replies_toggle", async () => {
    renderSection();
    expect(await screen.findByText(/Top comment/)).toBeTruthy();
    expect(screen.getByText("View 2 replies")).toBeTruthy();
  });

  it("expanding_loads_and_shows_replies", async () => {
    http.on("GET", "/comments/c1/replies", { items: [reply], next_cursor: null });
    renderSection();
    fireEvent.press(await screen.findByText("View 2 replies"));
    expect(await screen.findByText(/A reply/)).toBeTruthy();
    expect(screen.getByText("Hide replies")).toBeTruthy();
  });

  it("posts_a_top_level_comment", async () => {
    http.on("POST", "/videos/v1/comments", makeComment({ id: "c9", body: "fresh" }));
    renderSection();
    await screen.findByText(/Top comment/);
    fireEvent.changeText(screen.getByPlaceholderText("Add a comment…"), "fresh");
    fireEvent.press(screen.getByText("Post"));
    await waitFor(() => expect(http.callsTo("POST", "/videos/v1/comments")).toHaveLength(1));
    expect(http.callsTo("POST", "/videos/v1/comments")[0]?.body).toEqual({ body: "fresh" });
  });

  it("replying_posts_to_the_comment_thread", async () => {
    http.on("POST", "/comments/c1/replies", reply);
    renderSection();
    await screen.findByText(/Top comment/);
    fireEvent.press(screen.getByLabelText("Reply to bob"));
    fireEvent.changeText(screen.getByPlaceholderText("Reply to bob…"), "thanks");
    fireEvent.press(screen.getByText("Post"));
    await waitFor(() => expect(http.callsTo("POST", "/comments/c1/replies")).toHaveLength(1));
    expect(http.callsTo("POST", "/comments/c1/replies")[0]?.body).toEqual({ body: "thanks" });
  });

  it("replying_to_a_reply_attaches_to_the_top_level_comment", async () => {
    http.on("GET", "/comments/c1/replies", { items: [reply], next_cursor: null });
    http.on("POST", "/comments/c1/replies", reply);
    renderSection();
    fireEvent.press(await screen.findByText("View 2 replies"));
    fireEvent.press(await screen.findByLabelText("Reply to cy"));
    fireEvent.changeText(screen.getByPlaceholderText("Reply to cy…"), "same thread");
    fireEvent.press(screen.getByText("Post"));
    await waitFor(() => expect(http.callsTo("POST", "/comments/c1/replies")).toHaveLength(1));
    expect(http.callsTo("POST", "/comments/r1/replies")).toHaveLength(0);
  });

  it("deletes_a_comment_the_viewer_may_delete", async () => {
    http.on("GET", "/videos/v1/comments", { items: [{ ...top, can_delete: true }], next_cursor: null });
    http.on("DELETE", "/comments/c1", null);
    renderSection();
    fireEvent.press(await screen.findByLabelText("Delete comment"));
    await waitFor(() => expect(http.callsTo("DELETE", "/comments/c1")).toHaveLength(1));
  });

  it("shows_an_empty_state", async () => {
    http.on("GET", "/videos/v1/comments", { items: [], next_cursor: null });
    renderSection();
    expect(await screen.findByText("No comments yet. Start the conversation.")).toBeTruthy();
  });

  it("shows_error_with_retry", async () => {
    http.fail("GET", "/videos/v1/comments", 500);
    renderSection();
    expect(await screen.findByText("Couldn't load comments.")).toBeTruthy();
    http.on("GET", "/videos/v1/comments", { items: [top], next_cursor: null });
    fireEvent.press(screen.getByText("Retry"));
    expect(await screen.findByText(/Top comment/)).toBeTruthy();
  });
});
