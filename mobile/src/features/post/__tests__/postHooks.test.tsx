import { QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook, waitFor } from "@testing-library/react-native";
import * as FileSystem from "expo-file-system";
import type { ReactNode } from "react";

import { makePost } from "@/test/fixtures";
import { testClient } from "@/test/render";
import { http } from "@/test/mockHttp";

import { useCreatePost } from "../hooks/useCreatePost";
import { usePost } from "../hooks/usePost";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("expo-file-system", () => ({ uploadAsync: jest.fn(), FileSystemUploadType: { BINARY_CONTENT: 0 } }));

const uploadAsync = FileSystem.uploadAsync as jest.Mock;
const presigned = { url: "https://r2.test/p", method: "PUT", headers: [], key: "k1", expires_in: 60 };
const wrapper = ({ children }: { children: ReactNode }) => (
  <QueryClientProvider client={testClient()}>{children}</QueryClientProvider>
);

beforeEach(() => {
  http.reset();
  uploadAsync.mockReset();
});

describe("usePost", () => {
  it("loads_a_post_by_id", async () => {
    http.on("GET", "/posts/p1", makePost());
    const { result } = renderHook(() => usePost("p1"), { wrapper });
    await waitFor(() => expect(result.current.data?.caption).toBe("Sunset over the bay"));
  });
});

describe("useCreatePost", () => {
  const input = { fileUri: "file:///a.jpg", contentType: "image/jpeg", caption: "hi" };

  it("runs_presign_upload_save_in_order", async () => {
    http.on("POST", "/posts/uploads", presigned);
    http.on("POST", "/posts", makePost());
    uploadAsync.mockResolvedValue({ status: 200, body: "" });
    const { result } = renderHook(() => useCreatePost(), { wrapper });
    await act(async () => {
      await result.current.mutateAsync(input);
    });
    expect(http.callsTo("POST", "/posts")[0]?.body).toEqual({ image_key: "k1", caption: "hi" });
  });

  it("names_the_failing_step_when_the_storage_upload_fails", async () => {
    http.on("POST", "/posts/uploads", presigned);
    uploadAsync.mockResolvedValue({ status: 500, body: "boom" });
    const { result } = renderHook(() => useCreatePost(), { wrapper });
    await act(async () => {
      await expect(result.current.mutateAsync(input)).rejects.toThrow("[uploading image] Upload failed (500): boom");
    });
    expect(http.callsTo("POST", "/posts")).toHaveLength(0);
  });

  it("names_the_failing_step_when_presign_fails", async () => {
    http.fail("POST", "/posts/uploads", 500, "no presign");
    const { result } = renderHook(() => useCreatePost(), { wrapper });
    await act(async () => {
      await expect(result.current.mutateAsync(input)).rejects.toThrow("[requesting upload URL] no presign");
    });
  });
});
