import { fireEvent, screen } from "@testing-library/react-native";

import { wallet } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { WalletScreen } from "../screens/WalletScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
const mockNavigate = jest.fn();
jest.mock("@react-navigation/native", () => ({ useNavigation: () => ({ navigate: mockNavigate }) }));

beforeEach(() => {
  http.reset();
  mockNavigate.mockClear();
});

describe("<WalletScreen />", () => {
  it("shows the balance with a TEST MODE banner", async () => {
    http.on("GET", "/wallet", wallet({ balance_minor: 123_450 }));
    renderWithProviders(<WalletScreen />);
    expect(await screen.findByText("₹1,234.50")).toBeTruthy();
    expect(screen.getByText("TEST MODE")).toBeTruthy();
  });

  it("shows a zero balance without NaN and navigates to the sub-screens", async () => {
    http.on("GET", "/wallet", wallet({ balance_minor: 0 }));
    renderWithProviders(<WalletScreen />);
    expect(await screen.findByText("₹0.00")).toBeTruthy();
    expect(screen.queryByText(/NaN/)).toBeNull();

    fireEvent.press(screen.getByText("Top up"));
    expect(mockNavigate).toHaveBeenLastCalledWith("TopUp");
    fireEvent.press(screen.getByText("Linked wallets"));
    expect(mockNavigate).toHaveBeenLastCalledWith("LinkedWallets");
    fireEvent.press(screen.getByText("Transactions"));
    expect(mockNavigate).toHaveBeenLastCalledWith("Transactions");
  });

  it("shows pending payouts when there are any", async () => {
    http.on("GET", "/wallet", wallet({ pending_payout_minor: 10_000, earnings_balance_minor: 4500 }));
    renderWithProviders(<WalletScreen />);
    expect(await screen.findByText("Earnings: ₹45.00")).toBeTruthy();
    expect(screen.getByText("Pending payout: ₹100.00")).toBeTruthy();
  });

  it("shows an error with retry when loading fails", async () => {
    http.fail("GET", "/wallet", 500);
    renderWithProviders(<WalletScreen />);
    const retry = await screen.findByText("Retry");
    http.on("GET", "/wallet", wallet());
    fireEvent.press(retry);
    expect(await screen.findByText("₹250.00")).toBeTruthy();
  });
});
