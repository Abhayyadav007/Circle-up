/** googleSignIn reads env and the native module lazily, so each case loads a fresh copy. */
function load({ webClientId = "web-id", native = true }: { webClientId?: string; native?: boolean } = {}) {
  jest.resetModules();
  jest.doMock("@/config/env", () => ({ env: { googleWebClientId: webClientId, googleIosClientId: "ios-id" } }));
  const GoogleSignin = {
    configure: jest.fn(),
    hasPlayServices: jest.fn(async () => true),
    signIn: jest.fn(async () => ({ data: { idToken: "tok" } })),
    signOut: jest.fn(async () => undefined),
  };
  if (native) jest.doMock("@react-native-google-signin/google-signin", () => ({ GoogleSignin }));
  else
    jest.doMock("@react-native-google-signin/google-signin", () => {
      throw new Error("RNGoogleSignin could not be found");
    });
  return { mod: require("../api/googleSignIn") as typeof import("../api/googleSignIn"), GoogleSignin };
}

describe("googleSignIn", () => {
  it("is_available_only_with_the_native_module_and_a_client_id", () => {
    expect(load().mod.isGoogleSignInAvailable()).toBe(true);
    expect(load({ webClientId: "" }).mod.isGoogleSignInAvailable()).toBe(false);
    expect(load({ native: false }).mod.isGoogleSignInAvailable()).toBe(false);
  });

  it("configure_passes_client_ids_and_is_a_noop_when_unavailable", () => {
    const a = load();
    a.mod.configureGoogleSignIn();
    expect(a.GoogleSignin.configure).toHaveBeenCalledWith({ webClientId: "web-id", iosClientId: "ios-id", offlineAccess: false });
    const b = load({ webClientId: "" });
    b.mod.configureGoogleSignIn();
    expect(b.GoogleSignin.configure).not.toHaveBeenCalled();
  });

  it("getGoogleIdToken_returns_the_token_from_the_v13_shape", async () => {
    expect(await load().mod.getGoogleIdToken()).toBe("tok");
  });

  it("getGoogleIdToken_accepts_the_legacy_shape", async () => {
    const { mod, GoogleSignin } = load();
    GoogleSignin.signIn.mockResolvedValueOnce({ idToken: "legacy" } as never);
    expect(await mod.getGoogleIdToken()).toBe("legacy");
  });

  it("getGoogleIdToken_explains_expo_go_when_the_module_is_missing", async () => {
    await expect(load({ native: false }).mod.getGoogleIdToken()).rejects.toThrow(/development build/);
  });

  it("getGoogleIdToken_requires_a_configured_client_id", async () => {
    await expect(load({ webClientId: "" }).mod.getGoogleIdToken()).rejects.toThrow(/not configured/);
  });

  it("getGoogleIdToken_fails_when_google_returns_no_token", async () => {
    const { mod, GoogleSignin } = load();
    GoogleSignin.signIn.mockResolvedValueOnce({ data: {} } as never);
    await expect(mod.getGoogleIdToken()).rejects.toThrow(/did not return an ID token/);
  });

  it("googleSignOut_swallows_native_errors_and_works_without_the_module", async () => {
    const { mod, GoogleSignin } = load();
    GoogleSignin.signOut.mockRejectedValueOnce(new Error("not signed in"));
    await expect(mod.googleSignOut()).resolves.toBeUndefined();
    await expect(load({ native: false }).mod.googleSignOut()).resolves.toBeUndefined();
  });
});
