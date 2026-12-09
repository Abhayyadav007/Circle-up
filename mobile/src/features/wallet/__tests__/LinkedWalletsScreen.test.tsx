import { fireEvent, screen, waitFor } from "@testing-library/react-native";
import { Alert, Share } from "react-native";

import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { LinkedWalletsScreen } from "../screens/LinkedWalletsScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const link = (id: string, chain: "evm" | "solana" = "evm", address = "0x1234567890abcdef1234567890abcdef12345678") => ({
  id,
  chain,
  address,
  created_at: "2026-12-10T00:00:00Z",
});

beforeEach(() => {
  http.reset();
  jest.restoreAllMocks();
});

describe("<LinkedWalletsScreen />", () => {
  it("shows an empty state", async () => {
    http.on("GET", "/wallet/links", { items: [] });
    renderWithProviders(<LinkedWalletsScreen />);
    expect(await screen.findByText("No wallets linked")).toBeTruthy();
    expect(screen.getByText("TEST MODE")).toBeTruthy();
  });

  it("lists wallets with shortened addresses", async () => {
    http.on("GET", "/wallet/links", { items: [link("l1")] });
    renderWithProviders(<LinkedWalletsScreen />);
    expect(await screen.findByText("0x1234…5678")).toBeTruthy();
    expect(screen.getByText("Ethereum")).toBeTruthy();
  });

  it("links a wallet: nonce, share message, paste signature, link, refresh", async () => {
    http.on("GET", "/wallet/links", { items: [] });
    http.on("POST", "/wallet/links/nonce", { nonce: "n1", message: "Circleup wallet link\naddress: 0xabc\nchain: evm\nnonce: n1", expires_at: "x" });
    http.on("POST", "/wallet/links", link("l2", "evm", "0xabc"));
    const share = jest.spyOn(Share, "share").mockResolvedValue({ action: "sharedAction" });
    renderWithProviders(<LinkedWalletsScreen />);
    await screen.findByText("No wallets linked");

    fireEvent.changeText(screen.getByLabelText("Wallet address"), "  0xabc ");
    fireEvent.press(screen.getByText("Get message to sign"));
    expect(await screen.findByText(/nonce: n1/)).toBeTruthy();
    expect(http.callsTo("POST", "/wallet/links/nonce")[0]!.body).toEqual({ chain: "evm", address: "0xabc" });

    fireEvent.press(screen.getByText("Share message"));
    expect(share).toHaveBeenCalledWith({ message: expect.stringContaining("nonce: n1") });

    http.on("GET", "/wallet/links", { items: [link("l2", "evm", "0xabc")] });
    fireEvent.changeText(screen.getByLabelText("Signature"), "0xsig");
    fireEvent.press(screen.getByText("Link wallet"));
    await waitFor(() =>
      expect(http.callsTo("POST", "/wallet/links")[0]!.body).toEqual({ chain: "evm", address: "0xabc", signature: "0xsig" }),
    );
    expect(await screen.findByText("Wallet linked")).toBeTruthy();
  });

  it("shows the server error for a bad signature and keeps the form", async () => {
    http.on("GET", "/wallet/links", { items: [] });
    http.on("POST", "/wallet/links/nonce", { nonce: "n1", message: "msg", expires_at: "x" });
    http.fail("POST", "/wallet/links", 400, "invalid signature");
    renderWithProviders(<LinkedWalletsScreen />);
    await screen.findByText("No wallets linked");
    fireEvent.changeText(screen.getByLabelText("Wallet address"), "0xabc");
    fireEvent.press(screen.getByText("Get message to sign"));
    await screen.findByText("msg");
    fireEvent.changeText(screen.getByLabelText("Signature"), "bad");
    fireEvent.press(screen.getByText("Link wallet"));
    expect(await screen.findByText("invalid signature")).toBeTruthy();
    expect(screen.getByLabelText("Signature")).toBeTruthy();
  });

  it("requires an address before asking for a nonce", async () => {
    http.on("GET", "/wallet/links", { items: [] });
    renderWithProviders(<LinkedWalletsScreen />);
    await screen.findByText("No wallets linked");
    fireEvent.press(screen.getByText("Get message to sign"));
    expect(await screen.findByText("Enter your wallet address")).toBeTruthy();
    expect(http.callsTo("POST", "/wallet/links/nonce")).toHaveLength(0);
  });

  it("unlinks after confirmation", async () => {
    http.on("GET", "/wallet/links", { items: [link("l1")] });
    http.on("DELETE", "/wallet/links/l1", null);
    jest.spyOn(Alert, "alert").mockImplementation((_t, _m, buttons) => {
      buttons?.find((b) => b.style === "destructive")?.onPress?.();
    });
    renderWithProviders(<LinkedWalletsScreen />);
    await screen.findByText("0x1234…5678");
    http.on("GET", "/wallet/links", { items: [] });
    fireEvent.press(screen.getByLabelText("Unlink 0x1234…5678"));
    await waitFor(() => expect(http.callsTo("DELETE", "/wallet/links/l1")).toHaveLength(1));
    expect(await screen.findByText("No wallets linked")).toBeTruthy();
  });

  it("hides the add form at the 5-wallet limit", async () => {
    http.on("GET", "/wallet/links", {
      items: ["a", "b", "c", "d", "e"].map((id, i) => link(id, "evm", `0x${i}`.padEnd(42, "0"))),
    });
    renderWithProviders(<LinkedWalletsScreen />);
    expect(await screen.findByText(/limit of 5/i)).toBeTruthy();
    expect(screen.queryByText("Get message to sign")).toBeNull();
  });
});
