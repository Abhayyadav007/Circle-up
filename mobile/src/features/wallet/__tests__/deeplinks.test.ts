import { buildUpiLink } from "../lib/deeplinks";

describe("buildUpiLink", () => {
  it("builds an upi://pay link with encoded params and a decimal amount", () => {
    const url = buildUpiLink({
      payeeAddress: "circleup@testbank",
      payeeName: "Circleup Test",
      amountMinor: 12_050,
      currency: "INR",
      note: "Top-up ₹ & more",
      reference: "ref-123",
    });
    expect(url.startsWith("upi://pay?")).toBe(true);
    expect(url).toContain("pa=circleup%40testbank");
    expect(url).toContain("pn=Circleup%20Test");
    expect(url).toContain("am=120.50");
    expect(url).toContain("cu=INR");
    expect(url).toContain("tn=Top-up%20%E2%82%B9%20%26%20more");
    expect(url).toContain("tr=ref-123");
  });
  it("does not let injected params escape encoding", () => {
    const url = buildUpiLink({
      payeeAddress: "a@b&am=1",
      payeeName: "x",
      amountMinor: 100,
      currency: "INR",
      note: "",
      reference: "r",
    });
    expect(url.match(/am=/g)).toHaveLength(1);
  });
});
