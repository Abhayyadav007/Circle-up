import { act, fireEvent, screen, waitFor } from "@testing-library/react-native";
import { Linking } from "react-native";

import { evmIntent, upiIntent, wallet } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { TopUpScreen } from "../screens/TopUpScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const route = (method?: "upi" | "evm" | "solana") => ({ key: "k", name: "TopUp" as const, params: method ? { method } : undefined });

beforeEach(() => {
  http.reset();
  jest.restoreAllMocks();
  jest.clearAllMocks();
});

async function enterAmount(text: string) {
  fireEvent.changeText(screen.getByLabelText("Amount in rupees"), text);
}

describe("<TopUpScreen /> UPI", () => {
  it("rejects invalid amounts without calling the API", async () => {
    renderWithProviders(<TopUpScreen route={route()} navigation={undefined as never} />);
    await enterAmount("-5");
    fireEvent.press(screen.getByText("Continue"));
    expect(screen.getByText(/Enter an amount between ₹1.00 and ₹10,000.00/)).toBeTruthy();
    await enterAmount("10001");
    fireEvent.press(screen.getByText("Continue"));
    expect(http.callsTo("POST", "/wallet/topups")).toHaveLength(0);
  });

  it("creates a UPI intent in paise with an idempotency key and opens the UPI link", async () => {
    http.on("POST", "/wallet/topups", upiIntent());
    jest.spyOn(Linking, "canOpenURL").mockResolvedValue(true);
    const open = jest.spyOn(Linking, "openURL").mockResolvedValue(undefined);
    renderWithProviders(<TopUpScreen route={route()} navigation={undefined as never} />);

    await enterAmount("100");
    fireEvent.press(screen.getByText("Continue"));
    fireEvent.press(await screen.findByText("Open UPI app"));

    const call = http.callsTo("POST", "/wallet/topups")[0]!;
    expect(call.body).toEqual({ amount_minor: 10_000, method: "upi" });
    expect(call.headers!["Idempotency-Key"]).toMatch(/^[A-Za-z0-9_-]{16,}$/);
    await waitFor(() => expect(open).toHaveBeenCalledWith(upiIntent().upi!.uri));
    expect(screen.getByText("TEST MODE")).toBeTruthy();
  });

  it("falls back to showing the payee details when no UPI app can open the link", async () => {
    http.on("POST", "/wallet/topups", upiIntent());
    jest.spyOn(Linking, "canOpenURL").mockResolvedValue(false);
    const open = jest.spyOn(Linking, "openURL").mockResolvedValue(undefined);
    renderWithProviders(<TopUpScreen route={route()} navigation={undefined as never} />);

    await enterAmount("100");
    fireEvent.press(screen.getByText("Continue"));
    fireEvent.press(await screen.findByText("Open UPI app"));

    expect(await screen.findByText(/No UPI app found/)).toBeTruthy();
    expect(screen.getByText("test@bank")).toBeTruthy();
    expect(open).not.toHaveBeenCalled();
  });

  it("retries after a network failure with the SAME idempotency key", async () => {
    http.fail("POST", "/wallet/topups", 500, "boom");
    renderWithProviders(<TopUpScreen route={route()} navigation={undefined as never} />);
    await enterAmount("50");
    fireEvent.press(screen.getByText("Continue"));
    expect(await screen.findByText("boom")).toBeTruthy();

    http.on("POST", "/wallet/topups", upiIntent({ amount_minor: 5000 }));
    fireEvent.press(screen.getByText("Continue"));
    await screen.findByText("Open UPI app");
    const [a, b] = http.callsTo("POST", "/wallet/topups");
    expect(a!.headers!["Idempotency-Key"]).toBe(b!.headers!["Idempotency-Key"]);
  });

  it("uses a NEW key when the amount changes", async () => {
    http.fail("POST", "/wallet/topups", 500, "boom");
    renderWithProviders(<TopUpScreen route={route()} navigation={undefined as never} />);
    await enterAmount("50");
    fireEvent.press(screen.getByText("Continue"));
    await screen.findByText("boom");
    await enterAmount("60");
    fireEvent.press(screen.getByText("Continue"));
    await waitFor(() => expect(http.callsTo("POST", "/wallet/topups")).toHaveLength(2));
    const [a, b] = http.callsTo("POST", "/wallet/topups");
    expect(a!.headers!["Idempotency-Key"]).not.toBe(b!.headers!["Idempotency-Key"]);
  });

  it("simulates payment in test mode and confirms once", async () => {
    http.on("POST", "/wallet/topups", upiIntent());
    http.on("POST", "/wallet/topups/i1/mock-confirm", upiIntent({ status: "confirmed", confirmed_at: "2026-12-10T10:01:00Z" }));
    http.on("GET", "/wallet", wallet());
    renderWithProviders(<TopUpScreen route={route()} navigation={undefined as never} />);
    await enterAmount("100");
    fireEvent.press(screen.getByText("Continue"));
    const sim = await screen.findByText("Simulate payment (test mode)");
    await act(async () => {
      fireEvent.press(sim);
      fireEvent.press(sim);
    });
    expect(await screen.findByText("Payment confirmed")).toBeTruthy();
    expect(http.callsTo("POST", "/wallet/topups/i1/mock-confirm")).toHaveLength(1);
  });

  it("explains when test-mode confirmation is not available", async () => {
    http.on("POST", "/wallet/topups", upiIntent());
    http.fail("POST", "/wallet/topups/i1/mock-confirm", 404, "not found");
    renderWithProviders(<TopUpScreen route={route()} navigation={undefined as never} />);
    await enterAmount("100");
    fireEvent.press(screen.getByText("Continue"));
    fireEvent.press(await screen.findByText("Simulate payment (test mode)"));
    expect(await screen.findByText(/Test-mode confirmation is disabled/)).toBeTruthy();
  });
});

