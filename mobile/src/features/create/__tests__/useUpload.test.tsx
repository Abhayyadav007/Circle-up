import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook, waitFor } from "@testing-library/react-native";
import type { ReactNode } from "react";

import type { VideoDto } from "@/api/types";

import { uploadVideo } from "../api/uploadApi";
import { useUpload } from "../hooks/useUpload";

jest.mock("../api/uploadApi", () => ({ uploadVideo: jest.fn() }));
const upload = uploadVideo as jest.Mock;

const file = { uri: "file:///a.mp4", contentType: "video/mp4" as const, sizeBytes: 10, durationMs: 1000 };
const meta = { kind: "video" as const, title: "T", description: "", visibility: "public" as const };
const video = { id: "v1", status: "processing" } as VideoDto;

function setup() {
  const client = new QueryClient();
  const invalidate = jest.spyOn(client, "invalidateQueries");
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  return { ...renderHook(() => useUpload(), { wrapper }), invalidate };
}

beforeEach(() => jest.clearAllMocks());

describe("useUpload", () => {
  it("starts_idle", () => {
    expect(setup().result.current.state).toEqual({ status: "idle" });
  });

  it("tracks_progress_then_reports_processing_video", async () => {
    upload.mockImplementation(async (_f, _m, onProgress) => {
      onProgress({ phase: "uploading", fraction: 0.5 });
      return video;
    });
    const { result, invalidate } = setup();

    await act(async () => {
      await result.current.start(file, meta);
    });

    expect(result.current.state).toEqual({ status: "done", video });
    expect(invalidate).toHaveBeenCalled();
  });

  it("exposes_uploading_fraction_while_in_flight", async () => {
    let release!: (v: VideoDto) => void;
    upload.mockImplementation(
      (_f, _m, onProgress) =>
        new Promise<VideoDto>((resolve) => {
          onProgress({ phase: "uploading", fraction: 0.4 });
          release = resolve;
        }),
    );
    const { result } = setup();

    act(() => {
      void result.current.start(file, meta);
    });
    await waitFor(() =>
      expect(result.current.state).toEqual({ status: "uploading", phase: "uploading", fraction: 0.4 }),
    );
    await act(async () => release(video));
  });

  it("failed_upload_shows_retry_and_retry_reuses_same_input", async () => {
    upload.mockRejectedValueOnce(new Error("boom")).mockResolvedValueOnce(video);
    const { result } = setup();

    await act(async () => {
      await result.current.start(file, meta);
    });
    expect(result.current.state).toEqual({ status: "error", message: "boom" });

    await act(async () => {
      await result.current.retry();
    });
    expect(upload).toHaveBeenCalledTimes(2);
    expect(upload.mock.calls[1][0]).toBe(file);
    expect(result.current.state).toEqual({ status: "done", video });
  });

  it("reset_returns_to_idle", async () => {
    upload.mockRejectedValueOnce({ message: "nope", status: 400 });
    const { result } = setup();
    await act(async () => {
      await result.current.start(file, meta);
    });
    expect(result.current.state).toEqual({ status: "error", message: "nope" });
    act(() => result.current.reset());
    expect(result.current.state).toEqual({ status: "idle" });
  });
});
