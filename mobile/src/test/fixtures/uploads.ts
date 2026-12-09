import type { CreateVideoUploadResponse } from "@/api/types";

export function makeUploadResponse(over: Partial<CreateVideoUploadResponse> = {}): CreateVideoUploadResponse {
  return {
    video_id: "new1",
    source_key: "videos/new1/source.mp4",
    upload_url: "https://r2.test/put/new1",
    upload_method: "PUT",
    upload_headers: [["x-amz-meta-video", "new1"]],
    expires_in: 600,
    ...over,
  };
}
