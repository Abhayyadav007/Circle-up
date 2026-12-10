import { http } from "@/test/mockHttp";

import { uploadStoreImage } from "../api/imageUpload";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
const mockUpload = jest.fn();
jest.mock("@/features/post/api/postApi", () => ({ uploadToStorage: (...a: unknown[]) => mockUpload(...a) }));

beforeEach(() => {
  http.reset();
  mockUpload.mockReset();
});

describe("uploadStoreImage", () => {
  it("presigns_then_puts_and_returns_the_key", async () => {
    const presigned = { url: "u", method: "PUT", headers: [], key: "stores/u1/a.jpg", expires_in: 60 };
    http.on("POST", "/stores/uploads", presigned);
    mockUpload.mockResolvedValue(undefined);
    await expect(uploadStoreImage("file:///a.jpg", "image/jpeg")).resolves.toBe("stores/u1/a.jpg");
    expect(mockUpload).toHaveBeenCalledWith(presigned, "file:///a.jpg", "image/jpeg");
  });

  it("propagates_a_failed_put_and_returns_no_key", async () => {
    http.on("POST", "/stores/uploads", { url: "u", method: "PUT", headers: [], key: "k", expires_in: 60 });
    mockUpload.mockRejectedValue(new Error("Upload failed (500)"));
    await expect(uploadStoreImage("file:///a.jpg", "image/jpeg")).rejects.toThrow("Upload failed (500)");
  });
});
