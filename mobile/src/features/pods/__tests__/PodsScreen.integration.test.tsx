import { fireEvent, screen, waitFor } from "@testing-library/react-native";

import { renderWithProviders } from "@/test/render";
import { makePod } from "@/test/fixtures/pods";
import { http } from "@/test/mockHttp";

import { PodsScreen } from "../screens/PodsScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const mockNavigate = jest.fn();
jest.mock("@react-navigation/native", () => ({
  ...jest.requireActual("@react-navigation/native"),
  useNavigation: () => ({ navigate: mockNavigate }),
}));

const mine = [
  makePod({ id: "p1", name: "Rustaceans", unread_count: 3, mention_count: 1 }),
  makePod({ id: "p2", name: "Gamers", unread_count: 150 }),
];
const discover = [
  makePod({ id: "p3", name: "Chess Club", is_member: false, my_role: null, invite_code: null, member_count: 40 }),
  makePod({ id: "p1", name: "Rustaceans", is_member: true }),
];

beforeEach(() => {
  http.reset();
  mockNavigate.mockReset();
  http.on("GET", "/pods/mine", { items: mine, next_cursor: null });
  http.on("GET", "/pods/discover", { items: discover, next_cursor: null });
});

describe("<PodsScreen /> (HTTP mocked)", () => {
  it("lists_my_pods_with_unread_and_mention_badges_capped_at_99", async () => {
    renderWithProviders(<PodsScreen />);
    expect(await screen.findByText("Rustaceans")).toBeTruthy();
    expect(screen.getByText("Gamers")).toBeTruthy();
    expect(screen.getByLabelText("3 unread, 1 mention")).toBeTruthy();
    expect(screen.getByLabelText("99+ unread")).toBeTruthy();
  });

  it("tapping_a_pod_opens_it", async () => {
    renderWithProviders(<PodsScreen />);
    fireEvent.press(await screen.findByText("Gamers"));
    expect(mockNavigate).toHaveBeenCalledWith("Pod", { podId: "p2" });
  });

  it("offers_create_and_join_with_code", async () => {
    renderWithProviders(<PodsScreen />);
    await screen.findByText("Rustaceans");
    fireEvent.press(screen.getByLabelText("Create pod"));
    expect(mockNavigate).toHaveBeenCalledWith("PodCreate");
    fireEvent.press(screen.getByLabelText("Join with code"));
    expect(mockNavigate).toHaveBeenCalledWith("PodJoin");
  });

  it("shows_an_empty_state_with_no_pods", async () => {
    http.on("GET", "/pods/mine", { items: [], next_cursor: null });
    renderWithProviders(<PodsScreen />);
    expect(await screen.findByText("You haven't joined any pods yet.")).toBeTruthy();
  });

  it("shows_an_error_with_retry", async () => {
    http.fail("GET", "/pods/mine", 500);
    renderWithProviders(<PodsScreen />);
    expect(await screen.findByText("Couldn't load your pods.")).toBeTruthy();
    http.on("GET", "/pods/mine", { items: mine, next_cursor: null });
    fireEvent.press(screen.getByText("Retry"));
    expect(await screen.findByText("Rustaceans")).toBeTruthy();
  });

  it("discover_lists_public_pods_and_joins_one", async () => {
    http.on("POST", "/pods/p3/join", makePod({ id: "p3", name: "Chess Club" }));
    renderWithProviders(<PodsScreen />);
    await screen.findByText("Rustaceans");
    fireEvent.press(screen.getByText("Discover"));
    expect(await screen.findByText("Chess Club")).toBeTruthy();
    expect(screen.getByText("Joined")).toBeTruthy(); // p1 is already mine
    fireEvent.press(screen.getByLabelText("Join Chess Club"));
    await waitFor(() => expect(http.callsTo("POST", "/pods/p3/join")).toHaveLength(1));
    await waitFor(() => expect(mockNavigate).toHaveBeenCalledWith("Pod", { podId: "p3" }));
  });

  it("discover_search_sends_q", async () => {
    renderWithProviders(<PodsScreen />);
    await screen.findByText("Rustaceans");
    fireEvent.press(screen.getByText("Discover"));
    const input = await screen.findByPlaceholderText("Search pods");
    fireEvent.changeText(input, "chess");
    fireEvent(input, "submitEditing");
    await waitFor(() => expect(http.callsTo("GET", "/pods/discover").some((c) => c.params?.q === "chess")).toBe(true));
  });

  it("a_banned_join_shows_the_server_message", async () => {
    http.on("POST", "/pods/p3/join", () => {
      throw { status: 403, code: "banned", message: "You are banned from this pod" };
    });
    renderWithProviders(<PodsScreen />);
    await screen.findByText("Rustaceans");
    fireEvent.press(screen.getByText("Discover"));
    fireEvent.press(await screen.findByLabelText("Join Chess Club"));
    expect(await screen.findByText("You are banned from this pod")).toBeTruthy();
    expect(mockNavigate).not.toHaveBeenCalledWith("Pod", { podId: "p3" });
  });
});
