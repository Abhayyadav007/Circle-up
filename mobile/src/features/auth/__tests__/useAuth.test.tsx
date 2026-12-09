import { act, renderHook, waitFor } from "@testing-library/react-native";
import type { ReactNode } from "react";
import { QueryClientProvider } from "@tanstack/react-query";

import { queryClient } from "@/api/queryClient";
import { useAuthStore } from "@/store/authStore";
import { tokenPairWire } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { googleSignOut } from "../api/googleSignIn";
import { useAuth } from "../hooks/useAuth";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("../api/googleSignIn", () => ({
  getGoogleIdToken: jest.fn(async () => "google-id"),
  googleSignOut: jest.fn(async () => undefined),
}));

const wrapper = ({ children }: { children: ReactNode }) => (
  <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
);

beforeEach(() => {
  http.reset();
  queryClient.clear();
  useAuthStore.setState({ accessToken: null, refreshToken: null, isAuthenticated: false, hydrating: false });
});

describe("useAuth", () => {
  it("login_success_stores_tokens_and_authenticates", async () => {
    http.on("POST", "/auth/login", tokenPairWire);
    const { result } = renderHook(() => useAuth(), { wrapper });
    await act(async () => {
      await result.current.login.mutateAsync({ email: "a@b.c", password: "pw" });
    });
    await waitFor(() => expect(result.current.login.isSuccess).toBe(true));
    expect(useAuthStore.getState()).toMatchObject({ accessToken: "access-1", isAuthenticated: true });
  });

  it("login_failure_leaves_the_user_signed_out_and_exposes_the_error", async () => {
    http.fail("POST", "/auth/login", 401, "Invalid email or password");
    const { result } = renderHook(() => useAuth(), { wrapper });
    act(() => result.current.login.mutate({ email: "a@b.c", password: "bad" }));
    await waitFor(() => expect(result.current.login.isError).toBe(true));
    expect(useAuthStore.getState().isAuthenticated).toBe(false);
    expect(result.current.login.error).toMatchObject({ message: "Invalid email or password" });
  });

  it("signup_success_authenticates", async () => {
    http.on("POST", "/auth/signup", tokenPairWire);
    const { result } = renderHook(() => useAuth(), { wrapper });
    await act(async () => {
      await result.current.signup.mutateAsync({ email: "a@b.c", username: "ada", password: "pw" });
    });
    await waitFor(() => expect(result.current.signup.isSuccess).toBe(true));
    expect(useAuthStore.getState().isAuthenticated).toBe(true);
  });

  it("googleSignIn_exchanges_the_id_token_for_a_session", async () => {
    http.on("POST", "/auth/oauth/google", tokenPairWire);
    const { result } = renderHook(() => useAuth(), { wrapper });
    await act(async () => {
      await result.current.googleSignIn.mutateAsync();
    });
    await waitFor(() => expect(result.current.googleSignIn.isSuccess).toBe(true));
    expect(http.callsTo("POST", "/auth/oauth/google")[0]?.body).toEqual({ id_token: "google-id" });
    expect(useAuthStore.getState().isAuthenticated).toBe(true);
  });

  it("logout_signs_out_of_google_clears_tokens_and_empties_the_query_cache", async () => {
    await useAuthStore.getState().setTokens({ accessToken: "a", refreshToken: "r" });
    queryClient.setQueryData(["feed", "home"], { cached: true });
    const { result } = renderHook(() => useAuth(), { wrapper });
    await act(async () => {
      await result.current.logout();
    });
    expect(googleSignOut).toHaveBeenCalled();
    expect(useAuthStore.getState().isAuthenticated).toBe(false);
    expect(queryClient.getQueryData(["feed", "home"])).toBeUndefined();
  });
});
