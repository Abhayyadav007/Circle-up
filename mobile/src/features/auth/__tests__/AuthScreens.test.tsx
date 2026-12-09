import { TextInput } from "react-native";
import { fireEvent, screen, waitFor } from "@testing-library/react-native";

import { useAuthStore } from "@/store/authStore";
import { errorBody, tokenPairWire } from "@/test/fixtures";
import { renderWithProviders } from "@/test/render";
import { http } from "@/test/mockHttp";

import { LoginScreen } from "../screens/LoginScreen";
import { SignupScreen } from "../screens/SignupScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("../api/googleSignIn", () => ({
  getGoogleIdToken: jest.fn(async () => {
    throw new Error("Google Sign-In needs a development build");
  }),
  googleSignOut: jest.fn(),
}));

const navigate = jest.fn();
const loginProps = { navigation: { navigate } } as unknown as React.ComponentProps<typeof LoginScreen>;

beforeEach(() => {
  http.reset();
  navigate.mockReset();
  useAuthStore.setState({ accessToken: null, refreshToken: null, isAuthenticated: false, hydrating: false });
});

describe("<LoginScreen />", () => {
  it("submits_email_and_password_and_signs_in", async () => {
    http.on("POST", "/auth/login", tokenPairWire);
    const { UNSAFE_getAllByType } = renderWithProviders(<LoginScreen {...loginProps} />);
    const [email, password] = UNSAFE_getAllByType(TextInput);
    fireEvent.changeText(email!, "a@b.c");
    fireEvent.changeText(password!, "pw");
    fireEvent.press(screen.getByText("Log in"));
    await waitFor(() => expect(useAuthStore.getState().isAuthenticated).toBe(true));
    expect(http.callsTo("POST", "/auth/login")[0]?.body).toEqual({ email: "a@b.c", password: "pw" });
  });

  it("shows_the_server_message_on_bad_credentials", async () => {
    http.fail("POST", "/auth/login", 401, "Invalid email or password");
    renderWithProviders(<LoginScreen {...loginProps} />);
    fireEvent.press(screen.getByText("Log in"));
    expect(await screen.findByText("Invalid email or password")).toBeTruthy();
    expect(useAuthStore.getState().isAuthenticated).toBe(false);
  });

  it("shows_the_google_error_when_google_sign_in_is_unavailable", async () => {
    renderWithProviders(<LoginScreen {...loginProps} />);
    fireEvent.press(screen.getByLabelText("Continue with Google"));
    expect(await screen.findByText(/development build/)).toBeTruthy();
  });

  it("create_account_navigates_to_signup", () => {
    renderWithProviders(<LoginScreen {...loginProps} />);
    fireEvent.press(screen.getByText("Create an account"));
    expect(navigate).toHaveBeenCalledWith("Signup");
  });
});

const signupProps = {} as unknown;

describe("<SignupScreen />", () => {
  it("shows_field_level_validation_errors_from_the_server", async () => {
    http.on("POST", "/auth/signup", () => {
      throw { status: 422, ...errorBody("validation", "Bad input", [{ field: "email", message: "Email is invalid" }]).error };
    });
    renderWithProviders(<SignupScreen {...(signupProps as React.ComponentProps<typeof SignupScreen>)} />);
    fireEvent.press(screen.getByText("Sign up"));
    expect(await screen.findByText("Email is invalid")).toBeTruthy();
  });

  it("shows_a_general_error_when_there_are_no_field_errors", async () => {
    http.fail("POST", "/auth/signup", 409, "Username taken");
    renderWithProviders(<SignupScreen {...(signupProps as React.ComponentProps<typeof SignupScreen>)} />);
    fireEvent.press(screen.getByText("Sign up"));
    expect(await screen.findByText("Username taken")).toBeTruthy();
  });

  it("successful_signup_authenticates", async () => {
    http.on("POST", "/auth/signup", tokenPairWire);
    renderWithProviders(<SignupScreen {...(signupProps as React.ComponentProps<typeof SignupScreen>)} />);
    fireEvent.press(screen.getByText("Sign up"));
    await waitFor(() => expect(useAuthStore.getState().isAuthenticated).toBe(true));
  });
});
