import { evmIntent } from "@/test/fixtures";

import { baseUnitsToDecimal, cryptoPayLink } from "../lib/deeplinks";

describe("baseUnitsToDecimal", () => {
  it("converts base units to a decimal string without float error", () => {
    expect(baseUnitsToDecimal("1000000000", 9)).toBe("1");
    expect(baseUnitsToDecimal("1500000000", 9)).toBe("1.5");
    expect(baseUnitsToDecimal("1", 9)).toBe("0.000000001");
    expect(baseUnitsToDecimal("0", 9)).toBe("0");
  });
  it("rejects non-numeric input", () => {
    expect(baseUnitsToDecimal("12abc", 9)).toBeNull();
    expect(baseUnitsToDecimal("-5", 9)).toBeNull();
  });
});

describe("cryptoPayLink", () => {
  it("builds an EIP-681 style MetaMask link for EVM intents", () => {
    expect(cryptoPayLink(evmIntent().crypto!)).toBe(
      "https://metamask.app.link/send/0x000000000000000000000000000000000000dEaD@11155111?value=1000000000000",
    );
  });
  it("builds a Solana Pay link in SOL for Solana intents", () => {
    expect(
      cryptoPayLink({
        chain: "solana",
        chain_id: "devnet",
        to: "So1anaAddr111111111111",
        amount_base_units: "2500000000",
        unit: "lamports",
      }),
    ).toBe("solana:So1anaAddr111111111111?amount=2.5");
  });
  it("returns null for malformed amounts or addresses", () => {
    expect(cryptoPayLink({ ...evmIntent().crypto!, amount_base_units: "x" })).toBeNull();
    expect(cryptoPayLink({ ...evmIntent().crypto!, to: "0x1&value=9" })).toBeNull();
  });
});
