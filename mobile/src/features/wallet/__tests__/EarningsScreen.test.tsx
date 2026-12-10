import { fireEvent, screen, waitFor } from "@testing-library/react-native";

import { earningsSummary, payout, walletPage, walletTx } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { EarningsScreen } from "../screens/EarningsScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

function mockEmpty() {
  http.on("GET", "/studio/earnings", earningsSummary());
  http.on("GET", "/studio/earnings/content", walletPage([]));
  http.on("GET", "/studio/earnings/history", walletPage([]));
  http.on("GET", "/studio/earnings/payouts", walletPage([]));
}

beforeEach(() => http.reset());

describe("<EarningsScreen />", () => {
  it("shows zero state without NaN", async () => {
    mockEmpty();
    renderWithProviders(<EarningsScreen />);
    expect(await screen.findByText("No earnings yet")).toBeTruthy();
    expect(screen.queryByText(/NaN/)).toBeNull();
    expect(screen.getByLabelText("Balance value").props.children).toBe("₹0.00");
    expect(screen.getByText("TEST MODE")).toBeTruthy();
  });

  it("shows totals, per-content earnings and history", async () => {
    http.on("GET", "/studio/earnings", earningsSummary({ balance_minor: 9000, lifetime_minor: 18_000, superlike_count: 4, pending_payout_minor: 5000 }));
    http.on(
      "GET",
      "/studio/earnings/content",
      walletPage([{ content_type: "video", content_id: "v1", title: "Learning Rust", superlike_count: 3, earned_minor: 13_500, last_superlike_at: "2026-12-10T00:00:00Z" }]),
    );
    http.on("GET", "/studio/earnings/history", walletPage([walletTx({ id: "h1", kind: "superlike", amount_minor: 900, memo: "Superlike earnings" })]));
    http.on("GET", "/studio/earnings/payouts", walletPage([payout()]));
    renderWithProviders(<EarningsScreen />);

    expect(await screen.findByText("Learning Rust")).toBeTruthy();
    expect(screen.getByLabelText("Balance value").props.children).toBe("₹90.00");
    expect(screen.getByLabelText("Lifetime value").props.children).toBe("₹180.00");
    expect(screen.getByLabelText("Pending payout value").props.children).toBe("₹50.00");
    expect(screen.getByText("3 superlikes · ₹135.00")).toBeTruthy();
    expect(screen.getByText("Superlike earnings")).toBeTruthy();
    expect(screen.getByText("me@bank · pending")).toBeTruthy();
  });

  it("rejects a payout below the ₹100 minimum without calling the API", async () => {
    mockEmpty();
    renderWithProviders(<EarningsScreen />);
    await screen.findByText("No earnings yet");
    fireEvent.changeText(screen.getByLabelText("Payout amount in rupees"), "50");
    fireEvent.changeText(screen.getByLabelText("UPI ID"), "me@bank");
    fireEvent.press(screen.getByText("Request payout"));
    expect(screen.getByText(/Minimum payout is ₹100.00/)).toBeTruthy();
    expect(http.callsTo("POST", "/studio/earnings/payouts")).toHaveLength(0);
  });

  it("requires a destination", async () => {
    mockEmpty();
    renderWithProviders(<EarningsScreen />);
    await screen.findByText("No earnings yet");
    fireEvent.changeText(screen.getByLabelText("Payout amount in rupees"), "150");
    fireEvent.press(screen.getByText("Request payout"));
    expect(screen.getByText("Enter where to send the payout")).toBeTruthy();
    expect(http.callsTo("POST", "/studio/earnings/payouts")).toHaveLength(0);
  });

  it("records a pending payout request with an idempotency key", async () => {
    mockEmpty();
    http.on("POST", "/studio/earnings/payouts", payout({ amount_minor: 15_000 }));
    renderWithProviders(<EarningsScreen />);
    await screen.findByText("No earnings yet");
    fireEvent.changeText(screen.getByLabelText("Payout amount in rupees"), "150");
    fireEvent.changeText(screen.getByLabelText("UPI ID"), " me@bank ");
    http.on("GET", "/studio/earnings/payouts", walletPage([payout({ amount_minor: 15_000 })]));
    fireEvent.press(screen.getByText("Request payout"));

    expect(await screen.findByText(/Payout requested — pending/)).toBeTruthy();
    const call = http.callsTo("POST", "/studio/earnings/payouts")[0]!;
    expect(call.body).toEqual({ amount_minor: 15_000, method: "upi", destination: "me@bank" });
    expect(call.headers!["Idempotency-Key"]).toBeTruthy();
    await waitFor(() => expect(screen.getByText("me@bank · pending")).toBeTruthy());
  });

  it("shows the server's error (e.g. over balance)", async () => {
    mockEmpty();
    http.fail("POST", "/studio/earnings/payouts", 409, "insufficient funds", "insufficient_funds");
    renderWithProviders(<EarningsScreen />);
    await screen.findByText("No earnings yet");
    fireEvent.changeText(screen.getByLabelText("Payout amount in rupees"), "500");
    fireEvent.changeText(screen.getByLabelText("UPI ID"), "me@bank");
    fireEvent.press(screen.getByText("Request payout"));
    expect(await screen.findByText("insufficient funds")).toBeTruthy();
  });
});
