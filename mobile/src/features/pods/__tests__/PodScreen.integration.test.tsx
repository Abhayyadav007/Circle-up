import { fireEvent, screen, waitFor } from "@testing-library/react-native";
import { Alert, Share } from "react-native";

import type { RootStackScreenProps } from "@/navigation/types";
import { makeChannel, makePod } from "@/test/fixtures/pods";
import { renderWithProviders } from "@/test/render";
import { http } from "@/test/mockHttp";

import { PodScreen } from "../screens/PodScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const navigate = jest.fn();
const goBack = jest.fn();

function renderScreen() {
  const props = {
    route: { key: "k", name: "Pod", params: { podId: "p1" } },
    navigation: { navigate, goBack },
  } as unknown as RootStackScreenProps<"Pod">;
  return renderWithProviders(<PodScreen {...props} />);
}

const channels = [
  makeChannel({ id: "c1", name: "general", unread_count: 4 }),
  makeChannel({ id: "c2", name: "news", kind: "announcement", position: 1, mention_count: 2, unread_count: 2 }),
];

beforeEach(() => {
  http.reset();
  navigate.mockReset();
  goBack.mockReset();
  http.on("GET", "/pods/p1", makePod({ my_role: "member" }));
  http.on("GET", "/pods/p1/channels", { items: channels, next_cursor: null });
});

describe("<PodScreen /> (HTTP mocked)", () => {
  it("shows_the_pod_and_its_channels_with_unread_badges", async () => {
    renderScreen();
    expect(await screen.findByText("Rustaceans")).toBeTruthy();
    expect(screen.getByText("We love Rust")).toBeTruthy();
    expect(await screen.findByText("general")).toBeTruthy();
    expect(screen.getByText("news")).toBeTruthy();
    expect(screen.getByLabelText("4 unread")).toBeTruthy();
    expect(screen.getByLabelText("2 unread, 2 mentions")).toBeTruthy();
    expect(screen.getByText("Announcements")).toBeTruthy();
  });

  it("opening_a_channel_navigates_to_the_chat", async () => {
    renderScreen();
    fireEvent.press(await screen.findByText("general"));
    expect(navigate).toHaveBeenCalledWith("PodChat", { podId: "p1", channelId: "c1", channelName: "general" });
  });

  it("members_can_open_the_member_list_but_not_settings", async () => {
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Members"));
    expect(navigate).toHaveBeenCalledWith("PodMembers", { podId: "p1" });
    expect(screen.queryByLabelText("Pod settings")).toBeNull();
  });

  it("admins_and_owners_get_settings", async () => {
    http.on("GET", "/pods/p1", makePod({ my_role: "admin" }));
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Pod settings"));
    expect(navigate).toHaveBeenCalledWith("PodSettings", { podId: "p1" });
  });

  it("members_see_and_can_share_the_invite_code", async () => {
    const share = jest.spyOn(Share, "share").mockResolvedValue({ action: "sharedAction" });
    renderScreen();
    expect(await screen.findByText("AB12CD34")).toBeTruthy();
    fireEvent.press(screen.getByLabelText("Share invite"));
    expect(share).toHaveBeenCalledWith(expect.objectContaining({ message: expect.stringContaining("AB12CD34") }));
    share.mockRestore();
  });

  it("leaving_asks_for_confirmation_then_leaves", async () => {
    http.on("POST", "/pods/p1/leave", null);
    const alert = jest.spyOn(Alert, "alert").mockImplementation((_t, _m, buttons) => {
      buttons?.find((b) => b.style === "destructive")?.onPress?.();
    });
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Leave pod"));
    await waitFor(() => expect(http.callsTo("POST", "/pods/p1/leave")).toHaveLength(1));
    await waitFor(() => expect(goBack).toHaveBeenCalled());
    alert.mockRestore();
  });

  it("the_owner_cannot_leave", async () => {
    http.on("GET", "/pods/p1", makePod({ my_role: "owner" }));
    renderScreen();
    await screen.findByText("Rustaceans");
    expect(screen.queryByLabelText("Leave pod")).toBeNull();
  });

  it("a_public_pod_preview_lets_you_join_but_not_open_channels", async () => {
    http.on("GET", "/pods/p1", makePod({ is_member: false, my_role: null, invite_code: null }));
    http.on("POST", "/pods/p1/join", makePod());
    renderScreen();
    fireEvent.press(await screen.findByText("general"));
    expect(navigate).not.toHaveBeenCalled();
    expect(screen.queryByText("AB12CD34")).toBeNull();
    fireEvent.press(screen.getByText("Join pod"));
    await waitFor(() => expect(http.callsTo("POST", "/pods/p1/join")).toHaveLength(1));
  });

  it("a_private_pod_the_user_cannot_see_shows_not_found", async () => {
    http.fail("GET", "/pods/p1", 404);
    renderScreen();
    expect(await screen.findByText("Pod not found")).toBeTruthy();
  });

  it("a_server_error_offers_retry", async () => {
    http.fail("GET", "/pods/p1", 500);
    renderScreen();
    expect(await screen.findByText("Couldn't load this pod.")).toBeTruthy();
    http.on("GET", "/pods/p1", makePod());
    fireEvent.press(screen.getByText("Retry"));
    expect(await screen.findByText("Rustaceans")).toBeTruthy();
  });
});
