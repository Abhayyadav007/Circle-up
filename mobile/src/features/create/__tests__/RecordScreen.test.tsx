import { act, fireEvent, render, screen } from "@testing-library/react-native";
import * as Camera from "expo-camera";

import { RecordScreen } from "../screens/RecordScreen";

const mockReplace = jest.fn();
const mockGoBack = jest.fn();
let mockKind: "reel" | "video" = "reel";
jest.mock("@react-navigation/native", () => ({
  useNavigation: () => ({ replace: mockReplace, goBack: mockGoBack }),
  useRoute: () => ({ params: { kind: mockKind } }),
}));

let finishRecording: (v: { uri: string } | undefined) => void;
const recordAsync = jest.fn(
  () => new Promise<{ uri: string } | undefined>((resolve) => (finishRecording = resolve)),
);
const stopRecording = jest.fn(() => finishRecording({ uri: "file:///rec.mov" }));

jest.mock("expo-camera", () => {
  const React = require("react");
  const { View } = require("react-native");
  return {
    CameraView: React.forwardRef((props: object, ref: React.Ref<unknown>) => {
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
(global as any).__rec = (...a: unknown[]) => (recordAsync as any)(...a);
(global as any).__stop = () => stopRecording();

const granted = { granted: true };
const camPerm = Camera.useCameraPermissions as jest.Mock;
const micPerm = Camera.useMicrophonePermissions as jest.Mock;

beforeEach(() => {
  jest.clearAllMocks();
  jest.useFakeTimers();
  jest.setSystemTime(0);
  mockKind = "reel";
  camPerm.mockReturnValue([granted, jest.fn()]);
  micPerm.mockReturnValue([granted, jest.fn()]);
});
afterEach(() => jest.useRealTimers());

describe("<RecordScreen />", () => {
  it("asks_for_permissions_when_not_granted", async () => {
    const requestCam = jest.fn(async () => ({ granted: true }));
    const requestMic = jest.fn(async () => ({ granted: true }));
    camPerm.mockReturnValue([{ granted: false }, requestCam]);
    micPerm.mockReturnValue([{ granted: false }, requestMic]);
    render(<RecordScreen />);

    expect(screen.queryByTestId("camera")).toBeNull();
    await act(async () => {
      fireEvent.press(screen.getByText("Allow camera and microphone"));
    });
    expect(requestCam).toHaveBeenCalled();
    expect(requestMic).toHaveBeenCalled();
  });

  it("reel_recording_is_capped_at_90_seconds_natively", () => {
    render(<RecordScreen />);
    fireEvent.press(screen.getByLabelText("Start recording"));
    expect(recordAsync).toHaveBeenCalledWith(expect.objectContaining({ maxDuration: 90 }));
  });

  it("long_video_recording_is_capped_at_15_minutes", () => {
    mockKind = "video";
    render(<RecordScreen />);
    fireEvent.press(screen.getByLabelText("Start recording"));
    expect(recordAsync).toHaveBeenCalledWith(expect.objectContaining({ maxDuration: 900 }));
  });

  it("shows_elapsed_clock_while_recording", () => {
    render(<RecordScreen />);
    fireEvent.press(screen.getByLabelText("Start recording"));
    act(() => {
      jest.advanceTimersByTime(5_000);
    });
    expect(screen.getByText("0:05")).toBeTruthy();
  });

  it("stopping_opens_details_with_measured_duration", async () => {
    render(<RecordScreen />);
    fireEvent.press(screen.getByLabelText("Start recording"));
    act(() => {
      jest.advanceTimersByTime(12_000);
    });
    await act(async () => {
      fireEvent.press(screen.getByLabelText("Stop recording"));
    });
    expect(mockReplace).toHaveBeenCalledWith("CreateDetails", {
      kind: "reel",
      uri: "file:///rec.mov",
      contentType: "video/quicktime",
      sizeBytes: null,
      durationMs: 12_000,
    });
  });

  it("auto_stopped_reel_never_reports_more_than_90_seconds", async () => {
    render(<RecordScreen />);
    fireEvent.press(screen.getByLabelText("Start recording"));
    act(() => {
      jest.advanceTimersByTime(90_400); // native cap hit; timers drift slightly
    });
    await act(async () => {
      finishRecording({ uri: "file:///rec.mp4" });
    });
    expect(mockReplace.mock.calls[0][1].durationMs).toBe(90_000);
  });

  it("flip_button_switches_camera_facing", () => {
    render(<RecordScreen />);
    expect(screen.getByTestId("camera").props.facing).toBe("back");
    fireEvent.press(screen.getByLabelText("Flip camera"));
    expect(screen.getByTestId("camera").props.facing).toBe("front");
  });

  it("recording_failure_shows_message_and_allows_retry", async () => {
    recordAsync.mockRejectedValueOnce(new Error("camera busy"));
    render(<RecordScreen />);
    await act(async () => {
      fireEvent.press(screen.getByLabelText("Start recording"));
    });
    expect(screen.getByText(/camera busy/)).toBeTruthy();
    expect(screen.getByLabelText("Start recording")).toBeTruthy();
    expect(mockReplace).not.toHaveBeenCalled();
  });
});
