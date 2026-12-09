import * as SecureStore from "expo-secure-store";

import { authStore, useAuthStore } from "@/store/authStore";

const get = SecureStore.getItemAsync as jest.Mock;

beforeEach(() => {
  jest.clearAllMocks();
  useAuthStore.setState({ accessToken: null, refreshToken: null, hydrating: true, isAuthenticated: false });
});

describe("authStore", () => {
  it("starts_hydrating_and_signed_out", () => {
    const s = useAuthStore.getState();
    expect([s.hydrating, s.isAuthenticated, s.accessToken]).toEqual([true, false, null]);
  });

  it("hydrate_restores_tokens_from_secure_storage", async () => {
    get.mockImplementation(async (k: string) => (k === "circleup.accessToken" ? "a" : "r"));
    await useAuthStore.getState().hydrate();
    expect(useAuthStore.getState()).toMatchObject({
      accessToken: "a",
      refreshToken: "r",
      isAuthenticated: true,
      hydrating: false,
    });
  });

  it("hydrate_with_nothing_stored_ends_signed_out", async () => {
    get.mockResolvedValue(null);
    await useAuthStore.getState().hydrate();
    expect(useAuthStore.getState()).toMatchObject({ isAuthenticated: false, hydrating: false });
  });

  it("setTokens_persists_both_tokens_and_authenticates", async () => {
    await useAuthStore.getState().setTokens({ accessToken: "a2", refreshToken: "r2" });
    expect(SecureStore.setItemAsync).toHaveBeenCalledWith("circleup.accessToken", "a2");
    expect(SecureStore.setItemAsync).toHaveBeenCalledWith("circleup.refreshToken", "r2");
    expect(authStore.get().isAuthenticated).toBe(true);
  });

  it("clear_wipes_secure_storage_and_signs_out", async () => {
    await useAuthStore.getState().setTokens({ accessToken: "a", refreshToken: "r" });
    await useAuthStore.getState().clear();
    expect(SecureStore.deleteItemAsync).toHaveBeenCalledWith("circleup.accessToken");
    expect(SecureStore.deleteItemAsync).toHaveBeenCalledWith("circleup.refreshToken");
    expect(useAuthStore.getState()).toMatchObject({ accessToken: null, refreshToken: null, isAuthenticated: false });
  });
});
