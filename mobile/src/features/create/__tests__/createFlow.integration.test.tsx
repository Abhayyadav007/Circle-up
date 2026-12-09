import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react-native";
import * as FileSystem from "expo-file-system";
import * as ImagePicker from "expo-image-picker";
import { SafeAreaProvider } from "react-native-safe-area-context";

import { apiClient } from "@/api/client";
import { RootNavigator } from "@/navigation/RootNavigator";
import { useAuthStore } from "@/store/authStore";

// Real screens + real navigator + real upload code; only HTTP, storage PUT, picker and camera are faked.
jest.mock("@/api/client", () => ({ apiClient: { get: jest.fn(), post: jest.fn() } }));
jest.mock("expo-file-system", () => ({
  createUploadTask: jest.fn(),
  getInfoAsync: jest.fn(async () => ({ exists: true, size: 2048 })),
  FileSystemUploadType: { BINARY_CONTENT: 0 },
}));
jest.mock("expo-image-picker", () => ({
  launchImageLibraryAsync: jest.fn(),
  MediaTypeOptions: { Videos: "Videos", Images: "Images" },
}));
jest.mock("expo-camera", () => {
  const React = require("react");
  const { View } = require("react-native");
  return {
    CameraView: React.forwardRef((p: object, ref: React.Ref<unknown>) => {
      React.useImperativeHandle(ref, () => ({
        recordAsync: async () => ({ uri: "file:///rec.mp4" }),
        stopRecording: () => undefined,
      }));
      return <View {...p} />;
    }),
    useCameraPermissions: () => [{ granted: true }, jest.fn()],
    useMicrophonePermissions: () => [{ granted: true }, jest.fn()],
  };
});

const get = apiClient.get as jest.Mock;
const post = apiClient.post as jest.Mock;
const pick = ImagePicker.launchImageLibraryAsync as jest.Mock;
const createUploadTask = FileSystem.createUploadTask as jest.Mock;

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <SafeAreaProvider
      initialMetrics={{ frame: { x: 0, y: 0, width: 390, height: 844 }, insets: { top: 0, left: 0, right: 0, bottom: 0 } }}
    >
      <QueryClientProvider client={client}>
        <RootNavigator />
      </QueryClientProvider>
    </SafeAreaProvider>,
  );
}

async function openCreateTab() {
  renderApp();
  await act(async () => {
    fireEvent.press(screen.getByLabelText("Create"));
  });
}

afterEach(() => {
  act(() => {
    jest.runOnlyPendingTimers();
  });
  jest.useRealTimers();
});

beforeEach(() => {
  jest.useFakeTimers();
  jest.clearAllMocks();
  useAuthStore.setState({ hydrating: false, isAuthenticated: true, accessToken: "t", refreshToken: "r" });
  get.mockResolvedValue({ data: { items: [], next_cursor: null } });
  post.mockImplementation(async (url: string) => {
    if (url === "/videos/uploads")
      return {
        data: {
          video_id: "v9",
          source_key: "k",
          upload_url: "http://storage/put",
          upload_method: "PUT",
          upload_headers: [],
          expires_in: 900,
        },
      };
    if (url === "/videos/v9/finalize") return { data: { id: "v9", status: "processing" } };
    throw new Error(`unexpected POST ${url}`);
  });
  createUploadTask.mockImplementation((_u, _f, _o, cb) => ({
    uploadAsync: async () => {
      cb({ totalBytesSent: 2048, totalBytesExpectedToSend: 2048 });
      return { status: 200, body: "" };
    },
  }));
});

describe("create flow (integration)", () => {
  it("library_reel_uploads_and_reaches_processing", async () => {
    pick.mockResolvedValue({
      canceled: false,
      assets: [{ uri: "file:///lib.mp4", mimeType: "video/mp4", duration: 45_000, fileSize: 2048 }],
    });
    await openCreateTab();

    fireEvent.press(screen.getByText("Upload reel"));
    expect(await screen.findByLabelText("Upload")).toBeTruthy();
    await act(async () => {
      fireEvent.press(screen.getByLabelText("Upload"));
    });

    expect(await screen.findByText("Processing your video")).toBeTruthy();
    expect(post).toHaveBeenCalledWith(
      "/videos/uploads",
      expect.objectContaining({ kind: "reel", size_bytes: 2048, duration_ms: 45_000, content_type: "video/mp4" }),
    );
    expect(post).toHaveBeenCalledWith("/videos/v9/finalize");
  });

  it("library_reel_over_90s_is_rejected_and_nothing_is_sent", async () => {
    pick.mockResolvedValue({
      canceled: false,
      assets: [{ uri: "file:///long.mp4", mimeType: "video/mp4", duration: 120_000, fileSize: 9999 }],
    });
    await openCreateTab();

    fireEvent.press(screen.getByText("Upload reel"));

    expect(await screen.findByText("Reels can be up to 90 seconds.")).toBeTruthy();
    expect(screen.queryByLabelText("Upload")).toBeNull();
    expect(post).not.toHaveBeenCalled();
    expect(createUploadTask).not.toHaveBeenCalled();
  });

  it("recorded_video_flows_through_details_to_upload", async () => {
    await openCreateTab();

    fireEvent.press(screen.getByText("Record video"));
    await act(async () => {
      fireEvent.press(await screen.findByLabelText("Start recording"));
    });
    // recordAsync resolves immediately in this fake -> straight to details
    fireEvent.changeText(await screen.findByLabelText("Title"), "My trip");
    await act(async () => {
      fireEvent.press(screen.getByLabelText("Upload"));
    });

    expect(await screen.findByText("Processing your video")).toBeTruthy();
    expect(post).toHaveBeenCalledWith(
      "/videos/uploads",
      expect.objectContaining({ kind: "video", title: "My trip", size_bytes: 2048 }),
    );
  });

  it("storage_failure_shows_retry_and_retry_succeeds", async () => {
    pick.mockResolvedValue({
      canceled: false,
      assets: [{ uri: "file:///lib.mp4", mimeType: "video/mp4", duration: 10_000, fileSize: 2048 }],
    });
    createUploadTask.mockImplementationOnce(() => ({ uploadAsync: async () => ({ status: 500, body: "boom" }) }));
    await openCreateTab();
    fireEvent.press(screen.getByText("Upload reel"));
    await act(async () => {
      fireEvent.press(await screen.findByLabelText("Upload"));
    });

    expect(await screen.findByText(/Upload failed/)).toBeTruthy();
    await act(async () => {
      fireEvent.press(screen.getByLabelText("Retry"));
    });
    await waitFor(() => expect(screen.getByText("Processing your video")).toBeTruthy());
  });
});
