import { fireEvent, screen, waitFor } from "@testing-library/react-native";

import { makePod } from "@/test/fixtures/pods";
import { renderWithProviders } from "@/test/render";
import { http } from "@/test/mockHttp";

import { CreatePodScreen } from "../screens/CreatePodScreen";
import { JoinPodScreen } from "../screens/JoinPodScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const mockReplace = jest.fn();
jest.mock("@react-navigation/native", () => ({
  ...jest.requireActual("@react-navigation/native"),
  useNavigation: () => ({ replace: mockReplace }),
}));

beforeEach(() => {
  http.reset();
  mockReplace.mockReset();
});

describe("<CreatePodScreen />", () => {
  it("creates_a_public_pod_and_opens_it", async () => {
    http.on("POST", "/pods", makePod({ id: "new1" }));
    renderWithProviders(<CreatePodScreen />);
    fireEvent.changeText(screen.getByPlaceholderText("Pod name"), "  Night Owls ");
    fireEvent.changeText(screen.getByPlaceholderText("What is this pod about?"), "late chats");
    fireEvent.press(screen.getByText("Create pod"));
    await waitFor(() => expect(mockReplace).toHaveBeenCalledWith("Pod", { podId: "new1" }));
    expect(http.callsTo("POST", "/pods")[0]?.body).toEqual({ name: "Night Owls", description: "late chats", visibility: "public" });
  });

  it("can_make_it_private", async () => {
    http.on("POST", "/pods", makePod({ id: "new1" }));
    renderWithProviders(<CreatePodScreen />);
    fireEvent.changeText(screen.getByPlaceholderText("Pod name"), "Secret");
    fireEvent.press(screen.getByText("Private"));
    fireEvent.press(screen.getByText("Create pod"));
    await waitFor(() => expect(http.callsTo("POST", "/pods")).toHaveLength(1));
    expect((http.callsTo("POST", "/pods")[0]?.body as { visibility: string }).visibility).toBe("private");
  });

  it("blocks_a_blank_name_without_a_request", () => {
    renderWithProviders(<CreatePodScreen />);
    fireEvent.changeText(screen.getByPlaceholderText("Pod name"), "   ");
    fireEvent.press(screen.getByText("Create pod"));
    expect(screen.getByText("Give your pod a name.")).toBeTruthy();
    expect(http.callsTo("POST", "/pods")).toHaveLength(0);
  });

  it("caps_name_and_description_length_in_the_inputs", () => {
    renderWithProviders(<CreatePodScreen />);
    expect(screen.getByPlaceholderText("Pod name").props.maxLength).toBe(50);
    expect(screen.getByPlaceholderText("What is this pod about?").props.maxLength).toBe(500);
  });

  it("shows_the_server_error_such_as_the_owned_pod_limit", async () => {
    http.on("POST", "/pods", () => {
      throw { status: 400, code: "bad_request", message: "You can own up to 25 pods" };
    });
    renderWithProviders(<CreatePodScreen />);
    fireEvent.changeText(screen.getByPlaceholderText("Pod name"), "One more");
    fireEvent.press(screen.getByText("Create pod"));
    expect(await screen.findByText("You can own up to 25 pods")).toBeTruthy();
    expect(mockReplace).not.toHaveBeenCalled();
  });

  it("ignores_a_double_tap_while_creating", async () => {
    http.on("POST", "/pods", () => new Promise(() => undefined) as unknown as Record<string, unknown>);
    renderWithProviders(<CreatePodScreen />);
    fireEvent.changeText(screen.getByPlaceholderText("Pod name"), "Once");
    const button = screen.getByText("Create pod");
    fireEvent.press(button);
    fireEvent.press(button);
    await waitFor(() => expect(http.callsTo("POST", "/pods")).toHaveLength(1));
  });
});

describe("<JoinPodScreen />", () => {
  it("normalises_the_code_and_joins", async () => {
    http.on("POST", "/pods/join", makePod({ id: "p9" }));
    renderWithProviders(<JoinPodScreen />);
    fireEvent.changeText(screen.getByPlaceholderText("Invite code"), " ab12-cd34 ");
    fireEvent.press(screen.getByText("Join pod"));
    await waitFor(() => expect(mockReplace).toHaveBeenCalledWith("Pod", { podId: "p9" }));
    expect(http.callsTo("POST", "/pods/join")[0]?.body).toEqual({ invite_code: "AB12CD34" });
  });

  it("disables_join_for_a_blank_code", () => {
    renderWithProviders(<JoinPodScreen />);
    fireEvent.changeText(screen.getByPlaceholderText("Invite code"), " - ");
    fireEvent.press(screen.getByText("Join pod"));
    expect(http.callsTo("POST", "/pods/join")).toHaveLength(0);
  });

  it("shows_an_invalid_code_error", async () => {
    http.on("POST", "/pods/join", () => {
      throw { status: 404, code: "not_found", message: "Invite code not found" };
    });
    renderWithProviders(<JoinPodScreen />);
    fireEvent.changeText(screen.getByPlaceholderText("Invite code"), "nope1234");
    fireEvent.press(screen.getByText("Join pod"));
    expect(await screen.findByText("Invite code not found")).toBeTruthy();
  });

  it("shows_the_banned_message", async () => {
    http.on("POST", "/pods/join", () => {
      throw { status: 403, code: "forbidden", message: "You are banned from this pod" };
    });
    renderWithProviders(<JoinPodScreen />);
    fireEvent.changeText(screen.getByPlaceholderText("Invite code"), "ABCD1234");
    fireEvent.press(screen.getByText("Join pod"));
    expect(await screen.findByText("You are banned from this pod")).toBeTruthy();
  });
});
