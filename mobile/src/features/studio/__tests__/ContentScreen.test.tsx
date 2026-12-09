import { act, fireEvent, screen, waitFor } from "@testing-library/react-native";
import { Alert } from "react-native";

import { apiClient } from "@/api/client";

import { ContentScreen } from "../screens/ContentScreen";
import { contentItem, renderScreen } from "../test-utils";

jest.mock("@/api/client", () => ({ apiClient: { get: jest.fn(), delete: jest.fn() } }));
const get = apiClient.get as jest.Mock;
const del = apiClient.delete as jest.Mock;

const page = (items: unknown[], next: string | null = null) => ({
  data: { items, next_cursor: next },
});

beforeEach(() => jest.clearAllMocks());

describe("<ContentScreen /> past live streams", () => {
  it("labels_recordings_of_past_live_streams", async () => {
    get.mockResolvedValue(page([contentItem({ id: "v77", title: "Late night coding", was_live: true }), contentItem()]));
    renderScreen(<ContentScreen />);
    await screen.findByText("Late night coding");
    expect(screen.getAllByText(/past stream/)).toHaveLength(1);
  });
});

describe("<ContentScreen />", () => {
  it("content_filters_by_kind", async () => {
    get.mockResolvedValue(page([contentItem(), contentItem({ id: "r1", kind: "reel", title: "A reel" })]));
    renderScreen(<ContentScreen />);

    await screen.findByText("My first video");
    expect(get).toHaveBeenLastCalledWith("/studio/content", {
      params: { kind: undefined, visibility: undefined, cursor: undefined, limit: 20 },
    });

    get.mockResolvedValue(page([contentItem({ id: "r1", kind: "reel", title: "A reel" })]));
    fireEvent.press(screen.getByText("Reels"));

    await waitFor(() =>
      expect(get).toHaveBeenLastCalledWith("/studio/content", {
        params: { kind: "reel", visibility: undefined, cursor: undefined, limit: 20 },
      }),
    );
    expect(await screen.findByText("A reel")).toBeTruthy();
    expect(screen.queryByText("My first video")).toBeNull();
  });

  it("filters by visibility", async () => {
    get.mockResolvedValue(page([]));
    renderScreen(<ContentScreen />);
    await screen.findByText("Nothing here yet");

    fireEvent.press(screen.getByText("Private"));
    await waitFor(() =>
      expect(get).toHaveBeenLastCalledWith("/studio/content", {
        params: { kind: undefined, visibility: "private", cursor: undefined, limit: 20 },
      }),
    );
  });

  it("shows why a video failed and posts without video-only fields", async () => {
    get.mockResolvedValue(
      page([
        contentItem({ status: "failed", failure_reason: "audio-only upload" }),
        contentItem({
          id: "p1",
          kind: "post",
          title: "A caption",
          status: null,
          visibility: null,
          view_count: null,
          duration_ms: null,
          can_edit: false,
        }),
      ]),
    );
    renderScreen(<ContentScreen />);

    expect(await screen.findByText("audio-only upload")).toBeTruthy();
    expect(screen.getByText("A caption")).toBeTruthy();
    expect(screen.queryByText(/NaN|null/)).toBeNull();
  });

  it("loads the next page with the cursor", async () => {
    get.mockResolvedValueOnce(page([contentItem()], "cur1"));
    get.mockResolvedValueOnce(page([contentItem({ id: "v2", title: "Second" })]));
    renderScreen(<ContentScreen />);

    await screen.findByText("My first video");
    fireEvent.press(screen.getByText("Load more"));
    await screen.findByText("Second");
    expect(get).toHaveBeenLastCalledWith("/studio/content", {
      params: { kind: undefined, visibility: undefined, cursor: "cur1", limit: 20 },
    });
  });

  it("deletes after confirmation and refetches", async () => {
    get.mockResolvedValue(page([contentItem()]));
    del.mockResolvedValue({});
    const alert = jest.spyOn(Alert, "alert").mockImplementation((_t, _m, buttons) => {
      buttons?.find((b) => b.style === "destructive")?.onPress?.();
    });
    renderScreen(<ContentScreen />);

    await screen.findByText("My first video");
    get.mockResolvedValue(page([]));
    await act(async () => {
      fireEvent.press(screen.getByLabelText("Delete My first video"));
    });

    expect(alert).toHaveBeenCalled();
    await waitFor(() => expect(del).toHaveBeenCalledWith("/videos/v1"));
    await screen.findByText("Nothing here yet");
    alert.mockRestore();
  });
});
