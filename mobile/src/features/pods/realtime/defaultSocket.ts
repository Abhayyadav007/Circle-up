import { apiClient } from "@/api/client";
import { env } from "@/config/env";
import { useAuthStore } from "@/store/authStore";

import { PodsSocket } from "./socket";

/** `http://host/api/v1` -> `ws://host/api/v1/pods/ws?token=…` (https -> wss). */
export function podsSocketUrl(apiBaseUrl: string, token: string): string {
  return `${apiBaseUrl.replace(/^http/, "ws").replace(/\/$/, "")}/pods/ws?token=${encodeURIComponent(token)}`;
}

/**
 * Socket wired to the real backend. The token is read fresh on every attempt; before a
 * *re*connect we make one cheap authenticated REST call so the axios interceptor can
 * refresh an expired access token (the server closes the socket with 4001 on expiry).
 */
export function createDefaultSocket(): PodsSocket {
  let first = true;
  return new PodsSocket({
    url: async () => {
      if (!first) await apiClient.get("/pods/mine", { params: { limit: 1 } }).catch(() => undefined);
      first = false;
      const token = useAuthStore.getState().accessToken;
      if (!token) throw new Error("not signed in");
      return podsSocketUrl(env.apiBaseUrl, token);
    },
  });
}
