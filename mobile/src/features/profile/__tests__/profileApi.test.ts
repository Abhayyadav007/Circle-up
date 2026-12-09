import { makeProfile, page, makeUser } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { profileApi } from "../api/profileApi";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

beforeEach(() => http.reset());

describe("profileApi", () => {
  it("me_and_byUsername_fetch_profiles", async () => {
    http.on("GET", "/profiles/me", makeProfile({ is_me: true }));
    http.on("GET", "/profiles/ada", makeProfile());
    expect((await profileApi.me()).is_me).toBe(true);
    expect((await profileApi.byUsername("ada")).username).toBe("ada");
  });

  it("updateMe_PATCHes_only_the_given_fields", async () => {
    http.on("PATCH", "/profiles/me", makeProfile({ bio: "new" }));
    await profileApi.updateMe({ bio: "new" });
    expect(http.callsTo("PATCH", "/profiles/me")[0]?.body).toEqual({ bio: "new" });
  });

  it("follow_PUTs_and_unfollow_DELETEs", async () => {
    http.on("PUT", "/profiles/ada/follow", { following: true, followers_count: 6 });
    http.on("DELETE", "/profiles/ada/follow", { following: false, followers_count: 5 });
    expect(await profileApi.follow("ada")).toEqual({ following: true, followers_count: 6 });
    expect(await profileApi.unfollow("ada")).toEqual({ following: false, followers_count: 5 });
  });

  it("followers_and_following_pass_the_cursor", async () => {
    http.on("GET", "/profiles/ada/followers", page([makeUser()], "x"));
    http.on("GET", "/profiles/ada/following", page([]));
    expect((await profileApi.followers("ada", "c")).next_cursor).toBe("x");
    expect(http.callsTo("GET", "/profiles/ada/followers")[0]?.params).toEqual({ cursor: "c" });
    expect((await profileApi.following("ada")).items).toEqual([]);
  });
});
