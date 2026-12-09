import * as FileSystem from "expo-file-system";

import { makePost, page } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { postApi, uploadToStorage } from "../api/postApi";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("expo-file-system", () => ({
  uploadAsync: jest.fn(),
  FileSystemUploadType: { BINARY_CONTENT: 0 },
}));

const uploadAsync = FileSystem.uploadAsync as jest.Mock;
const presigned = { url: "https://r2.test/p", method: "PUT" as const, headers: [["x-a", "b"]] as [string, string][], key: "k", expires_in: 60 };

beforeEach(() => {
  http.reset();
  uploadAsync.mockReset();
});

describe("postApi", () => {
  it("get_byUser_delete_hit_the_right_routes", async () => {
    http.on("GET", "/posts/p1", makePost());
    http.on("GET", "/profiles/ada/posts", page([makePost()]));
    http.on("DELETE", "/posts/p1", {});
    expect((await postApi.get("p1")).id).toBe("p1");
    await postApi.byUser("ada", "c");
    expect(http.callsTo("GET", "/profiles/ada/posts")[0]?.params).toEqual({ cursor: "c", limit: 18 });
    await postApi.delete("p1");
    expect(http.callsTo("DELETE", "/posts/p1")).toHaveLength(1);
  });

  it("createUploadUrl_then_create_post_from_the_key", async () => {
    http.on("POST", "/posts/uploads", presigned);
    http.on("POST", "/posts", makePost());
    expect((await postApi.createUploadUrl("image/jpeg")).key).toBe("k");
    expect(http.callsTo("POST", "/posts/uploads")[0]?.body).toEqual({ content_type: "image/jpeg" });
    await postApi.create({ imageKey: "k", caption: "hi" });
    expect(http.callsTo("POST", "/posts")[0]?.body).toEqual({ image_key: "k", caption: "hi" });
  });
});

describe("uploadToStorage", () => {
  it("PUTs_the_file_with_presigned_and_content_type_headers", async () => {
    uploadAsync.mockResolvedValue({ status: 200, body: "" });
    await uploadToStorage(presigned, "file:///a.jpg", "image/jpeg");
    expect(uploadAsync).toHaveBeenCalledWith("https://r2.test/p", "file:///a.jpg", {
      httpMethod: "PUT",
      uploadType: 0,
      headers: { "x-a": "b", "Content-Type": "image/jpeg" },
    });
  });

  it("a_non_2xx_response_throws_with_the_status_and_body", async () => {
    uploadAsync.mockResolvedValue({ status: 403, body: "denied" });
    await expect(uploadToStorage(presigned, "file:///a.jpg", "image/jpeg")).rejects.toThrow("Upload failed (403): denied");
  });
});
