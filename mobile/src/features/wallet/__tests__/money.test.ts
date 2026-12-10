import { formatMoney, formatSigned, parseAmountToMinor } from "../lib/money";

describe("formatMoney", () => {
  it("formats INR minor units with grouping and two decimals", () => {
    expect(formatMoney(0, "INR")).toBe("₹0.00");
    expect(formatMoney(50, "INR")).toBe("₹0.50");
    expect(formatMoney(123_450, "INR")).toBe("₹1,234.50");
  });
  it("handles huge balances without exponent notation", () => {
    expect(formatMoney(99_999_999_999_999, "INR")).toBe("₹999,999,999,999.99");
  });
  it("shows negatives with a leading minus", () => {
    expect(formatMoney(-250, "INR")).toBe("-₹2.50");
  });
  it("never renders NaN", () => {
    expect(formatMoney(NaN, "INR")).toBe("₹0.00");
    expect(formatMoney(undefined as unknown as number, "INR")).toBe("₹0.00");
  });
  it("falls back to the currency code for unknown currencies", () => {
    expect(formatMoney(1000, "XYZ")).toBe("XYZ 10.00");
  });
});

describe("parseAmountToMinor", () => {
  it("parses whole and decimal rupee strings to integer paise", () => {
    expect(parseAmountToMinor("100")).toBe(10_000);
    expect(parseAmountToMinor("12.5")).toBe(1250);
    expect(parseAmountToMinor("0.07")).toBe(7);
    expect(parseAmountToMinor(" 1,234.50 ")).toBe(123_450);
  });
  it("avoids float error", () => {
    expect(parseAmountToMinor("0.29")).toBe(29);
    expect(parseAmountToMinor("19.99")).toBe(1999);
  });
  it.each(["", "  ", "abc", "-5", "0", "0.00", "1.234", "1e3", "NaN", "5.", ".", "１２"])(
    "rejects %p",
    (bad) => expect(parseAmountToMinor(bad)).toBeNull(),
  );
  it("rejects amounts above the safe cap", () => {
    expect(parseAmountToMinor("10000000000")).toBeNull();
  });
});

describe("formatSigned", () => {
  it("prefixes + for credits and keeps - for debits", () => {
    expect(formatSigned(10_000, "INR")).toBe("+₹100.00");
    expect(formatSigned(-1000, "INR")).toBe("-₹10.00");
    expect(formatSigned(0, "INR")).toBe("₹0.00");
  });
});
