import { fireEvent, screen, waitFor } from "@testing-library/react-native";
import { TextInput } from "react-native";

import { useAuthStore } from "@/store/authStore";
import { installMockBackend } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { press, renderApp, signedOut, tapTab } from "./harness";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("expo-av", () => require("@/test/expoAvMock"));

beforeEach(() => {
  installMockBackend();
});

describe("journey: login -> browse -> engage -> reels -> studio -> logout", () => {
  it("walks_the_whole_app_on_mock_data", async () => {
    signedOut();
    const app = renderApp();

    // --- login ---
    const [email, password] = app.UNSAFE_getAllByType(TextInput);
    fireEvent.changeText(email!, "ada@example.com");
    fireEvent.changeText(password!, "hunter22");
    await press("Log in");
    expect(http.callsTo("POST", "/auth/login")[0]?.body).toEqual({ email: "ada@example.com", password: "hunter22" });
    await waitFor(() => expect(useAuthStore.getState().isAuthenticated).toBe(true));

    // --- Home: mixed feed ---
    expect(await screen.findByText("Learning Rust")).toBeTruthy(); // long video card
    expect(screen.getByText("Quick tip")).toBeTruthy(); // reel card
    expect(screen.getByText(/Sunset over the bay/)).toBeTruthy(); // image post

    // --- Videos grid -> watch page ---
    await tapTab("Videos");
    expect(await screen.findByText("Up next one")).toBeTruthy();
    // TODO(next): open watch page, like/comment/reply, reels swipe, create, studio, logout
  });
});