describe("<TopUpScreen /> crypto", () => {
  async function startEvm() {
    http.on("POST", "/wallet/topups", evmIntent());
    renderWithProviders(<TopUpScreen route={route("evm")} navigation={undefined as never} />);
    await enterAmount("10");
    fireEvent.press(screen.getByText("Continue"));
    await screen.findByText("Open wallet app");
  }

  it("creates an EVM intent and opens the MetaMask link", async () => {
    jest.spyOn(Linking, "canOpenURL").mockResolvedValue(true);
    const open = jest.spyOn(Linking, "openURL").mockResolvedValue(undefined);
    await startEvm();

    expect(http.callsTo("POST", "/wallet/topups")[0]!.body).toEqual({ amount_minor: 1000, method: "evm" });
    fireEvent.press(screen.getByText("Open wallet app"));
    await waitFor(() =>
      expect(open).toHaveBeenCalledWith(
        "https://metamask.app.link/send/0x000000000000000000000000000000000000dEaD@11155111?value=1000000000000",
      ),
    );
    expect(screen.getByText(/1000000000000 wei/)).toBeTruthy();
  });

  it("verifies a pasted tx hash and shows the confirmation", async () => {
    http.on("POST", "/wallet/topups/i2/verify", evmIntent({ status: "confirmed" }));
    await startEvm();
    fireEvent.changeText(screen.getByLabelText("Transaction hash"), "  0xabc123  ");
    fireEvent.press(screen.getByText("Verify payment"));
    expect(await screen.findByText("Payment confirmed")).toBeTruthy();
    const call = http.callsTo("POST", "/wallet/topups/i2/verify")[0]!;
    expect(call.body).toEqual({ tx_hash: "0xabc123" });
    expect(call.headers!["Idempotency-Key"]).toBeTruthy();
  });

  it("shows the server's reason when verification is rejected", async () => {
    http.fail("POST", "/wallet/topups/i2/verify", 400, "tx not from a linked wallet");
    await startEvm();
    fireEvent.changeText(screen.getByLabelText("Transaction hash"), "0xabc123");
    fireEvent.press(screen.getByText("Verify payment"));
    expect(await screen.findByText("tx not from a linked wallet")).toBeTruthy();
  });

  it("does not call verify with an empty hash", async () => {
    await startEvm();
    fireEvent.press(screen.getByText("Verify payment"));
    expect(http.callsTo("POST", "/wallet/topups/i2/verify")).toHaveLength(0);
  });
});
