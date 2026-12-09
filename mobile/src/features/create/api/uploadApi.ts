import * as FileSystem from "expo-file-system";

import { apiClient } from "@/api/client";
import type {
  CreateVideoUploadRequest,
  CreateVideoUploadResponse,
  VideoDto,
  VideoKind,
  VideoVisibility,
} from "@/api/types";

import { checkDuration } from "../lib/rules";

export type UploadFile = {
  uri: string;
  contentType: "video/mp4" | "video/quicktime";
  sizeBytes: number;
  /** Measured by the recorder or reported by the picker; null when unknown. */
  durationMs: number | null;
};

export type UploadMeta = {
  kind: VideoKind;
  title: string;
  description: string;
  visibility: VideoVisibility;
};

export type UploadProgress = {
  phase: "uploading" | "finalizing";
  /** 0..1 of bytes sent. */
  fraction: number;
};

/**
 * Full create flow: validate -> presign -> PUT bytes (with progress) -> finalize.
 * Resolves with the video row (status `processing`; the worker transcodes it).
 */
export async function uploadVideo(
  file: UploadFile,
  meta: UploadMeta,
  onProgress: (p: UploadProgress) => void,
): Promise<VideoDto> {
  const tooLong = checkDuration(meta.kind, file.durationMs);
  if (tooLong) throw new Error(tooLong);

  const body: CreateVideoUploadRequest = {
    kind: meta.kind,
    title: meta.title,
    description: meta.description,
    visibility: meta.visibility,
    size_bytes: file.sizeBytes,
    content_type: file.contentType,
    ...(file.durationMs != null ? { duration_ms: file.durationMs } : {}),
  };
  const presigned = (await apiClient.post<CreateVideoUploadResponse>("/videos/uploads", body)).data;

  onProgress({ phase: "uploading", fraction: 0 });
  await putSource(presigned, file, (fraction) => onProgress({ phase: "uploading", fraction }));

  onProgress({ phase: "finalizing", fraction: 1 });
  return (await apiClient.post<VideoDto>(`/videos/${presigned.video_id}/finalize`)).data;
}

async function putSource(
  presigned: CreateVideoUploadResponse,
  file: UploadFile,
  onFraction: (fraction: number) => void,
): Promise<void> {
  const headers = Object.fromEntries([
    ...presigned.upload_headers,
    ["Content-Type", file.contentType],
  ]);
  const task = FileSystem.createUploadTask(
    presigned.upload_url,
    file.uri,
    {
      httpMethod: "PUT",
      uploadType: FileSystem.FileSystemUploadType.BINARY_CONTENT,
      headers,
    },
    ({ totalBytesSent, totalBytesExpectedToSend }) => {
      if (totalBytesExpectedToSend > 0) onFraction(totalBytesSent / totalBytesExpectedToSend);
    },
  );
  const res = await task.uploadAsync();
  if (!res || res.status < 200 || res.status >= 300) {
    throw new Error(`Upload failed (${res?.status ?? 0}): ${res?.body?.slice(0, 200) ?? ""}`);
  }
}
