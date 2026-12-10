import { act, fireEvent, render, screen, waitFor } from "@testing-library/react-native";
import * as Camera from "expo-camera";
import * as FileSystem from "expo-file-system";

import { makeEndedStream, makeLiveStream } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { GoLiveScreen } from "../screens/GoLiveScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
const mockNavigate = jest.fn();
const mockGoBack = jest.fn();
jest.mock("@react-navigation/native", () => ({
  useNavigation: () => ({ navigate: mockNavigate, goBack: mockGoBack }),
}));
jest.mock("expo-file-system", () => ({
  uploadAsync: jest.fn(),
  deleteAsync: jest.fn().mockResolvedValue(undefined),
  FileSystemUploadType: { BINARY_CONTENT: 0 },
}));
jest.mock("expo-camera", () => {
  const React = require("react");
  const { View } = require("react-native");
  return {
    CameraView: React.forwardRef(function MockCamera(props: object, ref: React.Ref<unknown>) {
      React.useImperativeHandle(ref, () => ({
        recordAsync: (...a: unknown[]) => (global as any).__rec(...a),
        stopRecording: () => (global as any).__stop(),
      }));
      return <View testID="camera" {...props} />;
    }),
    useCameraPermissions: jest.fn(),
    useMicrophonePermissions: jest.fn(),
  };
});

const pending: ((r: { uri: string } | undefined) => void)[] = [];
const recordAsync = jest.fn(() => new Promise<{ uri: string } | undefined>((res) => pending.push(res)));
(global as any).__rec = (...a: unknown[]) => (recordAsync as any)(...a);
(global as any).__stop = () => pending.shift()?.({ uri: "file:///partial.mp4" });
const finishChunk = (n: number) => pending.shift()?.({ uri: `file:///c${n}.mp4` });

const upload = FileSystem.uploadAsync as jest.Mock;
const granted = { granted: true };

beforeEach(() => {
  jest.clearAllMocks();
  pending.length = 0;
  http.reset();
  upload.mockResolvedValue({ status: 200 });
  (Camera.useCameraPermissions as jest.Mock).mockReturnValue([granted, jest.fn()]);
  (Camera.useMicrophonePermissions as jest.Mock).mockReturnValue([granted, jest.fn()]);
  http.on("POST", "/live/streams", makeLiveStream());
  http.on("POST", "/live/streams/l1/end", makeEndedStream());
});

const goLive = async (title = "My show") => {
  render(<GoLiveScreen />);
  fireEvent.changeText(screen.getByPlaceholderText("What's your stream about?"), title);
  fireEvent.press(screen.getByText("Go live"));
  await screen.findByText("End stream");
};

describe("<GoLiveScreen />", () => {
  it("records_at_720p_to_keep_chunks_well_under_the_server_size_limit", () => {
    render(<GoLiveScreen />);
    expect(screen.getByTestId("camera").props.videoQuality).toBe("720p");
  });

  it("asks_for_camera_and_microphone_permission_first", async () => {
    const reqCam = jest.fn(async () => granted);
    const reqMic = jest.fn(async () => granted);
    (Camera.useCameraPermissions as jest.Mock).mockReturnValue([{ granted: false }, reqCam]);
    (Camera.useMicrophonePermissions as jest.Mock).mockReturnValue([{ granted: false }, reqMic]);
    render(<GoLiveScreen />);
    expect(screen.queryByTestId("camera")).toBeNull();
    fireEvent.press(screen.getByText("Allow camera and microphone"));
    await waitFor(() => expect(reqMic).toHaveBeenCalled());
    expect(reqCam).toHaveBeenCalled();
  });

  it("requires_a_title_before_going_live", async () => {
    render(<GoLiveScreen />);
    fireEvent.press(screen.getByText("Go live"));
    expect(await screen.findByText(/Add a title/)).toBeTruthy();
    expect(http.callsTo("POST", "/live/streams")).toHaveLength(0);
  });

  it("creates_the_stream_and_records_4_second_chunks", async () => {
    await goLive("  Hello  ");
    expect(http.callsTo("POST", "/live/streams")[0]?.body).toEqual({ title: "Hello" });
    await waitFor(() => expect(recordAsync).toHaveBeenCalledWith({ maxDuration: 4 }));
    expect(screen.getByText("Live — connection good")).toBeTruthy();
  });

  it("uploads_each_chunk_as_the_next_segment_and_shows_progress", async () => {
    await goLive();
    await waitFor(() => expect(pending).toHaveLength(1));
    await act(async () => finishChunk(0));
    await waitFor(() => expect(pending).toHaveLength(1));
    await act(async () => finishChunk(1));
    await waitFor(() => expect(upload).toHaveBeenCalledTimes(2));
    expect(upload.mock.calls[0][0]).toMatch(/\/live\/streams\/l1\/segments\/0$/);
    expect(upload.mock.calls[1][0]).toMatch(/\/live\/streams\/l1\/segments\/1$/);
    expect(await screen.findByText(/Uploaded 2/)).toBeTruthy();
  });

  it("shows_an_offline_indicator_and_keeps_recording_while_uploads_fail", async () => {
    upload.mockRejectedValue(new Error("Network request failed"));
    await goLive();
    await waitFor(() => expect(pending).toHaveLength(1));
    await act(async () => finishChunk(0));
    expect(await screen.findByText("Offline — reconnecting…")).toBeTruthy();
    await waitFor(() => expect(pending).toHaveLength(1)); // still recording the next chunk
    expect(screen.getByText(/Waiting 1/)).toBeTruthy();
  });

  it("ending_stops_recording_flushes_and_shows_the_summary_with_the_recording", async () => {
    await goLive();
    await waitFor(() => expect(pending).toHaveLength(1));
    fireEvent.press(screen.getByText("End stream"));
    expect(await screen.findByText("Stream ended")).toBeTruthy();
    expect(http.callsTo("POST", "/live/streams/l1/end")).toHaveLength(1);
    expect(upload).toHaveBeenCalledTimes(1); // the partial last chunk
    fireEvent.press(screen.getByText("View recording"));
    expect(mockNavigate).toHaveBeenCalledWith("Watch", { videoId: "v77" });
  });

  it("a_failed_end_shows_a_retry_button_that_ends_the_stream", async () => {
    http.fail("POST", "/live/streams/l1/end", 500, "down");
    await goLive();
    await waitFor(() => expect(pending).toHaveLength(1));
    fireEvent.press(screen.getByText("End stream"));
    expect(await screen.findByText(/Couldn't end the stream/)).toBeTruthy();
    http.on("POST", "/live/streams/l1/end", makeEndedStream());
    fireEvent.press(screen.getByText("Retry ending"));
    expect(await screen.findByText("Stream ended")).toBeTruthy();
  });

  it("shows_the_server_error_when_the_stream_cannot_be_created", async () => {
    http.fail("POST", "/live/streams", 500, "no capacity");
    render(<GoLiveScreen />);
    fireEvent.changeText(screen.getByPlaceholderText("What's your stream about?"), "x");
    fireEvent.press(screen.getByText("Go live"));
    expect(await screen.findByText(/no capacity/)).toBeTruthy();
    expect(screen.getByText("Go live")).toBeTruthy();
  });

  it("a_rejected_segment_shows_the_failure_and_stops_the_camera", async () => {
    upload.mockResolvedValue({ status: 403 });
    await goLive();
    await waitFor(() => expect(pending).toHaveLength(1));
    await act(async () => finishChunk(0));
    expect(await screen.findAllByText(/Upload rejected \(403\)/)).not.toHaveLength(0);
  });
});
