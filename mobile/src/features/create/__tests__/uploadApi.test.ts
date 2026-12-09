import * as FileSystem from "expo-file-system";

import { apiClient } from "@/api/client";
import type { CreateVideoUploadResponse, VideoDto } from "@/api/types";

import { uploadVideo, type UploadFile, type UploadMeta } from "../api/uploadApi";

jest.mock("@/api/client", () => ({ apiClient: { post: jest.fn() } }));
jest.mock("expo-file-system", () => ({
  createUploadTask: jest.fn(),
  FileSystemUploadType: { BINARY_CONTENT: 0 },
}));

const post = apiClient.post as jest.Mock;
const createUploadTask = FileSystem.createUploadTask as jest.Mock;

const presign: CreateVideoUploadResponse = {
  video_id: "v1",
  source_key: "videos/u/v1/source.mp4",
  upload_url: "http://storage/put",
  upload_method: "PUT",
  upload_headers: [["x-amz-acl", "private"]],
  expires_in: 900,
};
const video = { id: "v1", status: "processing" } as VideoDto;

const file: UploadFile = { uri: "file:///clip.mp4", contentType: "video/mp4", sizeBytes: 5000, durationMs: 30_000 };
const meta: UploadMeta = { kind: "reel", title: "Hi", description: "", visibility: "public" };

function mockHappyPath(progress: [number, number][] = []) {
  post.mockImplementation(async (url: string) => {
    if (url === "/videos/uploads") return { data: presign };
    if (url === "/videos/v1/finalize") return { data: video };
    throw new Error(`unexpected ${url}`);
  });
  createUploadTask.mockImplementation((_url, _uri, _opts, cb) => ({
    uploadAsync: async () => {
      progress.forEach(([sent, total]) => cb({ totalBytesSent: sent, totalBytesExpectedToSend: total }));
      return { status: 200, body: "" };
    },
  }));
}

beforeEach(() => jest.clearAllMocks());

describe("uploadVideo", () => {
  it("reel_over_90s_rejected_before_upload", async () => {
    mockHappyPath();
    await expect(
      uploadVideo({ ...file, durationMs: 90_001 }, meta, jest.fn()),
    ).rejects.toMatchObject({ message: "Reels can be up to 90 seconds." });
    expect(post).not.toHaveBeenCalled();
    expect(createUploadTask).not.toHaveBeenCalled();
  });

  it("upload_reports_progress_then_finalizes", async () => {
    mockHappyPath([[1000, 5000], [5000, 5000]]);
    const onProgress = jest.fn();

    const result = await uploadVideo(file, meta, onProgress);

    expect(result).toBe(video);
    expect(post).toHaveBeenNthCalledWith(1, "/videos/uploads", {
      kind: "reel",
      title: "Hi",
      description: "",
      visibility: "public",
      size_bytes: 5000,
      duration_ms: 30_000,
      content_type: "video/mp4",
    });
    expect(createUploadTask).toHaveBeenCalledWith(
      "http://storage/put",
      "file:///clip.mp4",
      expect.objectContaining({
        httpMethod: "PUT",
        headers: { "x-amz-acl": "private", "Content-Type": "video/mp4" },
      }),
      expect.any(Function),
    );
    expect(onProgress.mock.calls.map((c) => c[0])).toEqual([
      { phase: "uploading", fraction: 0 },
      { phase: "uploading", fraction: 0.2 },
      { phase: "uploading", fraction: 1 },
      { phase: "finalizing", fraction: 1 },
    ]);
    // finalize only after the bytes are stored
    expect(post).toHaveBeenNthCalledWith(2, "/videos/v1/finalize");
    expect(createUploadTask.mock.invocationCallOrder[0] as number).toBeLessThan(post.mock.invocationCallOrder[1] as number);
  });

  it("failed_storage_put_throws_and_does_not_finalize", async () => {
    mockHappyPath();
    createUploadTask.mockImplementation(() => ({
      uploadAsync: async () => ({ status: 403, body: "denied" }),
    }));
    await expect(uploadVideo(file, meta, jest.fn())).rejects.toThrow(/Upload failed \(403\)/);
    expect(post).toHaveBeenCalledTimes(1);
  });

  it("omits_duration_when_unknown_and_uses_quicktime_type", async () => {
    mockHappyPath();
    await uploadVideo(
      { ...file, contentType: "video/quicktime", durationMs: null },
      { ...meta, kind: "video" },
      jest.fn(),
    );
    const body = post.mock.calls[0][1];
    expect(body.content_type).toBe("video/quicktime");
    expect(body).not.toHaveProperty("duration_ms");
  });
});
