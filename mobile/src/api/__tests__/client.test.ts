import axios, { AxiosError, type InternalAxiosRequestConfig } from "axios";
import * as SecureStore from "expo-secure-store";

import { apiClient } from "@/api/client";
import { errorBody } from "@/test/fixtures";
import { useAuthStore } from "@/store/authStore";

type Reply = { status: number; data?: unknown };
let replies: Reply[];
let seen: { url?: string; auth?: string }[];

/** Fake the network under the real axios instance: interceptors run for real. */
function installAdapter() {
  apiClient.defaults.adapter = async (config: InternalAxiosRequestConfig) => {
    seen.push({ url: config.url, auth: config.headers.get("Authorization") as string | undefined });
    const next = replies.shift() ?? { status: 200, data: {} };
    const response = { status: next.status, statusText: "", headers: {}, config, data: next.data };
    if (next.status >= 400) {
      throw new AxiosError("Request failed", "ERR_BAD_REQUEST", config, null, response as never);
    }
    return response as never;
  };
}

const refreshPost = jest.spyOn(axios, "post");

beforeEach(async () => {
  replies = [];
  seen = [];
  installAdapter();
  refreshPost.mockReset();
  await useAuthStore.getState().setTokens({ accessToken: "old-access", refreshToken: "old-refresh" });
});

describe("apiClient request interceptor", () => {
  it("attaches_the_bearer_token_when_signed_in", async () => {
    await apiClient.get("/feed");
    expect(seen[0]?.auth).toBe("Bearer old-access");
  });

  it("sends_no_authorization_header_when_signed_out", async () => {
    await useAuthStore.getState().clear();
    await apiClient.get("/feed");
    expect(seen[0]?.auth).toBeUndefined();
  });
});

describe("apiClient token refresh", () => {
  it("refreshes_once_on_401_then_retries_with_the_new_token", async () => {
    replies = [{ status: 401 }, { status: 200, data: { ok: true } }];
    refreshPost.mockResolvedValueOnce({ data: { access_token: "new-access", refresh_token: "new-refresh" } });

    const res = await apiClient.get("/studio/dashboard");

    expect(res.data).toEqual({ ok: true });
    expect(refreshPost).toHaveBeenCalledTimes(1);
    expect(refreshPost.mock.calls[0]?.[1]).toEqual({ refresh_token: "old-refresh" });
    expect(seen.map((s) => s.auth)).toEqual(["Bearer old-access", "Bearer new-access"]);
    expect(useAuthStore.getState().accessToken).toBe("new-access");
    expect(SecureStore.setItemAsync).toHaveBeenCalledWith("circleup.refreshToken", "new-refresh");
  });

  it("concurrent_401s_share_one_refresh_call", async () => {
    replies = [{ status: 401 }, { status: 401 }, { status: 200 }, { status: 200 }];
    let release!: () => void;
    refreshPost.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          release = () => resolve({ data: { access_token: "n", refresh_token: "r" } });
        }) as never,
    );

    const both = Promise.all([apiClient.get("/a"), apiClient.get("/b")]);
    await new Promise((r) => setTimeout(r, 10));
    release();
    await both;

    expect(refreshPost).toHaveBeenCalledTimes(1);
  });

  it("does_not_retry_forever_when_the_retry_is_also_401", async () => {
    replies = [{ status: 401 }, { status: 401, data: errorBody("unauthorized", "nope") }];
    refreshPost.mockResolvedValueOnce({ data: { access_token: "n", refresh_token: "r" } });

    await expect(apiClient.get("/x")).rejects.toMatchObject({ status: 401, code: "unauthorized" });
    expect(refreshPost).toHaveBeenCalledTimes(1);
  });

  it("failed_refresh_signs_the_user_out_and_rejects_with_the_401", async () => {
    replies = [{ status: 401, data: errorBody("unauthorized", "expired") }];
    refreshPost.mockRejectedValueOnce(new Error("refresh denied"));

    await expect(apiClient.get("/x")).rejects.toMatchObject({ status: 401 });
    expect(useAuthStore.getState().isAuthenticated).toBe(false);
    expect(useAuthStore.getState().refreshToken).toBeNull();
  });

  it("without_a_refresh_token_a_401_just_rejects", async () => {
    useAuthStore.setState({ refreshToken: null });
    replies = [{ status: 401 }];
    await expect(apiClient.get("/x")).rejects.toMatchObject({ status: 401 });
    expect(refreshPost).not.toHaveBeenCalled();
  });

  it("never_tries_to_refresh_for_auth_endpoints", async () => {
    replies = [{ status: 401, data: errorBody("invalid_credentials", "Invalid email or password") }];
    await expect(apiClient.post("/auth/login", {})).rejects.toMatchObject({
      status: 401,
      code: "invalid_credentials",
      message: "Invalid email or password",
    });
    expect(refreshPost).not.toHaveBeenCalled();
  });
});

describe("apiClient error normalisation", () => {
  it("maps_the_backend_error_body_to_an_ApiError_with_field_errors", async () => {
    const fields = [{ field: "email", message: "invalid" }];
    replies = [{ status: 422, data: errorBody("validation", "Bad input", fields) }];
    await expect(apiClient.post("/auth/signup", {})).rejects.toEqual({
      status: 422,
      code: "validation",
      message: "Bad input",
      fields,
    });
  });

  it("maps_a_network_failure_to_status_0_network_error", async () => {
    apiClient.defaults.adapter = async (config) => {
      throw new AxiosError("Network Error", "ERR_NETWORK", config);
    };
    await expect(apiClient.get("/x")).rejects.toMatchObject({ status: 0, code: "network_error", message: "Network Error" });
  });
});
