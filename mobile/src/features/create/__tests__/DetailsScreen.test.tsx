import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react-native";
import * as FileSystem from "expo-file-system";

import type { VideoDto } from "@/api/types";

import { uploadVideo } from "../api/uploadApi";
import { DetailsScreen } from "../screens/DetailsScreen";

const mockNavigate = jest.fn();
let mockParams: Record<string, unknown>;
jest.mock("@react-navigation/native", () => ({
  useNavigation: () => ({ navigate: mockNavigate }),
  useRoute: () => ({ params: mockParams }),
}));
jest.mock("../api/uploadApi", () => ({ uploadVideo: jest.fn() }));
jest.mock("expo-file-system", () => ({ getInfoAsync: jest.fn(async () => ({ exists: true, size: 777 })) }));

const upload = uploadVideo as jest.Mock;
const video = { id: "v1", status: "processing" } as VideoDto;

function renderDetails() {
  const client = new QueryClient();
  return render(
    <QueryClientProvider client={client}>
      <DetailsScreen />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  jest.clearAllMocks();
  mockParams = { kind: "video", uri: "file:///a.mp4", contentType: "video/mp4", sizeBytes: 1000, durationMs: 20_000 };
});

describe("<DetailsScreen />", () => {
  it("long_video_needs_a_title_before_upload", () => {
    renderDetails();
    expect(screen.getByLabelText("Upload").props.accessibilityState.disabled).toBe(true);
    fireEvent.changeText(screen.getByLabelText("Title"), "My video");
    expect(screen.getByLabelText("Upload").props.accessibilityState.disabled).toBe(false);
  });

  it("reel_can_upload_without_a_title", () => {
    mockParams = { ...mockParams, kind: "reel" };
    renderDetails();
    expect(screen.getByLabelText("Upload").props.accessibilityState.disabled).toBe(false);
  });

  it("uploads_with_entered_details_and_chosen_visibility", async () => {
    upload.mockResolvedValue(video);
    renderDetails();
    fireEvent.changeText(screen.getByLabelText("Title"), "  My video ");
    fireEvent.changeText(screen.getByLabelText("Description"), "About it");
    fireEvent.press(screen.getByLabelText("Unlisted"));
    await act(async () => {
      fireEvent.press(screen.getByLabelText("Upload"));
    });

    expect(upload).toHaveBeenCalledWith(
      { uri: "file:///a.mp4", contentType: "video/mp4", sizeBytes: 1000, durationMs: 20_000 },
      { kind: "video", title: "My video", description: "About it", visibility: "unlisted" },
      expect.any(Function),
    );
  });

  it("looks_up_file_size_when_recorder_did_not_report_one", async () => {
    mockParams = { ...mockParams, sizeBytes: null };
    upload.mockResolvedValue(video);
    renderDetails();
    fireEvent.changeText(screen.getByLabelText("Title"), "T");
    await act(async () => {
      fireEvent.press(screen.getByLabelText("Upload"));
    });
    expect(FileSystem.getInfoAsync).toHaveBeenCalledWith("file:///a.mp4");
    expect(upload.mock.calls[0][0].sizeBytes).toBe(777);
  });

  it("shows_percent_progress_then_processing_status", async () => {
    let release!: (v: VideoDto) => void;
    upload.mockImplementation(
      (_f, _m, onProgress) =>
        new Promise<VideoDto>((resolve) => {
          onProgress({ phase: "uploading", fraction: 0.42 });
          release = resolve;
        }),
    );
    renderDetails();
    fireEvent.changeText(screen.getByLabelText("Title"), "T");
    await act(async () => {
      fireEvent.press(screen.getByLabelText("Upload"));
    });
    expect(await screen.findByText("Uploading… 42%")).toBeTruthy();

    await act(async () => release(video));
    expect(screen.getByText("Processing your video")).toBeTruthy();
    fireEvent.press(screen.getByLabelText("Done"));
    expect(mockNavigate).toHaveBeenCalledWith("Tabs", { screen: "Home" });
  });

  it("failed_upload_shows_retry", async () => {
    upload.mockRejectedValueOnce(new Error("network down")).mockResolvedValueOnce(video);
    renderDetails();
    fireEvent.changeText(screen.getByLabelText("Title"), "T");
    await act(async () => {
      fireEvent.press(screen.getByLabelText("Upload"));
    });
    expect(screen.getByText(/network down/)).toBeTruthy();

    await act(async () => {
      fireEvent.press(screen.getByLabelText("Retry"));
    });
    await waitFor(() => expect(screen.getByText("Processing your video")).toBeTruthy());
    expect(upload).toHaveBeenCalledTimes(2);
  });

  it("reel_over_90s_shows_error_and_never_calls_upload_api", async () => {
    // Defence in depth: real uploadVideo rejects; here we just assert the screen blocks it up front.
    mockParams = { ...mockParams, kind: "reel", durationMs: 95_000 };
    renderDetails();
    expect(screen.getByText("Reels can be up to 90 seconds.")).toBeTruthy();
    expect(screen.getByLabelText("Upload").props.accessibilityState.disabled).toBe(true);
    expect(upload).not.toHaveBeenCalled();
  });
});
