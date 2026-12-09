import { fireEvent, screen } from "@testing-library/react-native";

import { walletPage, walletTx } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { TransactionsScreen } from "../screens/TransactionsScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

beforeEach(() => http.reset());

describe("<TransactionsScreen />", () => {
  it("shows an empty state", async () => {
    http.on("GET", "/wallet/transactions", walletPage([]));
    renderWithProviders(<TransactionsScreen />);
    expect(await screen.findByText("No transactions yet")).toBeTruthy();
  });

  it("shows signed amounts, unicode memos and balance after", async () => {
    http.on(
      "GET",
      "/wallet/transactions",
      walletPage([
        walletTx({ id: "a", amount_minor: 10_000, memo: "Top-up" }),
        walletTx({ id: "b", kind: "superlike", amount_minor: -1000, balance_after_minor: 9000, memo: "Superlike 🔥 नमस्ते" }),
      ]),
    );
    renderWithProviders(<TransactionsScreen />);
    expect(await screen.findByText("+₹100.00")).toBeTruthy();
    expect(screen.getByText("-₹10.00")).toBeTruthy();
    expect(screen.getByText("Superlike 🔥 नमस्ते")).toBeTruthy();
    expect(screen.getByText("Balance ₹90.00")).toBeTruthy();
  });

  it("loads the next page without duplicates", async () => {
    http.on("GET", "/wallet/transactions", (req) =>
      req.params?.cursor === "c1"
        ? walletPage([walletTx({ id: "b", memo: "Second page" })])
        : walletPage([walletTx({ id: "a", memo: "First page" })], "c1"),
    );
    renderWithProviders(<TransactionsScreen />);
    await screen.findByText("First page");
    fireEvent.press(screen.getByText("Load more"));
    expect(await screen.findByText("Second page")).toBeTruthy();
    expect(screen.getAllByText("First page")).toHaveLength(1);
    expect(screen.queryByText("Load more")).toBeNull();
  });

  it("shows an error with retry", async () => {
    http.fail("GET", "/wallet/transactions", 500);
    renderWithProviders(<TransactionsScreen />);
    expect(await screen.findByText("Retry")).toBeTruthy();
  });
});
