import * as FileSystem from "expo-file-system";

import { apiClient } from "@/api/client";
import { env } from "@/config/env";
import { useAuthStore } from "@/store/authStore";

import type { Segment, Transport } from "../lib/segmentQueue";

/** Any authenticated call: apiClient's interceptor refreshes an expired token as a side effect. */
const defaultRefresh = (streamId: string) => async () => {
  await apiClient.get(`/live/streams/${streamId}`).catch(() => undefined);
};

/** `{ error: { message } }` from the backend, if the body is one. */
function errorMessage(body: string | undefined): string | undefined {
  try {
    return (JSON.parse(body ?? "") as { error?: { message?: string } }).error?.message;
  } catch {
    return undefined;
  }
}

/**
 * Real transport: raw-body binary PUT of one chunk (`expo-file-system`, no JSON wrapping).
 * The chunk file is deleted only after the server confirmed it (2xx; an identical replay is a 200).
 * A 401 triggers one token refresh + retry here, since this path bypasses axios.
 */
export function createSegmentTransport(
  streamId: string,
  baseUrl: string = env.apiBaseUrl,
  refreshAuth: () => Promise<void> = defaultRefresh(streamId),
): Transport {
  const url = (seq: number) => `${baseUrl}/live/streams/${streamId}/segments/${seq}`;

  const put = async (segment: Segment) => {
    const token = useAuthStore.getState().accessToken;
    const res = await FileSystem.uploadAsync(url(segment.seq), segment.uri, {
      httpMethod: "PUT",
      uploadType: FileSystem.FileSystemUploadType.BINARY_CONTENT,
      headers: { "Content-Type": "video/mp4", ...(token ? { Authorization: `Bearer ${token}` } : {}) },
    });
    return res;
  };

  return async (segment) => {
    let res = await put(segment);
    if (res.status === 401) {
      await refreshAuth();
      res = await put(segment);
    }
    const { status } = res;
    if (status >= 200 && status < 300) {
      await FileSystem.deleteAsync(segment.uri, { idempotent: true }).catch(() => undefined);
      return { status };
    }
    const message = errorMessage(res.body);
    return message ? { status, message } : { status };
  };
}
