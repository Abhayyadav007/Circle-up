import { fireEvent, screen, waitFor } from "@testing-library/react-native";
import { Alert } from "react-native";

import type { RootStackScreenProps } from "@/navigation/types";
import { makeBan, makeChannel, makePod } from "@/test/fixtures/pods";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { SettingsScreen } from "../screens/SettingsScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const navigate = jest.fn();

function renderScreen() {
  const props = { route: { key: "k", name: "PodSettings", params: { podId: "p1" } }, navigation: { navigate } } as unknown as RootStackScreenProps<"PodSettings">;
  return renderWithProviders(<SettingsScreen {...props} />);
}
const confirmAlerts = () =>
  jest.spyOn(Alert, "alert").mockImplementation((_t, _m, buttons) => {
    buttons?.find((b) => b.style === "destructive")?.onPress?.();
  });

beforeEach(() => {
  http.reset();
  navigate.mockReset();
  http.on("GET", "/pods/p1", makePod({ my_role: "owner" }));
  http.on("GET", "/pods/p1/channels", { items: [makeChannel({ id: "c1", name: "general" }), makeChannel({ id: "c2", name: "chat", position: 1 })], next_cursor: null });
  http.on("GET", "/pods/p1/bans", [makeBan()] as unknown as Record<string, unknown>);
});

describe("<SettingsScreen /> (HTTP mocked)", () => {
  it("members_are_told_only_admins_can_change_settings", async () => {
    http.on("GET", "/pods/p1", makePod({ my_role: "member" }));
    renderScreen();
    expect(await screen.findByText("Only admins can change pod settings.")).toBeTruthy();
    expect(screen.queryByText("Save changes")).toBeNull();
  });

  it("saves_edited_details", async () => {
    http.on("PATCH", "/pods/p1", makePod({ name: "Renamed" }));
    renderScreen();
    const name = await screen.findByDisplayValue("Rustaceans");
    fireEvent.changeText(name, "  Renamed ");
    fireEvent.changeText(screen.getByDisplayValue("We love Rust"), "new desc");
    fireEvent.press(screen.getByText("Private"));
    fireEvent.press(screen.getByText("Save changes"));
    await waitFor(() => expect(http.callsTo("PATCH", "/pods/p1")[0]?.body).toEqual({ name: "Renamed", description: "new desc", visibility: "private" }));
  });

  it("rejects_a_blank_name_locally", async () => {
    renderScreen();
    fireEvent.changeText(await screen.findByDisplayValue("Rustaceans"), "  ");
    fireEvent.press(screen.getByText("Save changes"));
    expect(screen.getByText("Give your pod a name.")).toBeTruthy();
    expect(http.callsTo("PATCH", "/pods/p1")).toHaveLength(0);
  });

  it("rotates_the_invite_code_after_confirmation_and_shows_the_new_one", async () => {
    http.on("POST", "/pods/p1/invite/rotate", { invite_code: "ZZ99YY88" });
    const alert = confirmAlerts();
    renderScreen();
    expect(await screen.findByText("AB12CD34")).toBeTruthy();
    http.on("GET", "/pods/p1", makePod({ my_role: "owner", invite_code: "ZZ99YY88" }));
    fireEvent.press(screen.getByLabelText("Rotate invite code"));
    await waitFor(() => expect(http.callsTo("POST", "/pods/p1/invite/rotate")).toHaveLength(1));
    expect(await screen.findByText("ZZ99YY88")).toBeTruthy();
    alert.mockRestore();
  });

  it("adds_a_channel_with_a_normalised_name_and_kind", async () => {
    http.on("POST", "/pods/p1/channels", makeChannel({ id: "c3", name: "game-night" }));
    renderScreen();
    fireEvent.changeText(await screen.findByPlaceholderText("New channel name"), "Game Night");
    fireEvent.press(screen.getByText("Announcement"));
    fireEvent.press(screen.getByText("Add channel"));
    await waitFor(() => expect(http.callsTo("POST", "/pods/p1/channels")[0]?.body).toEqual({ name: "game-night", kind: "announcement" }));
  });

  it("will_not_add_a_channel_with_an_unusable_name", async () => {
    renderScreen();
    fireEvent.changeText(await screen.findByPlaceholderText("New channel name"), "!!!");
    fireEvent.press(screen.getByText("Add channel"));
    expect(http.callsTo("POST", "/pods/p1/channels")).toHaveLength(0);
  });

  it("renames_a_channel", async () => {
    http.on("PATCH", "/pods/channels/c2", makeChannel({ id: "c2", name: "talk" }));
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Rename chat"));
    fireEvent.changeText(screen.getByDisplayValue("chat"), "Talk");
    fireEvent.press(screen.getByText("Save name"));
    await waitFor(() => expect(http.callsTo("PATCH", "/pods/channels/c2")[0]?.body).toEqual({ name: "talk" }));
  });

  it("deletes_a_channel_after_confirmation_and_shows_a_server_refusal", async () => {
    http.on("DELETE", "/pods/channels/c2", null);
    const alert = confirmAlerts();
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Delete chat"));
    await waitFor(() => expect(http.callsTo("DELETE", "/pods/channels/c2")).toHaveLength(1));

    http.on("DELETE", "/pods/channels/c1", () => {
      throw { status: 409, code: "conflict", message: "A pod needs at least one channel" };
    });
    fireEvent.press(screen.getByLabelText("Delete general"));
    expect(await screen.findByText("A pod needs at least one channel")).toBeTruthy();
    alert.mockRestore();
  });

  it("lists_bans_and_unbans", async () => {
    http.on("DELETE", "/pods/p1/bans/u9", null);
    renderScreen();
    expect(await screen.findByText("spammer")).toBeTruthy();
    fireEvent.press(screen.getByLabelText("Unban spammer"));
    await waitFor(() => expect(http.callsTo("DELETE", "/pods/p1/bans/u9")).toHaveLength(1));
  });

  it("only_the_owner_can_delete_the_pod_and_it_confirms_first", async () => {
    http.on("DELETE", "/pods/p1", null);
    const alert = confirmAlerts();
    renderScreen();
    fireEvent.press(await screen.findByText("Delete pod"));
    await waitFor(() => expect(http.callsTo("DELETE", "/pods/p1")).toHaveLength(1));
    await waitFor(() => expect(navigate).toHaveBeenCalledWith("Tabs", { screen: "Pods" }));
    alert.mockRestore();
  });

  it("admins_do_not_see_delete_pod", async () => {
    http.on("GET", "/pods/p1", makePod({ my_role: "admin" }));
    renderScreen();
    await screen.findByText("Save changes");
    expect(screen.queryByText("Delete pod")).toBeNull();
  });
});
