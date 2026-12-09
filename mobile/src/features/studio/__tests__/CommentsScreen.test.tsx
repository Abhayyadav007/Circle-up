import { act, fireEvent, screen, waitFor } from "@testing-library/react-native";
import { Alert } from "react-native";

import { apiClient } from "@/api/client";

import { CommentsScreen } from "../screens/CommentsScreen";
import { renderScreen, studioComment } from "../test-utils";

jest.mock("@/api/client", () => ({ apiClient: { get: jest.fn(), delete: jest.fn() } }));
const get = apiClient.get as jest.Mock;
const del = apiClient.delete as jest.Mock;

beforeEach(() => jest.clearAllMocks());

describe("<CommentsScreen />", () => {
  it("lists comments with author and target, and shows an empty state", async () => {
    get.mockResolvedValueOnce({ data: { items: [studioComment()], next_cursor: null } });
    renderScreen(<CommentsScreen />);
    expect(await screen.findByText("Great video!")).toBeTruthy();
    expect(screen.getByText("fan")).toBeTruthy();
    expect(screen.getByText("on My first video")).toBeTruthy();
  });

  it("shows empty state with no comments", async () => {
    get.mockResolvedValue({ data: { items: [], next_cursor: null } });
    renderScreen(<CommentsScreen />);
    expect(await screen.findByText("No comments yet")).toBeTruthy();
  });

  it("deletes a comment after confirmation", async () => {
    get.mockResolvedValue({ data: { items: [studioComment()], next_cursor: null } });
    del.mockResolvedValue({});
    const alert = jest.spyOn(Alert, "alert").mockImplementation((_t, _m, buttons) => {
      buttons?.find((b) => b.style === "destructive")?.onPress?.();
    });
    renderScreen(<CommentsScreen />);
    await screen.findByText("Great video!");

    get.mockResolvedValue({ data: { items: [], next_cursor: null } });
    await act(async () => {
      fireEvent.press(screen.getByLabelText("Delete comment"));
    });
    await waitFor(() => expect(del).toHaveBeenCalledWith("/comments/c1"));
    await screen.findByText("No comments yet");
    alert.mockRestore();
  });
});
