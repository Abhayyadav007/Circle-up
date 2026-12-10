import { fireEvent, screen } from "@testing-library/react-native";

import { installMockBackend } from "@/test/fixtures";
import { installWalletBackend } from "@/test/fixtures/wallet";
import { http } from "@/test/mockHttp";

import { press, renderApp, signedIn, tapTab } from "./harness";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("expo-av", () => require("@/test/expoAvMock"));

beforeEach(() => {
  installMockBackend();
  signedIn();
});

describe("journey (TEST MODE): wallet", () => {
  it("empty_wallet_tops_up_with_upi_and_confirms_once", async () => {
    renderApp();
    await screen.findByText("Learning Rust");

    await press("Wallet");
    expect(await screen.findByText("₹0.00")).toBeTruthy();
    expect(screen.getByText("TEST MODE")).toBeTruthy();

    await press("Top up");
    fireEvent.changeText(screen.getByLabelText("Amount in rupees"), "100");
    await press("Continue");
    await press("Simulate payment (test mode)");
    expect(await screen.findByText("Payment confirmed")).toBeTruthy();
    expect(http.callsTo("POST", "/wallet/topups")[0]!.body).toEqual({ amount_minor: 10_000, method: "upi" });
  });

  it("wallet_shows_balance_and_transaction_history", async () => {
    installWalletBackend({ startBalance: 25_000 });
    renderApp();
    await screen.findByText("Learning Rust");
    await press("Wallet");
    expect(await screen.findByText("₹250.00")).toBeTruthy();
    await press("Transactions");
    expect(await screen.findByText("No transactions yet")).toBeTruthy();
  });

  it("superlike_without_funds_offers_a_top_up_that_opens_the_top_up_screen", async () => {
    renderApp();
    await screen.findByText("Learning Rust");
    await tapTab("Videos");
    await screen.findByText("Up next one");
    await press("Learning Rust");
    await screen.findByLabelText("Superlike");
    await press("Superlike");
    await press("1x · ₹10.00");
    expect(await screen.findByText("Not enough balance")).toBeTruthy();
    await press("Top up");
    expect(await screen.findByLabelText("Amount in rupees")).toBeTruthy();
  });

  it("superlike_with_funds_debits_the_wallet_and_confirms", async () => {
    installWalletBackend({ startBalance: 25_000 });
    renderApp();
    await screen.findByText("Learning Rust");
    await tapTab("Videos");
    await screen.findByText("Up next one");
    await press("Learning Rust");
    await screen.findByLabelText("Superlike");
    await press("Superlike");
    await press("5x · ₹50.00");
    expect(await screen.findByText("Superlike sent")).toBeTruthy();
    expect(screen.getByText("Balance ₹200.00")).toBeTruthy();
    expect(http.callsTo("POST", "/superlikes")[0]!.body).toEqual({ content_type: "video", content_id: "v1", tier: 5 });
  });

  it("studio_earn_row_opens_the_earnings_screen", async () => {
    renderApp();
    await screen.findByText("Learning Rust");
    await tapTab("Account");
    await press("Earn");
    expect(await screen.findByText("Earnings by content")).toBeTruthy();
    expect(screen.getByText("TEST MODE")).toBeTruthy();
    expect(screen.queryByText(/NaN/)).toBeNull();
  });
});
