import { fireEvent, render, screen, waitFor } from "@testing-library/react-native";
import * as ImagePicker from "expo-image-picker";

import { CreateScreen } from "../screens/CreateScreen";

const mockNavigate = jest.fn();
jest.mock("@react-navigation/native", () => ({
  useNavigation: () => ({ navigate: mockNavigate }),
}));
jest.mock("expo-image-picker", () => ({
  launchImageLibraryAsync: jest.fn(),
  MediaTypeOptions: { Videos: "Videos" },
}));
const pick = ImagePicker.launchImageLibraryAsync as jest.Mock;

function asset(over: Record<string, unknown> = {}) {
  return {
    canceled: false,
    assets: [{ uri: "file:///lib.mp4", mimeType: "video/mp4", duration: 30_000, fileSize: 4096, ...over }],
  };
}

beforeEach(() => jest.clearAllMocks());

describe("<CreateScreen />", () => {
  it("offers_video_reel_and_image_post", () => {
    render(<CreateScreen />);
    expect(screen.getByText("Record video")).toBeTruthy();
    expect(screen.getByText("Upload video")).toBeTruthy();
    expect(screen.getByText("Record reel")).toBeTruthy();
    expect(screen.getByText("Upload reel")).toBeTruthy();
    expect(screen.getByText("Image post")).toBeTruthy();
    expect(screen.getByText("Go live")).toBeTruthy();
  });

  it("go_live_opens_the_live_broadcast_screen", () => {
    render(<CreateScreen />);
    fireEvent.press(screen.getByText("Go live"));
    expect(mockNavigate).toHaveBeenCalledWith("GoLive");
  });

  it("record_buttons_open_camera_for_their_kind", () => {
    render(<CreateScreen />);
    fireEvent.press(screen.getByText("Record reel"));
    expect(mockNavigate).toHaveBeenCalledWith("Record", { kind: "reel" });
    fireEvent.press(screen.getByText("Record video"));
    expect(mockNavigate).toHaveBeenCalledWith("Record", { kind: "video" });
  });

  it("image_post_opens_existing_create_post_screen", () => {
    render(<CreateScreen />);
    fireEvent.press(screen.getByText("Image post"));
    expect(mockNavigate).toHaveBeenCalledWith("CreatePost");
  });

  it("library_pick_goes_to_details_with_measured_clip", async () => {
    pick.mockResolvedValue(asset());
    render(<CreateScreen />);
    fireEvent.press(screen.getByText("Upload video"));
    await waitFor(() =>
      expect(mockNavigate).toHaveBeenCalledWith("CreateDetails", {
        kind: "video",
        uri: "file:///lib.mp4",
        contentType: "video/mp4",
        sizeBytes: 4096,
        durationMs: 30_000,
      }),
    );
  });

  it("reel_over_90s_from_library_is_rejected_with_message_and_no_navigation", async () => {
    pick.mockResolvedValue(asset({ duration: 91_000 }));
    render(<CreateScreen />);
    fireEvent.press(screen.getByText("Upload reel"));
    expect(await screen.findByText("Reels can be up to 90 seconds.")).toBeTruthy();
    expect(mockNavigate).not.toHaveBeenCalled();
  });

  it("cancelled_pick_does_nothing", async () => {
    pick.mockResolvedValue({ canceled: true, assets: null });
    render(<CreateScreen />);
    fireEvent.press(screen.getByText("Upload reel"));
    await waitFor(() => expect(pick).toHaveBeenCalled());
    expect(mockNavigate).not.toHaveBeenCalled();
    expect(screen.queryByText(/Reels can be/)).toBeNull();
  });

  it("a_successful_pick_clears_an_earlier_error", async () => {
    pick.mockResolvedValueOnce(asset({ duration: 100_000 })).mockResolvedValueOnce(asset({ duration: 10_000 }));
    render(<CreateScreen />);
    fireEvent.press(screen.getByText("Upload reel"));
    await screen.findByText("Reels can be up to 90 seconds.");
    fireEvent.press(screen.getByText("Upload reel"));
    await waitFor(() => expect(mockNavigate).toHaveBeenCalled());
    expect(screen.queryByText("Reels can be up to 90 seconds.")).toBeNull();
  });
});
