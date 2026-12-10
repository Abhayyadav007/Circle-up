import { allowedActions } from "../policy";

const target = (role: "owner" | "admin" | "member", muted = false) => ({ role, muted });

describe("allowedActions", () => {
  it("nobody_moderates_themselves", () => {
    expect(allowedActions("owner", target("owner"), true)).toEqual([]);
    expect(allowedActions("admin", target("admin"), true)).toEqual([]);
  });
  it("members_have_no_moderation_actions", () => {
    expect(allowedActions("member", target("member"), false)).toEqual([]);
  });
  it("the_owner_can_promote_mute_kick_and_ban_a_member", () => {
    expect(allowedActions("owner", target("member"), false)).toEqual(["promote", "mute", "kick", "ban"]);
  });
  it("the_owner_can_demote_mute_kick_and_ban_an_admin", () => {
    expect(allowedActions("owner", target("admin"), false)).toEqual(["demote", "mute", "kick", "ban"]);
  });
  it("a_muted_target_offers_unmute_instead_of_mute", () => {
    expect(allowedActions("owner", target("member", true), false)).toEqual(["promote", "unmute", "kick", "ban"]);
  });
  it("admins_moderate_members_only_and_never_change_roles", () => {
    expect(allowedActions("admin", target("member"), false)).toEqual(["mute", "kick", "ban"]);
    expect(allowedActions("admin", target("admin"), false)).toEqual([]);
    expect(allowedActions("admin", target("owner"), false)).toEqual([]);
  });
  it("nobody_acts_on_the_owner", () => {
    expect(allowedActions("owner", target("owner"), false)).toEqual([]);
  });
  it("an_unknown_role_gets_nothing", () => {
    expect(allowedActions(null, target("member"), false)).toEqual([]);
  });
});
