import { fireEvent, screen, waitFor } from "@testing-library/react-native";
import { Alert } from "react-native";

import type { RootStackScreenProps } from "@/navigation/types";
import { makeMember, makePod, makePodUser } from "@/test/fixtures/pods";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { MembersScreen } from "../screens/MembersScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const members = [
  makeMember({ user: makePodUser({ id: "me", username: "me", display_name: "Me" }), role: "owner", online: true }),
  makeMember({ user: makePodUser({ id: "u2", username: "bob", display_name: "Bob" }), role: "admin" }),
  makeMember({ user: makePodUser({ id: "u3", username: "cy", display_name: "Cy" }), role: "member", muted_until: "2099-01-01T00:00:00Z" }),
  makeMember({ user: makePodUser({ id: "u4", username: "di", display_name: "Di" }), role: "member" }),
];

function renderScreen() {
  const props = { route: { key: "k", name: "PodMembers", params: { podId: "p1" } }, navigation: {} } as unknown as RootStackScreenProps<"PodMembers">;
  return renderWithProviders(<MembersScreen {...props} />);
}

const confirmAlerts = () =>
  jest.spyOn(Alert, "alert").mockImplementation((_t, _m, buttons) => {
    buttons?.find((b) => b.style === "destructive")?.onPress?.();
  });

beforeEach(() => {
  http.reset();
  http.on("GET", "/profiles/me", { id: "me", username: "me", display_name: "Me", avatar_url: null, bio: "", counts: {}, created_at: "", is_following: null, is_me: true });
  http.on("GET", "/pods/p1", makePod({ my_role: "owner" }));
  http.on("GET", "/pods/p1/members", { items: members, next_cursor: null });
});

describe("<MembersScreen /> (HTTP mocked)", () => {
  it("lists_members_with_roles_presence_and_mute_state", async () => {
    renderScreen();
    expect(await screen.findByText("Bob")).toBeTruthy();
    expect(screen.getByText("Owner")).toBeTruthy();
    expect(screen.getByText("Admin")).toBeTruthy();
    expect(screen.getByLabelText("Me is online")).toBeTruthy();
    expect(screen.getByText("Muted")).toBeTruthy();
  });

  it("the_owner_gets_manage_buttons_for_everyone_but_themself_and_the_hierarchy_is_respected", async () => {
    renderScreen();
    await screen.findByText("Bob");
    await waitFor(() => expect(screen.getByLabelText("Manage Bob")).toBeTruthy());
    expect(screen.queryByLabelText("Manage Me")).toBeNull();
    expect(screen.getByLabelText("Manage Cy")).toBeTruthy();
  });

  it("an_admin_cannot_manage_other_admins_or_the_owner", async () => {
    http.on("GET", "/pods/p1", makePod({ my_role: "admin" }));
    http.on("GET", "/profiles/me", { id: "u2", username: "bob", display_name: "Bob", avatar_url: null, bio: "", counts: {}, created_at: "", is_following: null, is_me: true });
    renderScreen();
    await screen.findByText("Cy");
    await waitFor(() => expect(screen.getByLabelText("Manage Di")).toBeTruthy());
    expect(screen.queryByLabelText("Manage Me")).toBeNull();
    expect(screen.queryByLabelText("Manage Bob")).toBeNull();
  });

  it("a_plain_member_sees_no_manage_buttons", async () => {
    http.on("GET", "/pods/p1", makePod({ my_role: "member" }));
    renderScreen();
    await screen.findByText("Bob");
    await waitFor(() => expect(http.callsTo("GET", "/pods/p1").length).toBeGreaterThan(0));
    expect(screen.queryByLabelText(/^Manage /)).toBeNull();
  });

  it("the_owner_promotes_a_member_to_admin", async () => {
    http.on("PATCH", "/pods/p1/members/u4", null);
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Manage Di"));
    fireEvent.press(await screen.findByLabelText("Make admin"));
    await waitFor(() => expect(http.callsTo("PATCH", "/pods/p1/members/u4")[0]?.body).toEqual({ role: "admin" }));
  });

  it("mutes_for_a_chosen_duration_and_unmutes", async () => {
    http.on("POST", "/pods/p1/members/u4/mute", null);
    http.on("DELETE", "/pods/p1/members/u3/mute", null);
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Manage Di"));
    fireEvent.press(await screen.findByLabelText("Mute for 1 hour"));
    await waitFor(() => expect(http.callsTo("POST", "/pods/p1/members/u4/mute")[0]?.body).toEqual({ minutes: 60 }));

    fireEvent.press(await screen.findByLabelText("Manage Cy"));
    fireEvent.press(await screen.findByLabelText("Unmute"));
    await waitFor(() => expect(http.callsTo("DELETE", "/pods/p1/members/u3/mute")).toHaveLength(1));
  });

  it("kick_and_ban_ask_for_confirmation", async () => {
    http.on("POST", "/pods/p1/members/u4/kick", null);
    http.on("POST", "/pods/p1/bans", null);
    const alert = confirmAlerts();
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Manage Di"));
    fireEvent.press(await screen.findByLabelText("Kick"));
    await waitFor(() => expect(http.callsTo("POST", "/pods/p1/members/u4/kick")).toHaveLength(1));
    fireEvent.press(await screen.findByLabelText("Manage Di"));
    fireEvent.press(await screen.findByLabelText("Ban"));
    await waitFor(() => expect(http.callsTo("POST", "/pods/p1/bans")[0]?.body).toMatchObject({ user_id: "u4" }));
    alert.mockRestore();
  });

  it("a_declined_confirmation_does_nothing", async () => {
    const alert = jest.spyOn(Alert, "alert").mockImplementation(() => undefined);
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Manage Di"));
    fireEvent.press(await screen.findByLabelText("Kick"));
    expect(http.callsTo("POST", "/pods/p1/members/u4/kick")).toHaveLength(0);
    alert.mockRestore();
  });

  it("a_moderation_failure_is_shown", async () => {
    http.on("POST", "/pods/p1/members/u4/mute", () => {
      throw { status: 403, code: "forbidden", message: "You can't moderate this member" };
    });
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Manage Di"));
    fireEvent.press(await screen.findByLabelText("Mute for 10 minutes"));
    expect(await screen.findByText("You can't moderate this member")).toBeTruthy();
  });

  it("shows_an_error_with_retry", async () => {
    http.fail("GET", "/pods/p1/members", 500);
    renderScreen();
    expect(await screen.findByText("Couldn't load members.")).toBeTruthy();
    http.on("GET", "/pods/p1/members", { items: members, next_cursor: null });
    fireEvent.press(screen.getByText("Retry"));
    expect(await screen.findByText("Bob")).toBeTruthy();
  });
});
