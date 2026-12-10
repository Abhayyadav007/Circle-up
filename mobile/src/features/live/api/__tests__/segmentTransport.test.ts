import * as FileSystem from "expo-file-system";

import { useAuthStore } from "@/store/authStore";

import { createSegmentTransport } from "../segmentTransport";

jest.mock("expo-file-system", () => ({
  uploadAsync: jest.fn(),
  deleteAsync: jest.fn().mockResolvedValue(undefined),
  FileSystemUploadType: { BINARY_CONTENT: 0 },
}));
const upload = FileSystem.uploadAsync as jest.Mock;
const del = FileSystem.deleteAsync as jest.Mock;

beforeEach(() => {
  jest.clearAllMocks();
  useAuthStore.setState({ accessToken: "tok123" } as never);
});

describe("segment transport", () => {
  it("PUTs_the_raw_file_to_the_segment_url_with_bearer_auth", async () => {
    upload.mockResolvedValue({ status: 200 });
    const t = createSegmentTransport("s1", "http://api.test/api/v1");
    const res = await t({ seq: 4, uri: "file:///c4.mp4" });
    expect(res).toEqual({ status: 200 });
    expect(upload).toHaveBeenCalledWith(
      "http://api.test/api/v1/live/streams/s1/segments/4",
      "file:///c4.mp4",
      expect.objectContaining({
        httpMethod: "PUT",
        uploadType: 0,
        headers: expect.objectContaining({ Authorization: "Bearer tok123", "Content-Type": "video/mp4" }),
      }),
    );
  });

  it("deletes_the_local_chunk_after_a_confirmed_upload", async () => {
    upload.mockResolvedValue({ status: 200 });
    await createSegmentTransport("s1", "http://x")({ seq: 0, uri: "file:///c0.mp4" });
    expect(del).toHaveBeenCalledWith("file:///c0.mp4", { idempotent: true });
  });

  it("returns_the_server_error_message_and_keeps_the_chunk_on_409", async () => {
    upload.mockResolvedValue({ status: 409, body: '{"error":{"code":"conflict","message":"expected segment 2, got 3"}}' });
    const res = await createSegmentTransport("s1", "http://x")({ seq: 3, uri: "u" });
    expect(res).toEqual({ status: 409, message: "expected segment 2, got 3" });
    expect(del).not.toHaveBeenCalled();
  });

  it("treats_201_created_as_confirmed", async () => {
    upload.mockResolvedValue({ status: 201, body: "{}" });
    await createSegmentTransport("s1", "http://x")({ seq: 0, uri: "u" });
    expect(del).toHaveBeenCalled();
  });

  it("keeps_the_chunk_on_failure_so_it_can_be_retried", async () => {
    upload.mockResolvedValue({ status: 503 });
    const res = await createSegmentTransport("s1", "http://x")({ seq: 0, uri: "file:///c0.mp4" });
    expect(res.status).toBe(503);
    expect(del).not.toHaveBeenCalled();
  });

  it("lets_network_errors_propagate_for_the_queue_to_back_off", async () => {
    upload.mockRejectedValue(new Error("Network request failed"));
    await expect(createSegmentTransport("s1", "http://x")({ seq: 0, uri: "u" })).rejects.toThrow("Network");
  });

  it("omits_authorization_when_there_is_no_token", async () => {
    useAuthStore.setState({ accessToken: null } as never);
    upload.mockResolvedValue({ status: 401 });
    await createSegmentTransport("s1", "http://x")({ seq: 0, uri: "u" });
    expect(upload.mock.calls[0][2].headers.Authorization).toBeUndefined();
  });

  it("on_401_refreshes_auth_once_and_retries_with_the_new_token", async () => {
    upload.mockResolvedValueOnce({ status: 401 }).mockResolvedValueOnce({ status: 200 });
    const refreshAuth = jest.fn(async () => {
      useAuthStore.setState({ accessToken: "fresh" } as never);
    });
    const res = await createSegmentTransport("s1", "http://x", refreshAuth)({ seq: 0, uri: "u" });
    expect(res.status).toBe(200);
    expect(refreshAuth).toHaveBeenCalledTimes(1);
    expect(upload.mock.calls[1][2].headers.Authorization).toBe("Bearer fresh");
  });

  it("a_second_401_is_returned_to_the_queue_as_is", async () => {
    upload.mockResolvedValue({ status: 401 });
    const res = await createSegmentTransport("s1", "http://x", async () => {})({ seq: 0, uri: "u" });
    expect(res.status).toBe(401);
    expect(upload).toHaveBeenCalledTimes(2);
  });
});
