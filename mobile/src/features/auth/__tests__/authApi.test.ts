import { tokenPairWire } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { authApi } from "../api/authApi";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

beforeEach(() => http.reset());

describe("authApi", () => {
  it("login_posts_credentials_and_maps_the_token_pair", async () => {
    http.on("POST", "/auth/login", tokenPairWire);
    const pair = await authApi.login({ email: "a@b.c", password: "pw" });
    expect(pair).toEqual({ accessToken: "access-1", refreshToken: "refresh-1" });
    expect(http.callsTo("POST", "/auth/login")[0]?.body).toEqual({ email: "a@b.c", password: "pw" });
  });

  it("signup_sends_snake_case_display_name", async () => {
    http.on("POST", "/auth/signup", tokenPairWire);
    await authApi.signup({ email: "a@b.c", username: "ada", password: "pw", displayName: "Ada" });
    expect(http.callsTo("POST", "/auth/signup")[0]?.body).toEqual({
      email: "a@b.c",
      username: "ada",
      password: "pw",
      display_name: "Ada",
    });
  });

  it("oauthGoogle_forwards_the_id_token", async () => {
    http.on("POST", "/auth/oauth/google", tokenPairWire);
    await authApi.oauthGoogle("idtok");
    expect(http.callsTo("POST", "/auth/oauth/google")[0]?.body).toEqual({ id_token: "idtok" });
  });

  it("login_failure_propagates_the_api_error", async () => {
    http.fail("POST", "/auth/login", 401, "Invalid email or password");
    await expect(authApi.login({ email: "x", password: "y" })).rejects.toMatchObject({ status: 401 });
  });
});
