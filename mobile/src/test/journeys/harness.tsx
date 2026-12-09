/**
 * Shared harness for end-to-end journeys: the REAL RootNavigator, REAL screens, hooks and
 * api modules, with only HTTP (mockHttp), native media modules and the keychain faked.
 * Each journey file must declare the jest.mock calls (jest hoists them per file):
 *   jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
 *   jest.mock("expo-av", () => require("@/test/expoAvMock"));
 */
import { QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react-native";
import { SafeAreaProvider } from "react-native-safe-area-context";
import { TextInput } from "react-native";

import { queryClient } from "@/api/queryClient";
import { RootNavigator } from "@/navigation/RootNavigator";
import { useAuthStore } from "@/store/authStore";

export function renderApp() {
  queryClient.clear();
  queryClient.setDefaultOptions({ queries: { retry: false, staleTime: 0 }, mutations: { retry: false } });
  return render(
    <SafeAreaProvider
      initialMetrics={{ frame: { x: 0, y: 0, width: 390, height: 844 }, insets: { top: 0, left: 0, right: 0, bottom: 0 } }}
    >
      <QueryClientProvider client={queryClient}>
        <RootNavigator />
      </QueryClientProvider>
    </SafeAreaProvider>,
  );
}

export function signedIn() {
  useAuthStore.setState({ hydrating: false, isAuthenticated: true, accessToken: "access-1", refreshToken: "refresh-1" });
}

export function signedOut() {
  useAuthStore.setState({ hydrating: false, isAuthenticated: false, accessToken: null, refreshToken: null });
}

export async function tapTab(name: "Home" | "Videos" | "Create" | "Pods" | "Account") {
  await act(async () => {
    fireEvent.press(screen.getByLabelText(name));
  });
}

export async function press(textOrLabel: string | RegExp) {
  await act(async () => {
    const el = screen.queryByLabelText(textOrLabel) ?? screen.getByText(textOrLabel);
    fireEvent.press(el);
  });
}

export function typeInto(index: number, value: string, root = screen) {
  const inputs = root.UNSAFE_getAllByType(TextInput);
  fireEvent.changeText(inputs[index]!, value);
}
