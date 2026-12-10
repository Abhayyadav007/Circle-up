import { NavigationContainer } from "@react-navigation/native";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react-native";
import { createNativeStackNavigator } from "@react-navigation/native-stack";
import { Text } from "react-native";
import { SafeAreaProvider } from "react-native-safe-area-context";

import { TabNavigator } from "../TabNavigator";

// Mocked HTTP layer: the real Home/Account screens run, only the network is faked.
jest.mock("@/api/client", () => ({
  apiClient: {
    get: jest.fn(async () => ({ data: { items: [], next_cursor: null } })),
  },
}));

const Stack = createNativeStackNavigator();
const WalletStub = () => <Text>Wallet screen stub</Text>;

const TAB_LABELS = ["Home", "Videos", "Create", "Pods", "Account"];

function renderTabs() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <SafeAreaProvider
      initialMetrics={{ frame: { x: 0, y: 0, width: 390, height: 844 }, insets: { top: 0, left: 0, right: 0, bottom: 0 } }}
    >
      <QueryClientProvider client={client}>
        <NavigationContainer>
          <Stack.Navigator screenOptions={{ headerShown: false }}>
            <Stack.Screen name="Tabs" component={TabNavigator} />
            <Stack.Screen name="Wallet" component={WalletStub} />
          </Stack.Navigator>
        </NavigationContainer>
      </QueryClientProvider>
    </SafeAreaProvider>,
  );
}

describe("<TabNavigator />", () => {
  // Fake timers so tab/modal animations settle inside act() instead of leaking warnings.
  beforeEach(() => jest.useFakeTimers());
  afterEach(() => {
    act(() => {
      jest.runOnlyPendingTimers();
    });
    jest.useRealTimers();
  });

  it("renders_five_icon_tabs_without_text_labels", () => {
    renderTabs();

    for (const label of TAB_LABELS) {
      expect(screen.getByLabelText(label)).toBeTruthy();
    }
    // Icon-only: the tab names must not appear as visible text inside the tab bar.
    // (Header titles may legitimately show one name, so check the tab buttons themselves.)
    for (const label of TAB_LABELS) {
      const tab = screen.getByLabelText(label);
      expect(tab.findAll((n: { children?: unknown[] }) => typeof n.children?.[0] === "string" && n.children[0] === label)).toHaveLength(0);
    }
  });

  it("wallet_icon_opens_the_wallet_screen", () => {
    renderTabs();

    fireEvent.press(screen.getByLabelText("Wallet"));
    expect(screen.getByText("Wallet screen stub")).toBeTruthy();
  });

  it("pods_tab_shows_my_pods_and_discover", async () => {
    renderTabs();

    fireEvent.press(screen.getByLabelText("Pods"));
    expect(await screen.findByText("You haven't joined any pods yet.")).toBeTruthy();
    expect(screen.getByText("My pods")).toBeTruthy();
    expect(screen.getByText("Discover")).toBeTruthy();
  });
});
